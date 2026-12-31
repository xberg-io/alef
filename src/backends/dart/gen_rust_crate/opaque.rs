use super::streaming::emit_streaming_sink_method;
use crate::codegen::generators::binding_helpers::map_argument;
use std::collections::HashSet;

use crate::codegen::generators::type_paths::resolve_type_path;
use crate::codegen::naming::{PublicIdentifierKind, public_host_identifier};
use crate::core::config::{AdapterConfig, Language, ResolvedCrateConfig};
use crate::core::ir::{CoreWrapper, EnumDef, FieldDef, MethodDef, ReceiverKind, TypeDef, TypeRef};

use super::{bridge_fn, conversions};

pub(super) fn has_duration_or_path_field(ty: &TypeRef) -> bool {
    use crate::core::ir::PrimitiveType;
    match ty {
        TypeRef::Duration | TypeRef::Path | TypeRef::Json => true,
        TypeRef::Primitive(p) => !matches!(p, PrimitiveType::I64 | PrimitiveType::F64 | PrimitiveType::Bool),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => has_duration_or_path_field(inner),
        _ => false,
    }
}

/// Whether the mirror field and the core field can differ in size or layout, so a struct holding
/// it cannot be transmuted.
pub(super) fn mirror_layout_differs(field: &FieldDef) -> bool {
    fn differs(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Char | TypeRef::Map(_, _) => true,
            TypeRef::Optional(inner) => differs(inner) || has_duration_or_path_field(inner),
            TypeRef::Vec(inner) => {
                matches!(**inner, TypeRef::Bytes) || differs(inner) || has_duration_or_path_field(inner)
            }
            other => has_duration_or_path_field(other),
        }
    }
    differs(&field.ty)
        || field.core_wrapper != CoreWrapper::None
        || field.vec_inner_core_wrapper != CoreWrapper::None
        || field.newtype_wrapper.is_some()
        || field.is_boxed
}

/// Returns true if `f` has any param the Dart bridge cannot reconstruct.
///
/// Currently the only such case is `Vec<(Vec<u8>, …)>` — a tuple-of-bytes
/// container whose IR-flattened form (`Vec<String>`) cannot be losslessly
/// converted back into `Vec<(Vec<u8>, T)>`. Skipping the function entirely
/// at the bridge surface is preferred over emitting a panicking shim.
pub(super) fn has_unbridgeable_param(f: &crate::core::ir::FunctionDef) -> bool {
    for p in &f.params {
        let Some(orig) = p.original_type.as_deref() else {
            continue;
        };
        let stripped_orig = orig.replace(' ', "");
        if stripped_orig.starts_with("Vec(Named(\"(Vec<u8>,") {
            return true;
        }
    }
    false
}

/// Emit an `impl TypeName { }` block for an opaque type that exposes methods.
///
/// FRB v2 generates Dart-side instance methods on opaque handles only when the
/// bridge crate contains `impl TypeName { #[frb] pub fn method(...) }` blocks.
/// Without these blocks FRB emits an empty abstract class with no methods.
///
/// Each method body delegates to `self.inner.method_name(...)` after converting
/// mirror-type parameters to the core type via `unsafe { transmute }` (for types
/// whose mirror layout is identical to core) or `From` conversion (for sanitized
/// types). Async methods use `.await` and return `Result<MirrorType, String>`.
///
/// Methods listed in `stub_methods` are omitted from the FRB surface; unsupported
/// methods should be hidden with explicit backend config instead of generated as
/// callable runtime fallbacks.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_opaque_impl_block(
    out: &mut String,
    ty: &TypeDef,
    source_crate_name: &str,
    stub_methods: &[String],
    types_needing_from_conversion: &HashSet<String>,
    opaque_type_names: &HashSet<String>,
    streaming_adapters: &std::collections::HashMap<String, &AdapterConfig>,
    config: &ResolvedCrateConfig,
    type_paths: &std::collections::HashMap<String, String>,
    mirror_type_names: &HashSet<String>,
    errors: &[crate::core::ir::ErrorDef],
) -> anyhow::Result<()> {
    let type_name = &ty.name;

    let mut trait_uses: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    fn collect_named(ty: &crate::core::ir::TypeRef, out: &mut std::collections::BTreeSet<String>) {
        use crate::core::ir::TypeRef;
        match ty {
            TypeRef::Named(n) => {
                out.insert(n.clone());
            }
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect_named(inner, out),
            TypeRef::Map(k, v) => {
                collect_named(k, out);
                collect_named(v, out);
            }
            _ => {}
        }
    }
    let mut named_refs: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for method in &ty.methods {
        if stub_methods.contains(&method.name) {
            continue;
        }
        if method.sanitized {
            let adapter_key = format!("{type_name}.{}", method.name);
            if !streaming_adapters.contains_key(&adapter_key) {
                continue;
            }
        }
        if let Some(path) = method.trait_source.as_deref() {
            trait_uses.insert(path.to_string());
        }
        for p in &method.params {
            collect_named(&p.ty, &mut named_refs);
        }
        collect_named(&method.return_type, &mut named_refs);
    }
    //   - already have a `#[frb(mirror(TypeName))]` struct in scope (would cause E0255
    for name in &named_refs {
        if name == type_name {
            continue;
        }
        if mirror_type_names.contains(name) || opaque_type_names.contains(name) {
            continue;
        }
        if let Some(path) = type_paths.get(name)
            && path.contains("::")
        {
            trait_uses.insert(path.clone());
        }
    }
    let impl_cfg = super::helpers::widen_opaque_wrapper_cfg(ty.cfg.as_deref().unwrap_or(""));
    for path in &trait_uses {
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_use.rs.jinja",
            crate::alef_context! {
                path => path.as_str(),
                source_cfg => impl_cfg.as_str(),
            },
        ));
    }

    out.push_str(&crate::backends::dart::template_env::render(
        "rust_impl_open.rs.jinja",
        crate::alef_context! {
            type_name => type_name,
            source_cfg => impl_cfg.as_str(),
        },
    ));

    for method in &ty.methods {
        let method_name = &method.name;
        if stub_methods.contains(method_name) {
            continue;
        }

        if method.sanitized {
            let adapter_key = format!("{type_name}.{method_name}");
            if let Some(adapter) = streaming_adapters.get(&adapter_key) {
                emit_streaming_sink_method(out, method_name, adapter, errors, config)?;
            } else {
                out.push_str(&crate::backends::dart::template_env::render(
                    "rust_skipped_sanitized_method_comment.rs.jinja",
                    crate::alef_context! {
                        method_name => method_name,
                    },
                ));
            }
            continue;
        }

        if method.is_static {
            emit_static_opaque_method(
                out,
                ty,
                method,
                source_crate_name,
                types_needing_from_conversion,
                opaque_type_names,
                errors,
                type_paths,
            );
            continue;
        }

        emit_opaque_method(
            out,
            method,
            source_crate_name,
            types_needing_from_conversion,
            opaque_type_names,
            errors,
            type_paths,
        );
    }
    out.push_str("}\n");
    Ok(())
}

/// Emit one method inside an `impl TypeName { }` block for an FRB opaque type.
fn emit_opaque_method(
    out: &mut String,
    method: &MethodDef,
    source_crate_name: &str,
    types_needing_from_conversion: &HashSet<String>,
    opaque_type_names: &HashSet<String>,
    errors: &[crate::core::ir::ErrorDef],
    type_paths: &std::collections::HashMap<String, String>,
) {
    use bridge_fn::frb_rust_type_mirror;

    let method_name = &method.name;

    let self_param = match &method.receiver {
        Some(ReceiverKind::RefMut) => "&mut self",
        Some(ReceiverKind::Owned) => "self",
        _ => "&self",
    };

    let params: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            let rust_ty = frb_rust_type_mirror(&p.ty, p.optional);
            let borrow = p.is_ref
                && !p.is_mut
                && !p.optional
                && matches!(&p.ty, TypeRef::Named(name) if opaque_type_names.contains(name));
            let reference = if borrow { "&" } else { "" };
            format!("{}: {reference}{rust_ty}", p.name)
        })
        .collect();

    let async_kw = if method.is_async { "async " } else { "" };

    let has_error = method.error_type.is_some();
    let ret_ty = if has_error {
        let ok_ty = frb_rust_type_mirror(&method.return_type, false);
        format!(
            "Result<{ok_ty}, {}>",
            super::error_bridge::result_error_type(method.error_type.as_deref(), errors)
        )
    } else {
        frb_rust_type_mirror(&method.return_type, false)
    };

    let params_str = params.join(", ");
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_opaque_method_open.rs.jinja",
        crate::alef_context! {
            async_kw => async_kw,
            method_name => method_name,
            self_param => self_param,
            params_str => params_str.as_str(),
            ret_ty => ret_ty.as_str(),
        },
    ));

    emit_opaque_method_body(
        out,
        method,
        source_crate_name,
        types_needing_from_conversion,
        opaque_type_names,
        errors,
        type_paths,
    );

    out.push_str("    }\n");
}

/// Emit a static method inside an `impl TypeName { }` block for an FRB opaque type.
///
/// Static methods are bridged as `pub fn method_name(params...) -> Result<ReturnType, String>`
/// without a receiver. The body calls `TypeName::method_name(...)` on the core type directly.
#[allow(clippy::too_many_arguments)]
fn emit_static_opaque_method(
    out: &mut String,
    ty: &TypeDef,
    method: &MethodDef,
    source_crate_name: &str,
    types_needing_from_conversion: &HashSet<String>,
    opaque_type_names: &HashSet<String>,
    errors: &[crate::core::ir::ErrorDef],
    type_paths: &std::collections::HashMap<String, String>,
) {
    use bridge_fn::frb_rust_type_mirror;

    let method_name = &method.name;

    let params: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            let rust_ty = frb_rust_type_mirror(&p.ty, p.optional);
            format!("{}: {rust_ty}", p.name)
        })
        .collect();

    let async_kw = if method.is_async { "async " } else { "" };

    let has_error = method.error_type.is_some();
    let ret_ty = if has_error {
        let ok_ty = frb_rust_type_mirror(&method.return_type, false);
        format!(
            "Result<{ok_ty}, {}>",
            super::error_bridge::result_error_type(method.error_type.as_deref(), errors)
        )
    } else {
        frb_rust_type_mirror(&method.return_type, false)
    };

    let params_str = params.join(", ");
    out.push_str(&crate::backends::dart::template_env::render(
        "rust_static_opaque_method_open.rs.jinja",
        crate::alef_context! {
            async_kw => async_kw,
            method_name => method_name,
            params_str => params_str.as_str(),
            ret_ty => ret_ty.as_str(),
        },
    ));

    emit_static_opaque_method_body(
        out,
        ty,
        method,
        source_crate_name,
        types_needing_from_conversion,
        opaque_type_names,
        errors,
        type_paths,
    );

    out.push_str("    }\n");
}

/// Emit the body of a static method inside an opaque-type `impl` block.
///
/// Converts each parameter from the local mirror type to the core type, calls
/// `CoreTypeName::method_name(...)` statically, and wraps the return value in the mirror type.
#[allow(clippy::too_many_arguments)]
fn emit_static_opaque_method_body(
    out: &mut String,
    ty: &TypeDef,
    method: &MethodDef,
    source_crate_name: &str,
    types_needing_from_conversion: &HashSet<String>,
    opaque_type_names: &HashSet<String>,
    errors: &[crate::core::ir::ErrorDef],
    type_paths: &std::collections::HashMap<String, String>,
) {
    use conversions::frb_rust_type_inner;

    let method_name = &method.name;
    let type_name = &ty.name;
    let core_type_path = resolve_type_path(type_name, source_crate_name, type_paths);

    let call_args: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            if let Some(argument) = bridge_fn::method_newtype_argument(p) {
                return argument;
            }
            if let Some(argument) = conversions::duration_call_arg(p).or_else(|| conversions::nested_call_arg(p)) {
                return argument;
            }
            if conversions::is_widened_primitive_vec(&p.ty) {
                return conversions::dart_call_arg(p);
            }
            if let Some(argument) = map_argument(p, &p.name, true) {
                return argument;
            }
            let param_name = &p.name;
            match &p.ty {
                TypeRef::Named(mirror_name) => {
                    if opaque_type_names.contains(mirror_name.as_str()) {
                        if p.optional {
                            return format!("{param_name}.map(|h| h.inner)");
                        }
                        if p.is_ref {
                            return format!("&{param_name}.inner");
                        }
                        return format!("{param_name}.inner");
                    }
                    let core_ty = resolve_type_path(mirror_name, source_crate_name, type_paths);
                    if types_needing_from_conversion.contains(mirror_name.as_str()) {
                        if p.optional {
                            format!("{param_name}.map({core_ty}::from)")
                        } else if p.is_ref {
                            format!("&{core_ty}::from({param_name})")
                        } else {
                            format!("{core_ty}::from({param_name})")
                        }
                    } else {
                        if p.optional {
                            format!("{param_name}.map(|v| unsafe {{ ::std::mem::transmute::<{mirror_name}, {core_ty}>(v) }})")
                        } else if p.is_ref {
                            format!("unsafe {{ ::std::mem::transmute::<&{mirror_name}, &{core_ty}>(&{param_name}) }}")
                        } else {
                            format!("unsafe {{ ::std::mem::transmute::<{mirror_name}, {core_ty}>({param_name}) }}")
                        }
                    }
                }
                TypeRef::Vec(inner) => {
                    if let TypeRef::Named(mirror_name) = inner.as_ref() {
                        let core_ty = resolve_type_path(mirror_name, source_crate_name, type_paths);
                        if types_needing_from_conversion.contains(mirror_name.as_str()) {
                            if p.optional {
                                format!("{param_name}.map(|v| v.into_iter().map({core_ty}::from).collect())")
                            } else {
                                format!("{param_name}.into_iter().map({core_ty}::from).collect()")
                            }
                        } else {
                            if p.optional {
                                format!("{param_name}.map(|v| unsafe {{ ::std::mem::transmute::<Vec<{mirror_name}>, Vec<{core_ty}>>(v) }})")
                            } else {
                                format!("unsafe {{ ::std::mem::transmute::<Vec<{mirror_name}>, Vec<{core_ty}>>({param_name}) }}")
                            }
                        }
                    } else if matches!(inner.as_ref(), TypeRef::String) && p.is_ref && p.vec_inner_is_ref {
                        format!("&{param_name}.iter().map(|s| s.as_str()).collect::<Vec<_>>()")
                    } else if p.is_ref {
                        format!("&{param_name}")
                    } else {
                        param_name.clone()
                    }
                }
                TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => {
                    crate::codegen::generators::core_bytes_from_owned(param_name, p.optional, p.is_ref)
                }
                TypeRef::Bytes => {
                    if p.is_ref && p.optional {
                        format!("{param_name}.as_deref()")
                    } else if p.is_ref {
                        format!("&{param_name}")
                    } else {
                        param_name.clone()
                    }
                }
                TypeRef::Primitive(prim) => {
                    let native = conversions::primitive_name(prim);
                    let frb_ty = frb_rust_type_inner(&TypeRef::Primitive(prim.clone()));
                    if native == frb_ty {
                        param_name.clone()
                    } else if p.optional {
                        format!("{param_name}.map(|v| {})", conversions::from_frb_cast("v", prim, param_name, native))
                    } else {
                        conversions::from_frb_cast(param_name, prim, param_name, native)
                    }
                }
                TypeRef::String => {
                    if p.is_ref && p.optional {
                        format!("{param_name}.as_deref()")
                    } else if p.is_ref {
                        format!("&{param_name}")
                    } else {
                        param_name.clone()
                    }
                }
                _ => param_name.clone(),
            }
        })
        .collect();

    let call_args_str = call_args.join(", ");

    let call = format!("{core_type_path}::{method_name}({call_args_str})");

    let wrap_return = bridge_fn::method_newtype_return(method)
        .unwrap_or_else(|| build_opaque_return_wrap(&method.return_type, method.returns_ref));
    let has_error = method.error_type.is_some();

    emit_opaque_call_return(
        out,
        &call,
        &wrap_return,
        method.is_async,
        has_error,
        super::error_bridge::error_mapper(method.error_type.as_deref(), errors),
    );
}

fn emit_opaque_call_return(
    out: &mut String,
    call: &str,
    wrap_return: &str,
    is_async: bool,
    has_error: bool,
    error_mapper: &str,
) {
    let template = match (is_async, has_error, wrap_return.is_empty()) {
        (true, true, true) => "rust_opaque_call_await_error.rs.jinja",
        (true, true, false) => "rust_opaque_call_await_map_error.rs.jinja",
        (true, false, true) => "rust_opaque_call_await.rs.jinja",
        (true, false, false) => "rust_opaque_call_wrap_await.rs.jinja",
        (false, true, true) => "rust_opaque_call_error.rs.jinja",
        (false, true, false) => "rust_opaque_call_map_error.rs.jinja",
        (false, false, true) => "rust_opaque_call.rs.jinja",
        (false, false, false) => "rust_opaque_call_wrap.rs.jinja",
    };

    let wrap_return_impl = if wrap_return.starts_with("|") {
        if let Some(body_start) = wrap_return.find("|") {
            if let Some(body_end) = wrap_return[body_start + 1..].find("|") {
                let body = &wrap_return[body_start + body_end + 2..].trim();
                body.to_string()
            } else {
                wrap_return.to_string()
            }
        } else {
            wrap_return.to_string()
        }
    } else {
        wrap_return.to_string()
    };

    out.push_str(&crate::backends::dart::template_env::render(
        template,
        crate::alef_context! {
            call => call,
            wrap_return => wrap_return,
            wrap_return_impl => wrap_return_impl.as_str(),
            error_mapper => error_mapper,
        },
    ));
}

/// Emit the body of a method inside an opaque-type `impl` block.
///
/// Converts each parameter from the local mirror type to the core type, calls
/// `self.inner.method_name(...)`, and wraps the return value in the mirror type.
fn emit_opaque_method_body(
    out: &mut String,
    method: &MethodDef,
    source_crate_name: &str,
    types_needing_from_conversion: &HashSet<String>,
    opaque_type_names: &HashSet<String>,
    errors: &[crate::core::ir::ErrorDef],
    type_paths: &std::collections::HashMap<String, String>,
) {
    use conversions::frb_rust_type_inner;

    let method_name = &method.name;
    let has_error = method.error_type.is_some();

    let call_args: Vec<String> = method
        .params
        .iter()
        .map(|p| {
            if let Some(argument) = bridge_fn::method_newtype_argument(p) {
                return argument;
            }
            if let Some(argument) = conversions::duration_call_arg(p).or_else(|| conversions::nested_call_arg(p)) {
                return argument;
            }
            if conversions::is_widened_primitive_vec(&p.ty) {
                return conversions::dart_call_arg(p);
            }
            if let Some(argument) = map_argument(p, &p.name, true) {
                return argument;
            }
            let param_name = &p.name;
            match &p.ty {
                TypeRef::Named(mirror_name) => {
                    if opaque_type_names.contains(mirror_name.as_str()) {
                        if p.optional {
                            return format!("{param_name}.map(|h| h.inner)");
                        }
                        if p.is_mut {
                            return format!("&mut {param_name}.inner");
                        }
                        if p.is_ref {
                            return format!("&{param_name}.inner");
                        }
                        return format!("{param_name}.inner");
                    }
                    let core_ty = resolve_type_path(mirror_name, source_crate_name, type_paths);
                    if types_needing_from_conversion.contains(mirror_name.as_str()) {
                        if p.optional {
                            format!("{param_name}.map({core_ty}::from)")
                        } else if p.is_mut {
                            format!("&mut {core_ty}::from({param_name})")
                        } else if p.is_ref {
                            format!("&{core_ty}::from({param_name})")
                        } else {
                            format!("{core_ty}::from({param_name})")
                        }
                    } else {
                        if p.optional {
                            format!("{param_name}.map(|v| unsafe {{ ::std::mem::transmute::<{mirror_name}, {core_ty}>(v) }})")
                        } else if p.is_mut {
                            format!("unsafe {{ ::std::mem::transmute::<&mut {mirror_name}, &mut {core_ty}>(&mut {param_name}) }}")
                        } else if p.is_ref {
                            format!("unsafe {{ ::std::mem::transmute::<&{mirror_name}, &{core_ty}>(&{param_name}) }}")
                        } else {
                            format!("unsafe {{ ::std::mem::transmute::<{mirror_name}, {core_ty}>({param_name}) }}")
                        }
                    }
                }
                TypeRef::Vec(inner) => {
                    if let TypeRef::Named(mirror_name) = inner.as_ref() {
                        let core_ty = resolve_type_path(mirror_name, source_crate_name, type_paths);
                        if types_needing_from_conversion.contains(mirror_name.as_str()) {
                            if p.optional {
                                format!("{param_name}.map(|v| v.into_iter().map({core_ty}::from).collect::<Vec<_>>())")
                            } else if p.is_ref {
                                format!("&{param_name}.iter().map(|x| {core_ty}::from(x.clone())).collect::<Vec<_>>()")
                            } else {
                                format!("{param_name}.into_iter().map({core_ty}::from).collect::<Vec<_>>()")
                            }
                        } else {
                            if p.optional {
                                format!("{param_name}.map(|v| unsafe {{ ::std::mem::transmute::<Vec<{mirror_name}>, Vec<{core_ty}>>(v) }})")
                            } else if p.is_mut {
                                format!(
                                    "unsafe {{ ::std::slice::from_raw_parts_mut(\
                                        ::std::mem::transmute::<*mut {mirror_name}, *mut {core_ty}>({param_name}.as_mut_ptr()), \
                                        {param_name}.len()) }}"
                                )
                            } else if p.is_ref {
                                format!(
                                    "unsafe {{ ::std::slice::from_raw_parts(\
                                        ::std::mem::transmute::<*const {mirror_name}, *const {core_ty}>({param_name}.as_ptr()), \
                                        {param_name}.len()) }}"
                                )
                            } else {
                                format!("unsafe {{ ::std::mem::transmute::<Vec<{mirror_name}>, Vec<{core_ty}>>({param_name}) }}")
                            }
                        }
                    } else if matches!(inner.as_ref(), TypeRef::String) && p.is_ref && p.vec_inner_is_ref {
                        format!("&{param_name}.iter().map(|s| s.as_str()).collect::<Vec<_>>()")
                    } else if p.is_ref {
                        format!("&{param_name}")
                    } else {
                        param_name.clone()
                    }
                }
                TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => {
                    crate::codegen::generators::core_bytes_from_owned(param_name, p.optional, p.is_ref)
                }
                TypeRef::Bytes => {
                    if p.is_ref && p.optional {
                        format!("{param_name}.as_deref()")
                    } else if p.is_ref {
                        format!("&{param_name}")
                    } else {
                        param_name.clone()
                    }
                }
                TypeRef::Primitive(prim) => {
                    let native = conversions::primitive_name(prim);
                    let frb_ty = frb_rust_type_inner(&TypeRef::Primitive(prim.clone()));
                    if native == frb_ty {
                        param_name.clone()
                    } else if p.optional {
                        format!("{param_name}.map(|v| {})", conversions::from_frb_cast("v", prim, param_name, native))
                    } else {
                        conversions::from_frb_cast(param_name, prim, param_name, native)
                    }
                }
                TypeRef::String => {
                    if p.is_ref && p.optional {
                        format!("{param_name}.as_deref()")
                    } else if p.is_ref {
                        format!("&{param_name}")
                    } else {
                        param_name.clone()
                    }
                }
                TypeRef::Json => {
                    if p.optional {
                        format!("{param_name}.as_deref().and_then(|s| serde_json::from_str(s).ok())")
                    } else {
                        format!("serde_json::from_str(&{param_name}).unwrap_or(serde_json::Value::Null)")
                    }
                }
                TypeRef::Path => {
                    if p.optional {
                        if p.is_ref {
                            format!("{param_name}.as_ref().map(|s| std::path::Path::new(s))")
                        } else {
                            format!("{param_name}.map(::std::path::PathBuf::from)")
                        }
                    } else if p.is_ref {
                        format!("std::path::Path::new(&{param_name})")
                    } else {
                        format!("::std::path::PathBuf::from({param_name})")
                    }
                }
                _ => param_name.clone(),
            }
        })
        .collect();

    let call = format!("self.inner.{method_name}({})", call_args.join(", "));

    let wrap_return = bridge_fn::method_newtype_return(method)
        .unwrap_or_else(|| build_opaque_return_wrap(&method.return_type, method.returns_ref));

    emit_opaque_call_return(
        out,
        &call,
        &wrap_return,
        method.is_async,
        has_error,
        super::error_bridge::error_mapper(method.error_type.as_deref(), errors),
    );
}

/// Build the return-value wrapping closure for an opaque method return type.
///
/// Returns an empty string when no wrapping is needed (primitive, String, etc.).
/// Returns a closure expression like `|v| ReturnType::from(v)` for Named types.
/// Returns `|v| v.to_vec()` for `TypeRef::Bytes` (core returns `bytes::Bytes`,
/// mirror declares `Vec<u8>`).
///
/// `returns_ref` indicates the core method returns by reference — `&str`, `&Path`,
/// or `&[&str]` need conversion to the owned mirror types (`String`, `Vec<String>`).
fn build_opaque_return_wrap(ty: &TypeRef, returns_ref: bool) -> String {
    if let Some(suffix) = conversions::widened_return_suffix(ty, returns_ref) {
        return format!("|v| v{suffix}");
    }
    match ty {
        TypeRef::Named(mirror_name) => {
            if returns_ref {
                format!("|v| {mirror_name}::from(v.clone())")
            } else {
                format!("|v| {mirror_name}::from(v)")
            }
        }
        TypeRef::Bytes => "|v| v.to_vec()".to_string(),
        TypeRef::String if returns_ref => "|v: &str| v.to_string()".to_string(),
        TypeRef::Path => {
            if returns_ref {
                "|v: &::std::path::Path| v.to_string_lossy().to_string()".to_string()
            } else {
                "|v: ::std::path::PathBuf| v.to_string_lossy().to_string()".to_string()
            }
        }
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(mirror_name) if returns_ref => {
                format!("|v| v.iter().map(|e| {mirror_name}::from(e.clone())).collect::<Vec<_>>()")
            }
            TypeRef::Named(mirror_name) => {
                format!("|v| v.into_iter().map({mirror_name}::from).collect::<Vec<_>>()")
            }
            TypeRef::String if returns_ref => {
                "|v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>()".to_string()
            }
            _ => String::new(),
        },
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(mirror_name) if returns_ref => {
                format!("|v: Option<_>| v.map(|e| {mirror_name}::from(e.clone()))")
            }
            TypeRef::Named(mirror_name) => {
                format!("|v: Option<_>| v.map(|e| {mirror_name}::from(e))")
            }
            TypeRef::String if returns_ref => "|v: Option<&str>| v.map(|s| s.to_string())".to_string(),
            TypeRef::Bytes => "|v: Option<_>| v.map(|b| b.to_vec())".to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// Emit a `#[frb] pub fn create_<snake_name>_from_json(json: String) -> Result<TypeName, String>`
/// free function for a non-opaque mirror struct type.
///
/// FRB generates `static Future<TypeName> createTypeNameFromJson(String json)` on the Dart
/// bridge class from this function. Dart e2e tests call this helper to construct typed
/// request objects from the raw JSON fixtures without manually filling every field — this
/// is the `options_via = "from_json"` path for the Dart e2e codegen.
///
/// The body deserializes via `serde_json::from_str` into the core type and converts to the
/// local mirror type using the `From<source_crate::TypeName> for TypeName` impl that is
/// already emitted by `emit_from_impl_for_struct`.
pub(super) fn emit_from_json_fn(out: &mut String, ty: &TypeDef, source_crate_name: &str) {
    let core_ty_base = if ty.rust_path.is_empty() {
        format!("{source_crate_name}::{}", ty.name)
    } else {
        ty.rust_path.replace('-', "_")
    };
    let core_ty = if ty.has_lifetime_params {
        format!("{core_ty_base}<'static>")
    } else {
        core_ty_base
    };
    let conversion = format!("|value| Ok({}::from(value))", ty.name);
    emit_named_from_json_fn(out, &ty.name, &core_ty, ty.cfg.as_deref(), &conversion);
}

pub(super) fn emit_enum_from_json_fn(out: &mut String, enum_def: &EnumDef, source_crate_name: &str) {
    let core_ty = if enum_def.rust_path.is_empty() {
        format!("{source_crate_name}::{}", enum_def.name)
    } else {
        enum_def.rust_path.replace('-', "_")
    };
    let conversion = super::enum_conversions::fallible_from_core_fn_name(&enum_def.name);
    emit_named_from_json_fn(out, &enum_def.name, &core_ty, enum_def.cfg.as_deref(), &conversion);
}

fn emit_named_from_json_fn(
    out: &mut String,
    type_name: &str,
    core_ty: &str,
    source_cfg: Option<&str>,
    conversion: &str,
) {
    let snake = dart_rust_function_component(type_name);
    let fn_name = format!("create_{snake}_from_json");

    out.push_str(&crate::backends::dart::template_env::render(
        "rust_from_json_bridge_fn.rs.jinja",
        crate::alef_context! {
            fn_name => fn_name.as_str(),
            type_name => type_name,
            core_ty => core_ty,
            source_cfg => source_cfg.unwrap_or(""),
            conversion => conversion,
        },
    ));
}

/// Convert a PascalCase type name to snake_case for use in function names.
/// E.g. `ChatCompletionRequest` → `chat_completion_request`.
fn dart_rust_function_component(s: &str) -> String {
    public_host_identifier(Language::Rust, PublicIdentifierKind::Function, s)
}

#[cfg(test)]
mod tests {
    use super::{emit_enum_from_json_fn, emit_from_json_fn};
    use crate::core::ir::{EnumDef, TypeDef};

    #[test]
    fn serde_enum_emits_package_level_from_json_fn() {
        let enum_def = EnumDef {
            name: "WorkflowStep".to_string(),
            rust_path: "mylib::WorkflowStep".to_string(),
            has_serde: true,
            ..Default::default()
        };
        let mut out = String::new();
        emit_enum_from_json_fn(&mut out, &enum_def, "mylib");

        assert!(out.contains("pub fn create_workflow_step_from_json"), "{out}");
        assert!(out.contains("serde_json::from_str::<mylib::WorkflowStep>"), "{out}");
        assert!(out.contains("Result<WorkflowStep, String>"), "{out}");
        assert!(
            out.contains(".and_then(try_convert_workflow_step_from_core)"),
            "enum JSON must use the fallible binding conversion: {out}"
        );
        assert!(!out.contains(".map(WorkflowStep::from)"), "{out}");
    }

    /// The regression this task fixes: `emit_from_json_fn` names `core_ty` (the host path)
    /// directly in `serde_json::from_str::<core_ty>`, so when the whole type is gated
    /// (`TypeDef::cfg`) the free function must carry the same gate or it references a path that
    /// does not exist in a build excluding that feature.
    #[test]
    fn gated_type_carries_cfg_on_from_json_fn() {
        let ty = TypeDef {
            name: "OcrResult".to_string(),
            rust_path: "mylib::thumbnails::OcrResult".to_string(),
            cfg: Some(r#"feature = "thumbnails""#.to_string()),
            ..Default::default()
        };
        let mut out = String::new();
        emit_from_json_fn(&mut out, &ty, "mylib");

        assert!(
            out.contains("mylib::thumbnails::OcrResult"),
            "expected the gated host path to still be referenced, got:\n{out}"
        );
        assert_eq!(
            out.matches("#[cfg(feature = \"thumbnails\")]").count(),
            1,
            "the whole-type gate must land on the from_json fn exactly once, got:\n{out}"
        );
    }

    /// Negative control: an ungated type must emit no `#[cfg(...)]`.
    #[test]
    fn ungated_type_emits_no_cfg_on_from_json_fn() {
        let ty = TypeDef {
            name: "PlainResult".to_string(),
            rust_path: "mylib::PlainResult".to_string(),
            ..Default::default()
        };
        let mut out = String::new();
        emit_from_json_fn(&mut out, &ty, "mylib");

        assert!(
            !out.contains("#[cfg("),
            "ungated type must not emit #[cfg(...)], got:\n{out}"
        );
    }
}
