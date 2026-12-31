use crate::codegen::naming::{PublicIdentifierKind, public_host_identifier};
use crate::core::config::Language;
use crate::core::ir::{FunctionDef, ParamDef, TypeRef};

use super::marshal::{ParamPlan, ReturnPlan};
use super::result_presence::{PrimarySignature, emit_presence_lookup, indent_fragment, presence_gate};
use super::type_map::{
    argument_check, call_arg_name, dart_callable_return, dart_callable_type, dart_param_name, dart_public_return,
    dart_wrapper_param, is_string_param, native_param_type, native_return_type, param_shape, unsigned_param,
    unwrap_return_expr,
};

/// Emit a Dart function that resolves its C symbol via `_lib.lookupFunction`.
pub(super) fn emit_function(
    f: &FunctionDef,
    plans: &[ParamPlan],
    returns: &ReturnPlan,
    prefix: &str,
    free_symbol: &str,
    error_code_symbol: &str,
    capsule_types: &std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
    out: &mut String,
) -> anyhow::Result<()> {
    use crate::backends::dart::template_env;

    let marshalled = plans.iter().any(|plan| !matches!(plan, ParamPlan::Plain));
    if let Some(cap) = capsule_return_config(f, capsule_types) {
        anyhow::ensure!(
            !marshalled,
            "dart:ffi backend: capsule function `{}` takes a list, map, struct, enum or bytes parameter, which \
             it cannot marshal; add it to `[crates.dart] exclude_functions`",
            f.name
        );
        emit_capsule_function(f, prefix, cap, out);
        return Ok(());
    }

    if f.is_async {
        panic!(
            "dart:ffi backend: function `{}` is async, but dart:ffi mode does not support async \
             functions; exclude it via `dart.exclude_functions` in alef.toml, or switch `dart.style` \
             to the default `frb` (flutter_rust_bridge) mode, which supports async functions",
            f.name
        );
    }

    if !f.doc.is_empty() {
        let doc_lines: Vec<String> = f.doc.lines().map(ToString::to_string).collect();
        out.push_str(&template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "",
                lines => doc_lines,
            },
        ));
    }
    if let Some(ref error_ty) = f.error_type {
        out.push_str(&template_env::render(
            "ffi_error_throws_doc.jinja",
            crate::alef_context! {
                error_ty => error_ty.as_str(),
            },
        ));
    }

    let c_symbol = format!("{prefix}_{}", f.name);
    let fn_name = public_host_identifier(Language::Dart, PublicIdentifierKind::Function, &f.name);

    let params = || f.params.iter().zip(plans);
    let mut native_params: Vec<String> = params().map(|(p, plan)| native_type_of(p, plan)).collect();
    let mut dart_params: Vec<String> = params().map(|(p, plan)| dart_type_of(p, plan)).collect();
    let (native_return, dart_return) = match returns {
        ReturnPlan::Plain => (native_return_type(&f.return_type), dart_callable_return(&f.return_type)),
        ReturnPlan::Text(_) => ("Pointer<Char>".to_string(), "Pointer<Char>".to_string()),
        ReturnPlan::Handle(_) => ("Uint64".to_string(), "int".to_string()),
        ReturnPlan::Bytes(_) => {
            let out = "Pointer<Pointer<Uint8>>, Pointer<Size>, Pointer<Size>".to_string();
            native_params.push(out.clone());
            dart_params.push(out);
            ("Int32".to_string(), "int".to_string())
        }
    };

    let typedef_native = format!("_{fn_name}Native");
    let typedef_dart = format!("_{fn_name}Dart");

    out.push_str(&template_env::render(
        "ffi_typedef_native_sig.jinja",
        crate::alef_context! {
            typedef_native => typedef_native.as_str(),
            native_return => native_return.as_str(),
            native_params => native_params.join(", "),
        },
    ));
    out.push_str(&template_env::render(
        "ffi_typedef_dart_sig.jinja",
        crate::alef_context! {
            typedef_dart => typedef_dart.as_str(),
            dart_return => dart_return.as_str(),
            dart_params => dart_params.join(", "),
        },
    ));
    out.push_str(&template_env::render(
        "ffi_function_lookup_sig.jinja",
        crate::alef_context! {
            dart_return => dart_return.as_str(),
            dart_params => dart_params.join(", "),
            fn_name => fn_name.as_str(),
            typedef_native => typedef_native.as_str(),
            typedef_dart => typedef_dart.as_str(),
            c_symbol => c_symbol.as_str(),
        },
    ));

    let presence_fn = emit_presence_lookup(
        &f.return_type,
        &PrimarySignature {
            fn_name: &fn_name,
            c_symbol: &c_symbol,
            native_params: &native_params.join(", "),
            dart_params: &dart_params.join(", "),
        },
        out,
    );

    let dart_wrapper_params: Vec<String> = f.params.iter().map(dart_wrapper_param).collect();
    let wrapper_return = dart_public_return(&f.return_type);

    out.push_str(&template_env::render(
        "ffi_wrapper_fn_open.jinja",
        crate::alef_context! {
            wrapper_return => wrapper_return.as_str(),
            fn_name => fn_name.as_str(),
            dart_wrapper_params => dart_wrapper_params.join(", "),
        },
    ));

    emit_param_setup(&f.params, out);

    let mut call_args: Vec<String> = params().map(|(p, plan)| call_arg_of(p, plan)).collect();
    if matches!(returns, ReturnPlan::Bytes(_)) {
        call_args.push("_outPtr, _outLen, _outCap".to_string());
    }
    let call_args_str = call_args.join(", ");

    let marshalled = marshalled || !matches!(returns, ReturnPlan::Plain);
    let unit = matches!(f.return_type, TypeRef::Unit);
    let value = match returns {
        ReturnPlan::Text(value) | ReturnPlan::Handle(value) | ReturnPlan::Bytes(value) => Some(value.clone()),
        ReturnPlan::Plain => {
            (!unit).then(|| unwrap_return_expr("_result", &f.return_type, free_symbol, error_code_symbol))
        }
    };
    if marshalled || f.params.iter().any(is_string_param) {
        // A marshalled call always checks: it is how the C side reports what it could not decode.
        let checks_error = marshalled || f.error_type.is_some();
        let gate = presence_fn
            .as_deref()
            .map(|presence_fn| indent_fragment(&presence_gate(presence_fn, &call_args_str, "", checks_error), "  "));
        let call = BufferedCall {
            params: &f.params,
            plans,
            fn_name: &fn_name,
            call_args: &call_args_str,
            presence_gate: gate.unwrap_or_default(),
            checks_error,
            out_bytes: matches!(returns, ReturnPlan::Bytes(_)),
            bind_result: !unit && !matches!(returns, ReturnPlan::Bytes(_)),
            result_guard: "",
            value,
        };
        emit_buffered_call(&call, out);
    } else {
        if let Some(presence_fn) = &presence_fn {
            out.push_str(&presence_gate(presence_fn, &call_args_str, "", f.error_type.is_some()));
        }
        let template = if unit {
            "ffi_call_void.jinja"
        } else {
            "ffi_call_result.jinja"
        };
        out.push_str(&template_env::render(
            template,
            crate::alef_context! {
                fn_name => fn_name.as_str(),
                call_args_str => call_args_str.as_str(),
            },
        ));
        if f.error_type.is_some() {
            out.push_str("  _checkError();\n");
        }
        if let Some(ret_expr) = value {
            out.push_str(&template_env::render(
                "ffi_return_value.jinja",
                crate::alef_context! {
                    ret_expr => ret_expr,
                },
            ));
        }
    }

    out.push_str("}\n");
    Ok(())
}

fn native_type_of(param: &ParamDef, plan: &ParamPlan) -> String {
    match plan {
        ParamPlan::Plain | ParamPlan::Json(_) => native_param_type(param),
        ParamPlan::Handle { .. } => "Uint64".to_string(),
        ParamPlan::Discriminant(_) => "Int32".to_string(),
        ParamPlan::Bytes => "Pointer<Uint8>, Size".to_string(),
    }
}

fn dart_type_of(param: &ParamDef, plan: &ParamPlan) -> String {
    match plan {
        ParamPlan::Plain | ParamPlan::Json(_) => dart_callable_type(param),
        ParamPlan::Handle { .. } | ParamPlan::Discriminant(_) => "int".to_string(),
        ParamPlan::Bytes => "Pointer<Uint8>, int".to_string(),
    }
}

fn call_arg_of(param: &ParamDef, plan: &ParamPlan) -> String {
    let name = dart_param_name(&param.name);
    match plan {
        ParamPlan::Plain => call_arg_name(param),
        ParamPlan::Json(_) => format!("{name}Native"),
        ParamPlan::Handle { .. } => format!("{name}Handle"),
        ParamPlan::Discriminant(expr) => expr.clone(),
        ParamPlan::Bytes => format!("{name}Native, {name}Length"),
    }
}

/// A call holding native buffers for its arguments or results.
struct BufferedCall<'a> {
    params: &'a [ParamDef],
    plans: &'a [ParamPlan],
    fn_name: &'a str,
    call_args: &'a str,
    presence_gate: String,
    checks_error: bool,
    out_bytes: bool,
    bind_result: bool,
    result_guard: &'a str,
    value: Option<String>,
}

fn emit_buffered_call(call: &BufferedCall<'_>, out: &mut String) {
    let params: Vec<_> = call
        .params
        .iter()
        .zip(call.plans)
        .map(|(param, plan)| {
            let (kind, value, type_name) = match plan {
                ParamPlan::Json(value) => ("json", value.as_str(), ""),
                ParamPlan::Bytes => ("bytes", "", ""),
                ParamPlan::Handle { type_name, value } => ("handle", value.as_str(), type_name.as_str()),
                ParamPlan::Plain if is_string_param(param) => ("text", "", ""),
                ParamPlan::Plain | ParamPlan::Discriminant(_) => ("plain", "", ""),
            };
            minijinja::context! {
                kind,
                value,
                type_name,
                name => dart_param_name(&param.name),
                optional => param_shape(param).1,
            }
        })
        .collect();
    out.push_str(&crate::backends::dart::template_env::render(
        "ffi_marshalled_call.jinja",
        crate::alef_context! {
            params,
            value => call.value.as_deref(),
            fn_name => call.fn_name,
            call_args => call.call_args,
            presence_gate => call.presence_gate.as_str(),
            checks_error => call.checks_error,
            out_bytes => call.out_bytes,
            bind_result => call.bind_result,
            result_guard => call.result_guard,
        },
    ));
}

/// Refuse out-of-range arguments, converting each `BigInt` on the way. This runs before any native
/// buffer is allocated, so a refusal leaks nothing.
fn emit_param_setup(params: &[ParamDef], out: &mut String) {
    for check in params.iter().filter_map(argument_check) {
        out.push_str(&check);
    }
    for p in params {
        if let Some((bits, optional)) = unsigned_param(p) {
            let name = dart_param_name(&p.name);
            let check = if optional {
                "_alefOptionalUnsigned"
            } else {
                "_alefUnsigned"
            };
            out.push_str(&format!("  final {name}Native = {check}({name}, '{name}', {bits});\n"));
        }
    }
}

/// Returns the host capsule config when `func` returns a configured capsule type
/// (bare `Named` return type).
fn capsule_return_config<'a>(
    func: &FunctionDef,
    capsule_types: &'a std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
) -> Option<&'a crate::core::config::HostCapsuleTypeConfig> {
    if let TypeRef::Named(name) = &func.return_type {
        capsule_types.get(name.as_str())
    } else {
        None
    }
}

/// Emit a Dart wrapper function for a capsule type that returns the host-native grammar pointer.
///
/// The exported C symbol returns the host raw `const TSLanguage *`. The wrapper converts
/// parameters, calls the C function, and returns the raw `Pointer<Void>` (or the configured
/// host_type when set) from the pointer without opaque-handle wrapping.
fn emit_capsule_function(
    f: &FunctionDef,
    prefix: &str,
    cap: &crate::core::config::HostCapsuleTypeConfig,
    out: &mut String,
) {
    use crate::backends::dart::template_env;

    if !f.doc.is_empty() {
        let doc_lines: Vec<String> = f.doc.lines().map(ToString::to_string).collect();
        out.push_str(&template_env::render(
            "doc_comment.jinja",
            crate::alef_context! {
                indent => "",
                lines => doc_lines,
            },
        ));
    }

    let c_symbol = format!("{prefix}_{}", f.name);
    let fn_name = public_host_identifier(Language::Dart, PublicIdentifierKind::Function, &f.name);

    let native_params: Vec<String> = f.params.iter().map(native_param_type).collect();
    let native_return = "Pointer<Void>".to_string();
    let dart_params: Vec<String> = f.params.iter().map(dart_callable_type).collect();
    let dart_return = "Pointer<Void>".to_string();

    let typedef_native = format!("_{fn_name}Native");
    let typedef_dart = format!("_{fn_name}Dart");

    out.push_str(&template_env::render(
        "ffi_typedef_native_sig.jinja",
        crate::alef_context! {
            typedef_native => typedef_native.as_str(),
            native_return => native_return.as_str(),
            native_params => native_params.join(", "),
        },
    ));
    out.push_str(&template_env::render(
        "ffi_typedef_dart_sig.jinja",
        crate::alef_context! {
            typedef_dart => typedef_dart.as_str(),
            dart_return => dart_return.as_str(),
            dart_params => dart_params.join(", "),
        },
    ));
    out.push_str(&template_env::render(
        "ffi_function_lookup_sig.jinja",
        crate::alef_context! {
            dart_return => dart_return.as_str(),
            dart_params => dart_params.join(", "),
            fn_name => fn_name.as_str(),
            typedef_native => typedef_native.as_str(),
            typedef_dart => typedef_dart.as_str(),
            c_symbol => c_symbol.as_str(),
        },
    ));

    let dart_wrapper_params: Vec<String> = f.params.iter().map(dart_wrapper_param).collect();

    let wrapper_return = if cap.host_type.is_empty() {
        "Pointer<Void>?".to_string()
    } else {
        format!("{}?", cap.host_type)
    };

    out.push_str(&template_env::render(
        "ffi_wrapper_fn_open.jinja",
        crate::alef_context! {
            wrapper_return => wrapper_return.as_str(),
            fn_name => fn_name.as_str(),
            dart_wrapper_params => dart_wrapper_params.join(", "),
        },
    ));

    emit_param_setup(&f.params, out);

    let call_args: Vec<String> = f.params.iter().map(call_arg_name).collect();
    let call_args_str = call_args.join(", ");

    let default_construct = "Pointer<Void>.fromAddress(_result.address)";
    let construct = cap.construct("_result", default_construct);
    let guard = "    if (_result == null || _result.address == 0) return null;\n";
    if f.params.iter().any(is_string_param) {
        let plans: Vec<ParamPlan> = f.params.iter().map(|_| ParamPlan::Plain).collect();
        let call = BufferedCall {
            params: &f.params,
            plans: &plans,
            fn_name: &fn_name,
            call_args: &call_args_str,
            presence_gate: String::new(),
            checks_error: false,
            out_bytes: false,
            bind_result: true,
            result_guard: guard,
            value: Some(construct),
        };
        emit_buffered_call(&call, out);
    } else {
        out.push_str(&template_env::render(
            "ffi_call_result.jinja",
            crate::alef_context! {
                fn_name => fn_name.as_str(),
                call_args_str => call_args_str.as_str(),
            },
        ));
        out.push_str("  if (_result == null || _result.address == 0) return null;\n");
        out.push_str(&format!("  return {construct};\n"));
    }

    out.push_str("}\n");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::HostCapsuleTypeConfig;
    use std::collections::HashMap;

    fn get_language_fn() -> FunctionDef {
        FunctionDef {
            name: "get_language".to_string(),
            rust_path: "sample_capsule::get_language".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "name".to_string(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: true,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Named("Language".to_string()),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: String::new(),
            cfg: None,
            sanitized: false,
            return_sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    #[test]
    fn emit_capsule_function_returns_host_language_pointer() {
        let f = get_language_fn();
        let mut capsule_types: HashMap<String, HostCapsuleTypeConfig> = HashMap::new();
        capsule_types.insert(
            "Language".to_string(),
            HostCapsuleTypeConfig {
                host_type: "Pointer<Void>".to_string(),
                package: String::new(),
                package_version: String::new(),
                construct_expr: String::new(),
                ..Default::default()
            },
        );
        let mut out = String::new();
        emit_function(
            &f,
            &[ParamPlan::Plain],
            &ReturnPlan::Plain,
            "tsp",
            "",
            "",
            &capsule_types,
            &mut out,
        )
        .unwrap();
        assert!(
            out.contains("Pointer<Void>?"),
            "capsule fn must return Pointer<Void>? type. Got:\n{out}"
        );
        assert!(
            out.contains("tsp_get_language"),
            "capsule fn must reference the C symbol. Got:\n{out}"
        );
        assert!(
            out.contains("if (_result == null || _result.address == 0) return null;"),
            "capsule fn must guard null pointer. Got:\n{out}"
        );
    }

    fn get_async_fn() -> FunctionDef {
        FunctionDef {
            is_async: true,
            ..get_language_fn()
        }
    }

    #[test]
    fn emit_function_async_in_ffi_mode_fails_loudly() {
        let f = get_async_fn();
        let capsule_types: HashMap<String, HostCapsuleTypeConfig> = HashMap::new();
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut out = String::new();
            emit_function(
                &f,
                &[ParamPlan::Plain],
                &ReturnPlan::Plain,
                "tsp",
                "",
                "",
                &capsule_types,
                &mut out,
            )
            .unwrap();
        }));
        let err = result.expect_err("emit_function must panic for an async function in dart:ffi mode");
        let message = err
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| err.downcast_ref::<&str>().map(ToString::to_string))
            .expect("panic payload must be a string");
        assert!(
            message.contains("get_language"),
            "panic message must name the offending function. Got:\n{message}"
        );
    }

    #[test]
    fn emit_function_sync_function_still_emits_real_wrapper() {
        let f = get_language_fn();
        let capsule_types: HashMap<String, HostCapsuleTypeConfig> = HashMap::new();
        let mut out = String::new();
        emit_function(
            &f,
            &[ParamPlan::Plain],
            &ReturnPlan::Plain,
            "tsp",
            "",
            "",
            &capsule_types,
            &mut out,
        )
        .unwrap();
        assert!(
            out.contains("tsp_get_language"),
            "sync fn must still emit a real FFI wrapper referencing the C symbol. Got:\n{out}"
        );
        assert!(
            !out.contains("Unsupported"),
            "sync fn output must not contain the removed async placeholder text. Got:\n{out}"
        );
        assert!(
            !out.contains("panic"),
            "sync fn output must not contain panic text. Got:\n{out}"
        );
    }

    #[test]
    fn emit_capsule_function_uses_default_pointer_construct() {
        let f = get_language_fn();
        let mut capsule_types: HashMap<String, HostCapsuleTypeConfig> = HashMap::new();
        capsule_types.insert(
            "Language".to_string(),
            HostCapsuleTypeConfig {
                host_type: String::new(),
                package: String::new(),
                package_version: String::new(),
                construct_expr: String::new(),
                ..Default::default()
            },
        );
        let mut out = String::new();
        emit_function(
            &f,
            &[ParamPlan::Plain],
            &ReturnPlan::Plain,
            "tsp",
            "",
            "",
            &capsule_types,
            &mut out,
        )
        .unwrap();
        assert!(
            out.contains("Pointer<Void>?"),
            "empty host_type should default to Pointer<Void>?"
        );
        assert!(
            out.contains("Pointer<Void>.fromAddress(_result.address)"),
            "should use default pointer construct when construct_expr is empty"
        );
    }
}
