use crate::backends::swift::gen_rust_crate::type_bridge::swift_bridge_rust_type;
use crate::codegen::generators::trait_bridge::default_delegate_name_for_wrapper;
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, TypeRef};
use heck::ToSnakeCase;
use std::collections::HashSet;

use super::{inbound_bridge_type, is_optional_vec_of_named, is_vec_of_named, needs_inbound_json_bridge};

/// Returns true if `ty` references a `Named(name)` at any depth where `name` resolves
/// to a trait — either present in `api.types` or stripped from the binding surface
/// (`api.excluded_trait_names`). Such methods return references to trait objects
/// (`&dyn Trait`, `Option<&dyn Trait>`, `Box<dyn Trait>`) which the Rust IR flattens
/// to `Named(name)`. They cannot be bridged across the Swift FFI, so the trait-bridge
/// generator skips them and falls back to the trait's default impl.
fn return_type_references_trait(ty: &TypeRef, api: &ApiSurface) -> bool {
    match ty {
        TypeRef::Named(name) => {
            api.types.iter().any(|t| t.is_trait && &t.name == name) || api.excluded_trait_names.contains(name)
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => return_type_references_trait(inner, api),
        TypeRef::Map(k, v) => return_type_references_trait(k, api) || return_type_references_trait(v, api),
        _ => false,
    }
}

/// Emit one `impl Trait for SwiftWrapper` method body.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_inbound_method_impl(
    out: &mut String,
    method: &MethodDef,
    trait_snake: &str,
    trait_argument: &str,
    trait_name: &str,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
    error_type: &str,
    emit_plugin: bool,
    lifetime_type_names: &HashSet<String>,
    api: &ApiSurface,
    forwarded_defaulted: &HashSet<String>,
    wrapper_name: &str,
) {
    if emit_plugin && return_type_references_trait(&method.return_type, api) {
        return;
    }

    let method_snake = method.name.to_snake_case();

    let receiver_token = match &method.receiver {
        Some(crate::core::ir::ReceiverKind::RefMut) => "&mut self",
        Some(crate::core::ir::ReceiverKind::Owned) => "self",
        _ => "&self",
    };
    let mut sig_params = vec![receiver_token.to_string()];
    for p in &method.params {
        let mut prefix = String::new();
        if p.is_ref {
            prefix.push('&');
        }
        if p.is_mut {
            prefix.push_str("mut ");
        }
        let inner_ty = if p.is_ref {
            match &p.ty {
                TypeRef::Vec(inner) => {
                    let elem = inbound_native_ty_owned(inner, source_crate, type_paths);
                    format!("[{elem}]")
                }
                TypeRef::Named(name) => {
                    let base = resolve_named_path(name, source_crate, type_paths);
                    if lifetime_type_names.contains(name.as_str()) {
                        format!("{base}<'_>")
                    } else {
                        base
                    }
                }
                other => inbound_native_ty(other, source_crate, type_paths),
            }
        } else {
            inbound_native_ty_owned(&p.ty, source_crate, type_paths)
        };
        let full_ty = if p.optional {
            format!("Option<{prefix}{inner_ty}>")
        } else {
            format!("{prefix}{inner_ty}")
        };
        sig_params.push(format!("{}: {full_ty}", p.name.to_snake_case()));
    }

    let return_ty = inbound_impl_return_type(method, source_crate, type_paths, error_type);

    let async_kw = if method.is_async { "async " } else { "" };
    let params = sig_params.join(", ");
    out.push_str(&crate::backends::swift::template_env::render(
        "inbound_method_open.rs.jinja",
        crate::alef_context! {
            async_kw => async_kw,
            method_snake => &method_snake,
            params => &params,
            return_ty => &return_ty,
        },
    ));

    for p in &method.params {
        if let Some(line) = inbound_param_to_bridge(p) {
            out.push_str(&crate::backends::swift::template_env::render(
                "inbound_method_binding.rs.jinja",
                crate::alef_context! {
                    line => &line,
                },
            ));
        }
    }

    let is_defaulted = forwarded_defaulted.contains(&method.name);
    let call_args: Vec<String> = method
        .params
        .iter()
        .map(|p| inbound_call_arg(p, is_defaulted))
        .collect();
    let call_args_str = call_args.join(", ");
    let direct_call = format!("self.inner.alef_{method_snake}({call_args_str})");
    let default_delegate = is_defaulted.then(|| default_delegate_name_for_wrapper(wrapper_name, method));
    let delegate_args = method
        .params
        .iter()
        .map(|p| p.name.to_snake_case())
        .collect::<Vec<_>>()
        .join(", ");
    let await_suffix = if method.is_async { ".await" } else { "" };
    let call_expr = if let Some(delegate) = default_delegate.as_deref() {
        let capture = if method.is_async {
            let box_name = format!("Swift{trait_name}Box");
            let join = if method.error_type.is_some() {
                format!(
                    ".await.map_err(|e| plugin_error_from_string(format!(\"swift {trait_snake}.{method_snake} blocking task failed: {{e}}\"){trait_argument}))?"
                )
            } else {
                ".await.expect(\"swift blocking task panicked\")".to_string()
            };
            // Bind the shim arguments into fresh locals before the `move` closure: the closure
            // owns them, while the original parameters must stay live for the default-delegate
            // fallback after `.await`.
            let mut arg_bindings = String::new();
            let blocking_args: Vec<String> = method
                .params
                .iter()
                .zip(call_args.iter())
                .map(|(p, arg_expr)| {
                    let param_snake = p.name.to_snake_case();
                    let local = format!("__alef_call_arg_{param_snake}");
                    arg_bindings.push_str(&format!("        let {local} = {arg_expr};\n"));
                    local
                })
                .collect();
            let blocking_args_str = blocking_args.join(", ");
            format!(
                "{arg_bindings}        let (__alef_reply, __alef_is_default) = {{\n            let __alef_inner_addr = &self.inner as *const ffi::{box_name} as usize;\n            tokio::task::spawn_blocking(move || {{\n                // SAFETY: `self` is borrowed by this async method for the whole await, so the\n                // wrapper outlives the blocking task.\n                let inner = unsafe {{ &*(__alef_inner_addr as *const ffi::{box_name}) }};\n                let __alef_reply = inner.alef_{method_snake}({blocking_args_str});\n                let __alef_is_default = inner.alef_bridge_last_call_was_default();\n                (__alef_reply, __alef_is_default)\n            }}){join}\n        }};\n"
            )
        } else {
            format!(
                "        let (__alef_reply, __alef_is_default) = crate::alef_run_off_worker(|| {{\n            let __alef_reply = self.inner.alef_{method_snake}({call_args_str});\n            let __alef_is_default = self.inner.alef_bridge_last_call_was_default();\n            (__alef_reply, __alef_is_default)\n        }});\n"
            )
        };
        out.push_str(&capture);
        out.push_str(&format!(
            "        if __alef_is_default {{\n            return {delegate}(self).{}({delegate_args}){await_suffix};\n        }}\n",
            method.name,
        ));
        "__alef_reply".to_string()
    } else if method.is_async {
        // The extern "Swift" shim is a synchronous call: it runs on the caller's thread and can
        // block on I/O or CPU work (OCR, file reads). Move it to the blocking pool so the async
        // runtime worker stays free. The `&self` borrow is held by this async method across the
        // await, so the raw address cannot dangle.
        let box_name = format!("Swift{trait_name}Box");
        let join = if method.error_type.is_some() {
            format!(
                ".await.map_err(|e| plugin_error_from_string(format!(\"swift {trait_snake}.{method_snake} blocking task failed: {{e}}\"){trait_argument}))?"
            )
        } else {
            ".await.expect(\"swift blocking task panicked\")".to_string()
        };
        format!(
            "{{\n            let __alef_inner_addr = &self.inner as *const ffi::{box_name} as usize;\n            tokio::task::spawn_blocking(move || {{\n                // SAFETY: `self` is borrowed by this async method for the whole await, so the\n                // wrapper outlives the blocking task.\n                let inner = unsafe {{ &*(__alef_inner_addr as *const ffi::{box_name}) }};\n                inner.alef_{method_snake}({call_args_str})\n            }}){join}\n        }}"
        )
    } else {
        // The extern "Swift" shim is a synchronous call into the Swift host. Run it off an
        // async worker when the core calls from one; a current-thread runtime (or a caller
        // outside any runtime) keeps the direct call.
        format!("crate::alef_run_off_worker(|| {direct_call})")
    };

    let opaque_type_names: std::collections::HashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    if let Some(writeback) = crate::codegen::generators::trait_bridge::writeback_param(method, &opaque_type_names) {
        let native_ty = inbound_native_return_ty(&writeback.ty, source_crate, type_paths);
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_method_writeback.rs.jinja",
            crate::alef_context! {
                call_expr => &call_expr,
                native_ty => native_ty,
                trait_argument => trait_argument,
                trait_snake => trait_snake,
                method_snake => &method_snake,
                wrapper => wrapper_name,
                param => &writeback.name,
                has_error => method.error_type.is_some(),
            },
        ));
        out.push_str("    }\n\n");
        return;
    }

    let is_mime_types_pattern = method.returns_ref
        && matches!(&method.return_type, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String));
    let decode_fallback = if inbound_return_type_has_default(&method.return_type, api) {
        Some("Default::default()".to_string())
    } else {
        default_delegate
            .as_deref()
            .map(|delegate| format!("{delegate}(self).{}({delegate_args}){await_suffix}", method.name))
    };
    let has_decode_fallback = decode_fallback.is_some();
    let decode_fallback_expr = decode_fallback.as_deref().unwrap_or("");

    if method.error_type.is_some() {
        if matches!(method.return_type, TypeRef::Unit) {
            out.push_str(&crate::backends::swift::template_env::render(
                "inbound_method_result_unit.rs.jinja",
                crate::alef_context! {
                    call_expr => &call_expr,
                    trait_argument => trait_argument,
                },
            ));
        } else {
            let native_ty = inbound_native_return_ty(&method.return_type, source_crate, type_paths);
            out.push_str(&crate::backends::swift::template_env::render(
                "inbound_method_result_value.rs.jinja",
                crate::alef_context! {
                    call_expr => &call_expr,
                    native_ty => &native_ty,
                    trait_argument => trait_argument,
                },
            ));
        }
    } else if is_mime_types_pattern {
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_method_mime_types.rs.jinja",
            crate::alef_context! {
                call_expr => &call_expr,
            },
        ));
    } else if is_vec_of_named(&method.return_type) {
        // alef-tasks #308: `Vec<Named>` crosses per-element (`Vec<String>`), not as one JSON
        // blob, so it needs its own decode -- `needs_inbound_json_bridge` deliberately excludes
        // this shape (see the rule in `plugin_inbound::inbound_bridge_type`). `call_expr` really
        // returns `Vec<String>` here (matching `inbound_bridge_type`'s extern-block type), and
        // each element is decoded on its own, then collected into the native `Vec<T>`. ~keep
        let elem_native_ty = match &method.return_type {
            TypeRef::Vec(inner) => inbound_native_return_ty(inner, source_crate, type_paths),
            _ => unreachable!("is_vec_of_named guarantees a Vec"),
        };
        let native_ty = inbound_native_return_ty(&method.return_type, source_crate, type_paths);
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_method_json_vec_return.rs.jinja",
            crate::alef_context! {
                call_expr => &call_expr,
                elem_native_ty => &elem_native_ty,
                native_ty => &native_ty,
                trait_snake => trait_snake,
                method_snake => &method_snake,
                wrapper => wrapper_name,
                has_default_fallback => has_decode_fallback,
                fallback_expr => decode_fallback_expr,
            },
        ));
    } else if is_optional_vec_of_named(&method.return_type) {
        // alef-tasks #333: `Optional<Vec<Named>>` extends the #308 per-element rule through the
        // `Option` wrapper -- `inbound_bridge_type` declares `Option<Vec<String>>` for the extern
        // block, so `call_expr` really returns that shape here. `needs_inbound_json_bridge`
        // deliberately excludes this shape too (its blanket `Optional(_) => true` would otherwise
        // route it into the single-blob branch below, which expects `call_expr` to be a bare
        // `String` and would not compile against an `Option<Vec<String>>` value). `None` passes
        // through unchanged; each `Some` element is decoded on its own. See the rule in
        // `plugin_inbound::inbound_bridge_type`. ~keep
        let inner_vec = match &method.return_type {
            TypeRef::Optional(inner) => inner.as_ref(),
            _ => unreachable!("is_optional_vec_of_named guarantees an Optional"),
        };
        let elem_native_ty = match inner_vec {
            TypeRef::Vec(inner) => inbound_native_return_ty(inner, source_crate, type_paths),
            _ => unreachable!("is_optional_vec_of_named guarantees an inner Vec"),
        };
        let vec_native_ty = format!("Vec<{elem_native_ty}>");
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_method_json_optional_vec_return.rs.jinja",
            crate::alef_context! {
                call_expr => &call_expr,
                elem_native_ty => &elem_native_ty,
                vec_native_ty => &vec_native_ty,
                trait_snake => trait_snake,
                method_snake => &method_snake,
                wrapper => wrapper_name,
                has_default_fallback => has_decode_fallback,
                fallback_expr => decode_fallback_expr,
            },
        ));
    } else if needs_inbound_json_bridge(&method.return_type) {
        let native_ty = inbound_native_return_ty(&method.return_type, source_crate, type_paths);
        out.push_str(&crate::backends::swift::template_env::render(
            "inbound_method_json_return.rs.jinja",
            crate::alef_context! {
                call_expr => &call_expr,
                native_ty => &native_ty,
                trait_snake => trait_snake,
                method_snake => &method_snake,
                wrapper => wrapper_name,
                has_default_fallback => has_decode_fallback,
                fallback_expr => decode_fallback_expr,
            },
        ));
    } else {
        match &method.return_type {
            TypeRef::Unit => out.push_str(&crate::backends::swift::template_env::render(
                "inbound_method_unit_call.rs.jinja",
                crate::alef_context! {
                    call_expr => &call_expr,
                },
            )),
            _ => out.push_str(&crate::backends::swift::template_env::render(
                "inbound_method_value_call.rs.jinja",
                crate::alef_context! {
                    call_expr => &call_expr,
                },
            )),
        }
    }

    out.push_str("    }\n\n");
}

/// Convert a trait param into its bridged FFI form via a `let` binding when needed.
fn inbound_param_to_bridge(p: &ParamDef) -> Option<String> {
    let local = inbound_local_name(p);
    let name = p.name.to_snake_case();

    if is_vec_of_named(&p.ty) {
        // alef-tasks #308: mirror of the per-element return decode above. The extern "Swift"
        // declaration expects `Vec<String>` (`inbound_bridge_type`), so each native element is
        // encoded on its own before the call, rather than serializing the whole Vec as one blob.
        return Some(inbound_vec_named_param_bridge(p));
    }

    if needs_inbound_json_bridge(&p.ty) {
        if p.optional {
            return Some(format!(
                "let {local} = {name}.as_ref().map(|v| ::serde_json::to_string(v).expect(\"serializable param {name}\"));"
            ));
        }
        return Some(format!(
            "let {local} = ::serde_json::to_string(&{name}).expect(\"serializable param {name}\");"
        ));
    }

    if p.optional {
        return match &p.ty {
            TypeRef::Path => Some(format!(
                "let {local} = {name}.as_ref().map(|v| v.to_string_lossy().into_owned());"
            )),
            TypeRef::Bytes if p.is_ref => Some(format!("let {local} = {name}.map(|v| v.to_vec());")),
            TypeRef::String if p.is_ref => Some(format!("let {local} = {name}.map(|v| v.to_string());")),
            TypeRef::Vec(_) if p.is_ref => Some(format!("let {local} = {name}.map(|v| v.to_vec());")),
            _ => None,
        };
    }

    match &p.ty {
        TypeRef::Path => Some(format!("let {local} = {name}.to_string_lossy().into_owned();")),
        TypeRef::Bytes => {
            if p.is_ref {
                Some(format!("let {local} = {name}.to_vec();"))
            } else {
                None
            }
        }
        TypeRef::String => {
            if p.is_ref {
                Some(format!("let {local} = {name}.to_string();"))
            } else {
                None
            }
        }
        TypeRef::Vec(_) if p.is_ref => Some(format!("let {local} = {name}.to_vec();")),
        _ => None,
    }
}

/// Emit the `let` binding that encodes a `Vec<Named>` param element-wise into `Vec<String>`,
/// matching the `Vec<String>` the extern "Swift" declaration expects (`inbound_bridge_type`).
/// A single `serde_json::to_string` of the whole `Vec` would produce one `String`, not a
/// `Vec<String>`, and would not compile against the extern block's param type. ~keep
fn inbound_vec_named_param_bridge(p: &ParamDef) -> String {
    let local = inbound_local_name(p);
    let name = p.name.to_snake_case();
    let elem_encode = "::serde_json::to_string(e)";
    if p.optional {
        format!(
            "let {local} = {name}.as_ref().map(|v| v.iter().map(|e| {elem_encode}.expect(\"serializable param {name} element\")).collect::<Vec<String>>());"
        )
    } else {
        format!(
            "let {local} = {name}.iter().map(|e| {elem_encode}.expect(\"serializable param {name} element\")).collect::<Vec<String>>();"
        )
    }
}

fn inbound_local_name(p: &ParamDef) -> String {
    if inbound_param_needs_json(p) {
        inbound_binding_name(p)
    } else if inbound_param_needs_owned_bridge(p) {
        format!("__alef_{}_bridge", p.name.to_snake_case())
    } else {
        p.name.to_snake_case()
    }
}

/// Expression passed to the Swift shim call. A forwarded Rust-defaulted method needs its
/// original parameter bindings intact for the fallback delegate call after the shim
/// returns, so unconverted owned parameters are cloned rather than moved.
fn inbound_call_arg(p: &ParamDef, preserve_for_default_delegate: bool) -> String {
    let local = inbound_local_name(p);
    if !preserve_for_default_delegate
        || inbound_param_needs_json(p)
        || inbound_param_needs_owned_bridge(p)
        || inbound_param_is_copy(p)
    {
        return local;
    }
    format!("{local}.clone()")
}

/// Whether the native Rust return type used after JSON decoding implements `Default`, so
/// an infallible method can log and return a default on malformed JSON. Containers are always
/// defaultable; named structs/enums only when the IR saw a `Default` impl.
fn inbound_return_type_has_default(ty: &TypeRef, api: &ApiSurface) -> bool {
    match ty {
        TypeRef::Named(name) => api
            .types
            .iter()
            .find(|t| t.name.as_str() == name.as_str())
            .map(|t| t.has_default)
            .or_else(|| {
                api.enums
                    .iter()
                    .find(|e| e.name.as_str() == name.as_str())
                    .map(|e| e.has_default)
            })
            .unwrap_or(false),
        _ => true,
    }
}

fn inbound_param_is_copy(p: &ParamDef) -> bool {
    if p.is_ref {
        return true;
    }
    matches!(
        &p.ty,
        TypeRef::Primitive(_) | TypeRef::Char | TypeRef::Duration | TypeRef::Unit
    )
}

/// The bridge-local name a serialized parameter binds to.
///
/// It must differ from the parameter name: a `&mut` DTO parameter is written back after the call
/// (`*result = __updated`), and a `let result = serde_json::to_string(&result)` shadow would make
/// `result` a `String` there. One rule for every serialized parameter, so a read-only one does not
/// teach the next author the shadowing form. ~keep
fn inbound_binding_name(p: &ParamDef) -> String {
    format!("__alef_{}_json", p.name.to_snake_case())
}

fn inbound_param_needs_json(p: &ParamDef) -> bool {
    is_vec_of_named(&p.ty) || needs_inbound_json_bridge(&p.ty)
}

/// Whether the bridge creates an owned local for this parameter without JSON-bridging it
/// (`String` -> `String`, `&[T]` -> `Vec<T>`, `&Path` -> `String`). The original
/// parameter binding must stay unshadowed so a Rust-default delegate call can reuse it.
fn inbound_param_needs_owned_bridge(p: &ParamDef) -> bool {
    matches!(&p.ty, TypeRef::Path) || (p.is_ref && matches!(&p.ty, TypeRef::Bytes | TypeRef::String | TypeRef::Vec(_)))
}

/// FFI shim return type for `extern "Swift"` declarations.
///
/// Returns `String` for fallible methods (carrying a JSON envelope `{"ok": ...}` /
/// `{"err": "..."}`) instead of `Result<T, String>`. swift-bridge 0.1.59's
/// `Result<RustString, RustString>` codegen has a bug — `convert_ffi_result_ok_value_to_rust_value`
/// emits `result.ok_or_err` on a bare `*mut RustString` instead of the `ResultPtrAndPtr`
/// wrapper, producing `error[E0609]: no field 'ok_or_err' on type '*mut RustString'`.
/// Encoding the result as a JSON envelope sidesteps the limitation while preserving the
/// error-channel semantics; the Rust-side wrapper deserialises and reconstitutes the
/// `Result` after the FFI call.
pub(super) fn inbound_return_type(method: &MethodDef) -> String {
    if method.error_type.is_some() {
        return "String".to_string();
    }
    inbound_bridge_type(&method.return_type)
}

fn inbound_impl_return_type(
    method: &MethodDef,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
    error_type: &str,
) -> String {
    if method.returns_ref
        && let TypeRef::Vec(inner) = &method.return_type
    {
        let elem = match inner.as_ref() {
            TypeRef::String => "&'static str".to_string(),
            other => inbound_native_ty(other, source_crate, type_paths),
        };
        return format!("&'static [{elem}]");
    }

    let inner = inbound_native_ty_owned(&method.return_type, source_crate, type_paths);
    if method.error_type.is_some() {
        if matches!(method.return_type, TypeRef::Unit) {
            result_type(source_crate, error_type, "()")
        } else {
            result_type(source_crate, error_type, &inner)
        }
    } else {
        inner
    }
}

pub(super) fn result_type(source_crate: &str, error_type: &str, ok_type: &str) -> String {
    format!(
        "std::result::Result<{ok_type}, {}>",
        error_type_path(source_crate, error_type)
    )
}

pub(super) fn error_type_path(source_crate: &str, error_type: &str) -> String {
    if error_type.contains("::") || error_type.contains('<') {
        error_type.to_string()
    } else {
        format!("{source_crate}::{error_type}")
    }
}

/// Resolve a Named type to its fully-qualified Rust path. Falls back to `{source_crate}::{name}`
/// when the lookup misses (covers shared types declared at the crate root).
fn resolve_named_path(
    name: &str,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    if let Some(path) = type_paths.get(name) {
        return path.replace('-', "_");
    }
    format!("{source_crate}::{name}")
}

/// Render the owned native return type (used in JSON-deserialise calls). Named types are
/// resolved via `type_paths`. Inner types in containers use the owned form.
fn inbound_native_return_ty(
    ty: &TypeRef,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    match ty {
        TypeRef::Named(name) => resolve_named_path(name, source_crate, type_paths),
        TypeRef::Vec(inner) => format!("Vec<{}>", inbound_native_return_ty(inner, source_crate, type_paths)),
        TypeRef::Optional(inner) => format!("Option<{}>", inbound_native_return_ty(inner, source_crate, type_paths)),
        TypeRef::Map(k, v) => format!(
            "::std::collections::HashMap<{}, {}>",
            inbound_native_return_ty(k, source_crate, type_paths),
            inbound_native_return_ty(v, source_crate, type_paths)
        ),
        TypeRef::String => "String".to_string(),
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::Path => "::std::path::PathBuf".to_string(),
        _ => swift_bridge_rust_type(ty),
    }
}

/// Render a TypeRef in its native (non-bridged) Rust form, qualifying Named types via
/// `type_paths`. Used for the `impl Trait` signature.
fn inbound_native_ty(
    ty: &TypeRef,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    match ty {
        TypeRef::Unit => "()".to_string(),
        TypeRef::String => "str".to_string(),
        TypeRef::Bytes => "[u8]".to_string(),
        TypeRef::Path => "::std::path::Path".to_string(),
        TypeRef::Char => "char".to_string(),
        TypeRef::Json => "::serde_json::Value".to_string(),
        TypeRef::Duration => "::std::time::Duration".to_string(),
        TypeRef::Primitive(p) => primitive_str(p).to_string(),
        TypeRef::Named(name) => resolve_named_path(name, source_crate, type_paths),
        TypeRef::Vec(inner) => format!("Vec<{}>", inbound_native_ty_owned(inner, source_crate, type_paths)),
        TypeRef::Optional(inner) => format!("Option<{}>", inbound_native_ty_owned(inner, source_crate, type_paths)),
        TypeRef::Map(k, v) => format!(
            "::std::collections::HashMap<{}, {}>",
            inbound_native_ty_owned(k, source_crate, type_paths),
            inbound_native_ty_owned(v, source_crate, type_paths)
        ),
    }
}

/// Owned form (for use inside `Vec`/`Option`/`HashMap`): swap unsized types (`str`,
/// `[u8]`, `Path`) with their owned equivalents.
fn inbound_native_ty_owned(
    ty: &TypeRef,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    match ty {
        TypeRef::String => "String".to_string(),
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::Path => "::std::path::PathBuf".to_string(),
        _ => inbound_native_ty(ty, source_crate, type_paths),
    }
}

fn primitive_str(p: &crate::core::ir::PrimitiveType) -> &'static str {
    use crate::core::ir::PrimitiveType::*;
    match p {
        Bool => "bool",
        I8 => "i8",
        I16 => "i16",
        I32 => "i32",
        I64 => "i64",
        Isize => "isize",
        U8 => "u8",
        U16 => "u16",
        U32 => "u32",
        U64 => "u64",
        Usize => "usize",
        F32 => "f32",
        F64 => "f64",
    }
}

/// UNVERIFIED end-to-end by any compile gate: `trait_box_swiftpm_compile.rs` only compiles the
/// generator's outbound `gen_bindings` output, never the `gen_rust_crate` Rust source these
/// functions produce. These unit tests are the only coverage for alef-tasks #308's fix. ~keep
#[cfg(test)]
mod tests;

#[cfg(test)]
mod writeback_tests;
