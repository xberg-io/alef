use super::trait_names::is_trait_method_name;
use crate::codegen::generators::binding_helpers::{
    apply_return_newtype_unwrap, gen_async_body_with_error_type as gen_async_body, gen_call_args, gen_call_args_cfg,
    gen_call_args_with_let_bindings_json_str_cast_vec, gen_named_let_bindings_pub_with_paths, gen_unimplemented_body,
    has_named_params, resolve_err_conv, wrap_return_with_mutex_mapped,
};
use crate::codegen::generators::{AdapterBodies, AsyncPattern, RustBindingConfig};
use crate::codegen::shared::{function_params_vec, function_sig_defaults};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{MethodDef, TypeDef, TypeRef};
use ahash::AHashSet;

/// The cast to R's number types a synchronous result needs; empty for other hosts.
fn wide_int_cast(cfg: &RustBindingConfig, method: &MethodDef) -> &'static str {
    crate::codegen::generators::binding_helpers::primitive_return_cast_suffix(
        &method.return_type,
        cfg.cast_uints_to_i32,
        cfg.cast_large_ints_to_f64,
    )
}

/// Generate a static method.
pub fn gen_static_method(
    method: &MethodDef,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
    typ: &TypeDef,
    adapter_bodies: &AdapterBodies,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
) -> String {
    gen_associated_method(
        method,
        mapper,
        cfg,
        typ,
        adapter_bodies,
        opaque_types,
        mutex_types,
        None,
    )
}

/// Generate a wrapper that calls `Type::method(..)`. With a `receiver` expression the wrapper takes
/// `&self` and passes that expression first, which is how enum `self` methods delegate.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_associated_method(
    method: &MethodDef,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
    typ: &TypeDef,
    adapter_bodies: &AdapterBodies,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    receiver: Option<&str>,
) -> String {
    let type_name = &typ.name;
    let core_type_path = typ.rust_path.replace('-', "_");
    let map_fn = |ty: &crate::core::ir::TypeRef| mapper.map_type(ty);
    let mut param_strings = function_params_vec(&method.params, &map_fn);
    let reference_prelude = if cfg.named_non_opaque_params_by_ref {
        crate::codegen::generators::reference_params::take_by_reference(
            &mut param_strings,
            &method.params,
            opaque_types,
            method.is_async,
        )
    } else {
        String::new()
    };
    let params = param_strings.join(", ");
    let receiver_prefix = if receiver.is_some() { "&self, " } else { "" };
    let return_type = mapper.map_type(&method.return_type);
    let ret = mapper.wrap_return(&return_type, method.error_type.is_some());

    let core_import = cfg.core_import;

    let use_let_bindings = has_named_params(&method.params, opaque_types);
    let bound_params = if method.is_async {
        crate::codegen::str_slices::owned_optional_bindings(&method.params, opaque_types)
    } else {
        method.params.clone()
    };
    let (call_args, ref_let_bindings) = if use_let_bindings {
        (
            gen_call_args_with_let_bindings_json_str_cast_vec(
                &method.params,
                opaque_types,
                cfg.cast_uints_to_i32,
                cfg.cast_large_ints_to_f64,
            )
            .join(", "),
            gen_named_let_bindings_pub_with_paths(
                &bound_params,
                opaque_types,
                &ahash::AHashSet::new(),
                core_import,
                cfg.type_paths,
            ),
        )
    } else if cfg.cast_uints_to_i32 || cfg.cast_large_ints_to_f64 {
        (
            gen_call_args_cfg(
                &method.params,
                opaque_types,
                cfg.cast_uints_to_i32,
                cfg.cast_large_ints_to_f64,
            ),
            String::new(),
        )
    } else {
        (gen_call_args(&method.params, opaque_types), String::new())
    };

    let call_args = if method.is_async {
        crate::codegen::str_slices::lend_optional_bindings(call_args, &method.params, opaque_types)
    } else {
        call_args
    };

    let lifetime_bindings = if typ.has_lifetime_params {
        let mut bindings = String::new();
        for p in &method.params {
            match &p.ty {
                TypeRef::String => {
                    if p.optional {
                        bindings.push_str(&format!("let {}_converted = {}.map(Into::into);\n    ", p.name, p.name));
                    } else {
                        bindings.push_str(&format!(
                            "let {}_converted: std::borrow::Cow<'_, str> = {}.into();\n    ",
                            p.name, p.name
                        ));
                    }
                }
                TypeRef::Map(_, _) => {
                    bindings.push_str(&format!("let {}_converted = {}.iter().map(|(k, v)| (k.clone(), v.clone())).collect::<std::collections::BTreeMap<_, _>>();\n    ", p.name, p.name));
                }
                TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::String) => {
                    bindings.push_str(&format!("let {}_converted = {}.map(Into::into);\n    ", p.name, p.name));
                }
                _ => {}
            }
        }
        bindings
    } else {
        String::new()
    };

    let is_borrowed_to_owned = method.name.contains("borrowed_attributes");
    let (call_args, method_name_override) = if !lifetime_bindings.is_empty() {
        let mut adjusted = call_args.clone();
        for p in &method.params {
            match &p.ty {
                TypeRef::Map(_, _) => {
                    if is_borrowed_to_owned && p.is_ref {
                        adjusted = adjusted.replace(&format!("&{}", p.name), &format!("{}_converted", p.name));
                    } else {
                        adjusted = adjusted.replace(&p.name.to_string(), &format!("{}_converted", p.name));
                    }
                }
                TypeRef::String => {
                    adjusted = adjusted.replace(&p.name.to_string(), &format!("{}_converted", p.name));
                }
                TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::String) => {
                    adjusted = adjusted.replace(&p.name.to_string(), &format!("{}_converted", p.name));
                }
                _ => {}
            }
        }
        let override_name = if is_borrowed_to_owned {
            Some(method.name.replace("borrowed", "owned"))
        } else {
            None
        };
        (adjusted, override_name)
    } else {
        (call_args, None)
    };

    let actual_method_name = method_name_override.as_deref().unwrap_or(&method.name);

    let can_delegate = crate::codegen::shared::can_auto_delegate(method, opaque_types)
        || crate::codegen::shared::can_auto_delegate_with_named_let_bindings(method, opaque_types);

    let adapter_key = format!("{}.{}", type_name, method.name);
    let adapter_override = adapter_bodies.get(&adapter_key).cloned();

    // A sync static method runs on the caller's thread with the GIL held; the core call is pure
    // Rust after argument conversion, so detach it like the sync free functions. A borrowed
    // return cannot cross the closure boundary and keeps the GIL. ~keep
    let static_sync_detach = !method.is_async
        && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy
        // `new`/`default` are called from generated code as `Self::new()` / `Self::default()`
        // with no `py` handle, and they only build a value, so they stay zero-argument calls.
        && method.name != "new"
        && method.name != "default"
        && !method.returns_ref
        && !method.returns_cow;

    let body = if let Some(adapter_body) = adapter_override {
        adapter_body
    } else if !can_delegate {
        gen_unimplemented_body(
            &method.return_type,
            &format!("{type_name}::{}", method.name),
            method.error_type.is_some(),
            cfg,
            &method.params,
            opaque_types,
        )
    } else if method.is_async {
        let call = format!("{core_type_path}::{}({call_args})", actual_method_name);
        let core_call = match crate::codegen::handle_locks::locked_await(&call, &method.params, mutex_types, None) {
            // A `std::sync` guard is not `Send`, which PyO3 requires of the future. ~keep
            Some(locked) if cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy => {
                format!("alef_hold_across_await(move || async move {{ {locked} }})")
            }
            Some(locked) => format!("async move {{ {locked} }}"),
            None => call,
        };
        let result_expr = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
        let return_wrap = wrap_return_with_mutex_mapped(
            &result_expr,
            &method.return_type,
            type_name,
            opaque_types,
            mutex_types,
            typ.is_opaque,
            method.returns_ref,
            method.returns_cow,
            mapper,
        );
        // The R surface has no wide integers. ~keep
        let return_wrap = if cfg.async_pattern == AsyncPattern::RBlockOn {
            let cast = crate::codegen::generators::binding_helpers::primitive_return_cast_suffix(
                &method.return_type,
                cfg.cast_uints_to_i32,
                cfg.cast_large_ints_to_f64,
            );
            format!("{return_wrap}{cast}")
        } else {
            return_wrap
        };
        gen_async_body(
            &core_call,
            cfg,
            method.error_type.is_some(),
            &return_wrap,
            false,
            "",
            matches!(method.return_type, TypeRef::Unit),
            Some(&return_type),
            method.error_type.as_deref(),
        )
    } else {
        let arguments = match receiver {
            Some(receiver) if call_args.is_empty() => receiver.to_string(),
            Some(receiver) => format!("{receiver}, {call_args}"),
            None => call_args.clone(),
        };
        let call = format!("{core_type_path}::{actual_method_name}({arguments})");
        let core_call = crate::codegen::handle_locks::locked_call(call, &method.params, mutex_types, None);
        let core_call = if !static_sync_detach {
            core_call
        } else if method.params.is_empty() && receiver.is_none() {
            // A zero-argument call is the function item itself; wrapping it in `move || f()` is
            // `clippy::redundant_closure` under `-D warnings`. ~keep
            format!("py.detach({core_type_path}::{actual_method_name})")
        } else {
            format!("py.detach(move || {core_call})")
        };
        if method.error_type.is_some() {
            let pyo3_err_conv = resolve_err_conv(cfg, method.error_type.as_deref());
            let err_conv = match cfg.async_pattern {
                AsyncPattern::Pyo3FutureIntoPy => pyo3_err_conv.as_str(),
                AsyncPattern::NapiNativeAsync => ".map_err(alef_napi_err)",
                AsyncPattern::WasmNativeAsync => ".map_err(alef_wasm_err)",
                AsyncPattern::TokioBlockOn | AsyncPattern::RBlockOn => {
                    ".map_err(|e| extendr_api::Error::Other(e.to_string().replace(\":\", \"_\").replace(\"/\", \"_\").replace(\"-\", \"_\").chars().take(255).collect::<String>()))"
                }
                _ => ".map_err(|e| e.to_string())",
            };
            let val_expr = apply_return_newtype_unwrap("val", &method.return_newtype_wrapper);
            let wrapped = wrap_return_with_mutex_mapped(
                &val_expr,
                &method.return_type,
                type_name,
                opaque_types,
                mutex_types,
                typ.is_opaque,
                method.returns_ref,
                method.returns_cow,
                mapper,
            );
            let cast = wide_int_cast(cfg, method);
            if !cast.is_empty() {
                format!("{core_call}.map(|val| {wrapped}{cast}){err_conv}")
            } else if wrapped == val_expr {
                format!("{core_call}{err_conv}")
            } else if wrapped == format!("{val_expr}.into()") {
                format!("{core_call}.map(Into::into){err_conv}")
            } else if let Some(type_path) = wrapped.strip_suffix(&format!("::from({val_expr})")) {
                format!("{core_call}.map({type_path}::from){err_conv}")
            } else {
                format!("{core_call}.map(|val| {wrapped}){err_conv}")
            }
        } else {
            let unwrapped_call = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
            let wrapped = wrap_return_with_mutex_mapped(
                &unwrapped_call,
                &method.return_type,
                type_name,
                opaque_types,
                mutex_types,
                typ.is_opaque,
                method.returns_ref,
                method.returns_cow,
                mapper,
            );
            format!("{wrapped}{}", wide_int_cast(cfg, method))
        }
    };
    let body = if ref_let_bindings.is_empty() && lifetime_bindings.is_empty() {
        body
    } else {
        format!("{ref_let_bindings}{lifetime_bindings}{body}")
    };

    let body = format!("{reference_prelude}{body}");

    let static_needs_py = method.is_async && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy;

    let ret = if static_needs_py {
        "PyResult<Bound<'py, PyAny>>".to_string()
    } else {
        ret
    };
    let method_lifetime = if static_needs_py { "<'py>" } else { "" };

    let (sig_start, sig_params, sig_end) = if params.len() > 100 {
        let wrapped_params = param_strings.join(",\n        ");
        if static_needs_py {
            (
                format!(
                    "pub fn {}{method_lifetime}({receiver_prefix}py: Python<'py>,\n        ",
                    method.name
                ),
                wrapped_params,
                "\n    ) -> ".to_string(),
            )
        } else if static_sync_detach {
            (
                format!("pub fn {}({receiver_prefix}py: Python<'_>,\n        ", method.name),
                wrapped_params,
                "\n    ) -> ".to_string(),
            )
        } else {
            (
                format!("pub fn {}({receiver_prefix}\n        ", method.name),
                wrapped_params,
                "\n    ) -> ".to_string(),
            )
        }
    } else if static_needs_py {
        (
            format!(
                "pub fn {}{method_lifetime}({receiver_prefix}py: Python<'py>, ",
                method.name
            ),
            params,
            ") -> ".to_string(),
        )
    } else if static_sync_detach {
        (
            format!("pub fn {}({receiver_prefix}py: Python<'_>, ", method.name),
            params,
            ") -> ".to_string(),
        )
    } else {
        (
            format!("pub fn {}({receiver_prefix}", method.name),
            params,
            ") -> ".to_string(),
        )
    };

    let total_params = method.params.len() + if static_needs_py { 1 } else { 0 };
    let sig_defaults = if cfg.needs_signature {
        function_sig_defaults(&method.params)
    } else {
        String::new()
    };
    let static_attr_str = if let Some(attr) = cfg.static_attr.filter(|_| receiver.is_none()) {
        format!("#[{attr}]")
    } else {
        String::new()
    };

    let mut out = String::with_capacity(1024);
    out.push_str(&super::python_export_name_attr(&method.name, cfg));
    if total_params > 7 {
        out.push_str("    #[allow(clippy::too_many_arguments)]\n");
    }
    if method.error_type.is_some() {
        out.push_str("    #[allow(clippy::missing_errors_doc)]\n");
    }
    if is_trait_method_name(&method.name) {
        out.push_str("    #[allow(clippy::should_implement_trait)]\n");
    }
    if !static_attr_str.is_empty() {
        out.push_str(&crate::codegen::template_env::render(
            "generators/methods/static_attr.jinja",
            crate::alef_context! {
                static_attr_str => static_attr_str,
            },
        ));
    }
    if cfg.needs_signature {
        out.push_str(&crate::codegen::template_env::render(
            "generators/methods/signature_attr.jinja",
            crate::alef_context! {
                signature_prefix => &cfg.signature_prefix,
                sig_defaults => sig_defaults,
                signature_suffix => &cfg.signature_suffix,
            },
        ));
    }
    out.push_str(&crate::codegen::template_env::render(
        "generators/methods/method_body.jinja",
        crate::alef_context! {
            sig_start => sig_start,
            sig_params => sig_params,
            sig_end => sig_end,
            ret => ret,
            body => body,
        },
    ));
    out
}
