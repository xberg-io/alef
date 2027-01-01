//! Forwarder emission for free functions that return a host-native capsule (e.g. `Language`)
//! type. Split out of `forwarders.rs` (at the file-size cap) to keep the cap addition for the
//! `&mut T` writeback fix (`writeback.rs`) from pushing it further over. ~keep

use super::*;

/// Returns the capsule config if this function returns a capsule-eligible type.
pub(super) fn swift_capsule_return_config<'a>(
    func: &FunctionDef,
    capsule_types: &'a std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
) -> Option<&'a crate::core::config::HostCapsuleTypeConfig> {
    if let TypeRef::Named(name) = &func.return_type {
        capsule_types.get(name.as_str())
    } else {
        None
    }
}

/// The return type and `throws` word of the sync capsule forwarder declared for `func`.
///
/// Without a core error type a null pointer comes back as `nil`. The function throws for the core's
/// error, for a parameter conversion, or for an argument the bridge rejects. ~keep
pub(super) fn sync_declaration(
    func: &FunctionDef,
    host_type: &str,
    known_dto_names: &HashSet<String>,
    enums: EnumParamTypes<'_>,
) -> (String, &'static str) {
    let any_param_throws = func
        .params
        .iter()
        .any(|param| param_conversion_throws(&param.ty, known_dto_names));
    let is_fallible = func.error_type.is_some();
    let throws_clause = if is_fallible || any_param_throws || rejects_arguments(func, enums) {
        " throws"
    } else {
        ""
    };
    let optional = if is_fallible { "" } else { "?" };
    (format!("{host_type}{optional}"), throws_clause)
}

/// Emit a synchronous free function that returns a host-native capsule (Language) type.
///
/// The C FFI returns the host runtime's raw grammar pointer as a usize (0 = error sentinel).
/// The wrapper reconstructs OpaquePointer via OpaquePointer(bitPattern:) and then constructs
/// the host `Language` using the expression from `capsule_cfg.construct_expr`.
///
/// `capsule_cfg.host_type` and `capsule_cfg.construct_expr` are required; missing values
/// produce a `// ALEF ERROR:` comment in the generated output.
pub(super) fn emit_capsule_free_function_forwarder(
    func: &FunctionDef,
    swift_name: &str,
    capsule_cfg: &crate::core::config::HostCapsuleTypeConfig,
    types: ForwarderParamTypes<'_>,
    out: &mut String,
) {
    let host_type = match capsule_cfg.required_host_type("Language", "swift") {
        Ok(t) => t.to_string(),
        Err(e) => {
            out.push_str(&format!("// ALEF ERROR: {e}\n"));
            return;
        }
    };

    if !func.doc.is_empty() {
        emit_doc_comment(&func.doc, "", out);
    }

    // A capsule return crosses as a raw pointer with a 0 error sentinel, so the synchronous
    // bridge shim is `usize` and non-throwing even when the core function returns a `Result`:
    // the error arrives through the sentinel, not as a Swift throw. Only a rejectable argument
    // forces the shim into a `Result` shape. Wrapping the call in `try` when the shim cannot
    // throw is a Swift compile error ("no calls to throwing functions occur within 'try'"). ~keep
    let bridge_throws = rejects_arguments(func, types.enums);
    let mut sig_params: Vec<String> = Vec::new();
    let mut conversion_lines = String::new();
    let mut c_args: Vec<String> = Vec::new();
    for param in &func.params {
        let swift_param_name = swift_ident(&param.name.to_lower_camel_case());
        let (swift_ty, arg) = prepared_param_signature(param, &swift_param_name, types);
        let param_default = if param.optional { " = nil" } else { "" };
        sig_params.push(format!("{swift_param_name}: {swift_ty}{param_default}"));
        if let Some(line) = arg.setup_line {
            conversion_lines.push_str(&crate::backends::swift::template_env::render(
                "swift_forwarder_conversion_line.swift.jinja",
                crate::alef_context! { line => &line, },
            ));
        }
        c_args.push(arg.arg_expr);
    }
    let sig = sig_params.join(", ");

    let is_fallible = func.error_type.is_some();
    let (return_type, throws_clause) = sync_declaration(func, &host_type, types.known_dto_names, types.enums);
    let return_clause = format!(" -> {return_type}");

    // Only `try` a capsule bridge call the shim actually declares as throwing; see `bridge_throws`.
    let raw_call = format!("RustBridge.{swift_name}({})", c_args.join(", "));
    let c_call = if bridge_throws {
        super::super::bridged_call::bridged_call(&raw_call, true, false)
    } else {
        raw_call
    };
    let construct = match capsule_cfg.construct_required("cLang", "Language", "swift") {
        Ok(c) => c,
        Err(e) => {
            out.push_str(&format!("// ALEF ERROR: {e}\n"));
            return;
        }
    };
    let nil_error = format!(
        "NSError(domain: \"alef.capsule\", code: 1, userInfo: [NSLocalizedDescriptionKey: \"Capsule function returned null: {swift_name}\"])"
    );

    let body = if is_fallible {
        format!(
            "let addr = {c_call}\n    guard addr != 0, let cLang = OpaquePointer(bitPattern: addr) else {{ throw {nil_error} }}\n    return {construct}"
        )
    } else {
        format!(
            "let addr = {c_call}\n    guard addr != 0, let cLang = OpaquePointer(bitPattern: addr) else {{ return nil }}\n    return {construct}"
        )
    };

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_sync_forwarder.swift.jinja",
        crate::alef_context! {
            function_name => swift_name,
            params => &sig,
            throws_clause => throws_clause,
            return_clause => &return_clause,
            conversion_lines => &conversion_lines,
            body => body,
        },
    ));
}

/// Emit an async free function that returns a host-native capsule (Language) type.
///
/// The C FFI returns the host runtime's raw grammar pointer as a usize (0 = error sentinel).
/// The wrapper reconstructs OpaquePointer via OpaquePointer(bitPattern:) and then constructs
/// the host `Language` from it.
pub(super) fn emit_async_capsule_free_function_forwarder(
    func: &FunctionDef,
    swift_name: &str,
    capsule_cfg: &crate::core::config::HostCapsuleTypeConfig,
    types: ForwarderParamTypes<'_>,
    out: &mut String,
) {
    let host_type = match capsule_cfg.required_host_type("Language", "swift") {
        Ok(t) => t.to_string(),
        Err(e) => {
            out.push_str(&format!("// ALEF ERROR: {e}\n"));
            return;
        }
    };

    if !func.doc.is_empty() {
        emit_doc_comment(&func.doc, "", out);
    }

    let mut sig_params: Vec<String> = Vec::new();
    let mut conversion_lines = String::new();
    let mut c_args: Vec<String> = Vec::new();
    for param in &func.params {
        let swift_param_name = swift_ident(&param.name.to_lower_camel_case());
        let (swift_ty, arg) = prepared_param_signature(param, &swift_param_name, types);
        let param_default = if param.optional { " = nil" } else { "" };
        sig_params.push(format!("{swift_param_name}: {swift_ty}{param_default}"));
        if let Some(line) = arg.setup_line {
            conversion_lines.push_str(&crate::backends::swift::template_env::render(
                "swift_forwarder_conversion_line.swift.jinja",
                crate::alef_context! { line => &line, },
            ));
        }
        c_args.push(arg.arg_expr);
    }
    let sig = sig_params.join(", ");
    let return_clause = format!(" -> {host_type}");

    let c_call = super::super::bridged_call::bridged_call(
        &format!("RustBridge.{swift_name}({})", c_args.join(", ")),
        true,
        true,
    );
    let construct = match capsule_cfg.construct_required("cLang", "Language", "swift") {
        Ok(c) => c,
        Err(e) => {
            out.push_str(&format!("// ALEF ERROR: {e}\n"));
            return;
        }
    };
    let nil_error = format!(
        "NSError(domain: \"alef.capsule\", code: 1, userInfo: [NSLocalizedDescriptionKey: \"Capsule function returned null: {swift_name}\"])"
    );

    let body = format!(
        "        let addr = {c_call}\n        guard addr != 0, let cLang = OpaquePointer(bitPattern: addr) else {{ throw {nil_error} }}\n        return {construct}\n"
    );

    out.push_str(&super::render_async_forwarder(
        swift_name,
        &sig,
        &return_clause,
        &conversion_lines,
        &body,
    ));
}
