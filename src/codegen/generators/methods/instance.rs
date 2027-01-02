use super::trait_names::is_trait_method_name;
use crate::codegen::generators::binding_helpers::{
    apply_return_newtype_unwrap, gen_async_body_with_error_type as gen_async_body, gen_call_args, gen_call_args_cfg,
    gen_call_args_with_let_bindings_json_str_cast_vec, gen_lossy_binding_to_core_fields,
    gen_lossy_binding_to_core_fields_mut, gen_named_let_bindings_pub_with_paths, gen_serde_let_bindings,
    gen_unimplemented_body, has_named_params, is_container_binding_param, resolve_err_conv,
    wrap_return_with_mutex_mapped,
};
use crate::codegen::generators::map_return;
use crate::codegen::generators::{AdapterBodies, AsyncPattern, RustBindingConfig};
use crate::codegen::shared::{function_params_vec, function_sig_defaults};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{MethodDef, TypeDef, TypeRef};
use ahash::AHashSet;

/// Whether a method of an opaque type calls the core method with its own parameters.
pub(crate) fn opaque_method_can_delegate(method: &MethodDef, typ: &TypeDef, mutex_types: &AHashSet<String>) -> bool {
    let receiver = method.receiver.as_ref();
    let is_owned_receiver = matches!(receiver, Some(crate::core::ir::ReceiverKind::Owned));
    let is_ref_mut_receiver = matches!(receiver, Some(crate::core::ir::ReceiverKind::RefMut));
    let self_needs_mutex = mutex_types.contains(&typ.name);
    !method.sanitized
        && (!is_ref_mut_receiver || self_needs_mutex)
        && (method.trait_source.is_none() || self_needs_mutex)
        && (!is_owned_receiver || typ.is_clone)
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && crate::codegen::shared::is_opaque_delegatable_type(&p.ty))
        && crate::codegen::shared::is_opaque_delegatable_type(&method.return_type)
}

/// Generate an instance method.
///
/// When `is_opaque` is true, generates delegation to `self.inner` via Arc clone
/// instead of converting self to core type.
///
/// `opaque_types` is the set of opaque type names, used for correct return wrapping.
/// `mutex_types` is the subset of opaque types whose `inner` field is `Arc<Mutex<T>>`;
/// method dispatch uses `.lock().unwrap_or_else(std::sync::PoisonError::into_inner)` for these types.
#[allow(clippy::too_many_arguments)]
pub fn gen_method(
    method: &MethodDef,
    mapper: &dyn TypeMapper,
    cfg: &RustBindingConfig,
    typ: &TypeDef,
    is_opaque: bool,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    adapter_bodies: &AdapterBodies,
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
    let return_type = mapper.map_type(&method.return_type);
    let ret = mapper.wrap_return(&return_type, method.error_type.is_some());

    let core_import = cfg.core_import;

    let has_ref_named_params = has_named_params(&method.params, opaque_types);
    let bound_params = if method.is_async {
        crate::codegen::str_slices::owned_optional_bindings(&method.params, opaque_types)
    } else {
        method.params.clone()
    };
    let (call_args, ref_let_bindings) = if has_ref_named_params {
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

    let pyo3_err_conv = resolve_err_conv(cfg, method.error_type.as_deref());

    let is_owned_receiver = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::Owned));
    let is_ref_mut_receiver = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut));

    let is_functional_ref_mut = !is_opaque
        && is_ref_mut_receiver
        && !method.sanitized
        && method.trait_source.is_none()
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && crate::codegen::shared::is_delegatable_param(&p.ty, opaque_types));

    let is_trait_method = method.trait_source.is_some();

    let self_needs_mutex = is_opaque && mutex_types.contains(type_name.as_str());

    // A sync pyclass method runs on the caller's thread with the GIL held, so a blocking core
    // call stalls every other Python thread. Detach it like the sync free functions already do.
    // A method that consumes the receiver or returns a borrow of it cannot move its data into the
    // closure, so it keeps the GIL. ~keep
    //
    // A `#[pyclass(unsendable)]` wrapper exists because its core type is not `Send + Sync`, and
    // `py.detach` requires its closure to be `Ungil` (`Send`), so detaching such a type would not
    // compile. Its methods run on the caller's thread under the GIL instead. ~keep
    let pyo3_thread_affine = cfg.struct_attrs.iter().any(|attr| attr.contains("unsendable"));
    let pyo3_sync_detach = cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy
        && !method.is_async
        && !pyo3_thread_affine
        // `default` is called from generated signature defaults as `Self::default()` with no `py`
        // handle, and it only builds a config value, so it must stay a zero-argument call.
        && method.name != "default"
        && !is_owned_receiver
        && !is_ref_mut_receiver
        && !method.returns_ref
        && !method.returns_cow;

    let opaque_can_delegate = is_opaque && opaque_method_can_delegate(method, typ, mutex_types);

    let held_receiver = (self_needs_mutex && !is_owned_receiver).then_some((type_name.as_str(), is_ref_mut_receiver));
    let borrow_locked =
        |call: String| crate::codegen::handle_locks::locked_call(call, &method.params, mutex_types, held_receiver);

    let make_core_call = |method_name: &str| -> String {
        let call = if is_opaque {
            if is_owned_receiver {
                if self_needs_mutex {
                    format!(
                        "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().{method_name}({call_args})"
                    )
                } else {
                    format!("(*self.inner).clone().{method_name}({call_args})")
                }
            } else if self_needs_mutex {
                format!(
                    "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{method_name}({call_args})"
                )
            } else {
                format!("self.inner.{method_name}({call_args})")
            }
        } else {
            format!("{core_type_path}::from(self.clone()).{method_name}({call_args})")
        };
        borrow_locked(call)
    };

    let requires_send = cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy;
    let holds_std_guard = requires_send && !crate::codegen::generators::type_needs_tokio_mutex(typ);
    let make_async_core_call = |method_name: &str| -> String {
        if !is_opaque {
            return format!("{core_type_path}::from(self.clone()).{method_name}({call_args})");
        }
        let receiver = if self_needs_mutex {
            "inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)"
        } else {
            "inner"
        };
        let call = format!("{receiver}.{method_name}({call_args})");
        match crate::codegen::handle_locks::locked_await(&call, &method.params, mutex_types, held_receiver) {
            // A `std::sync` guard is not `Send`, which PyO3 requires of the future. ~keep
            Some(locked) if requires_send => format!("alef_hold_across_await(move || async move {{ {locked} }})"),
            Some(locked) => format!("async move {{ {locked} }}"),
            None if self_needs_mutex && holds_std_guard => {
                format!("alef_hold_across_await(move || async move {{ {call}.await }})")
            }
            None => call,
        }
    };

    let result_expr = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
    let async_result_wrap = if is_opaque {
        wrap_return_with_mutex_mapped(
            &result_expr,
            &method.return_type,
            type_name,
            opaque_types,
            mutex_types,
            is_opaque,
            method.returns_ref,
            method.returns_cow,
            mapper,
        )
    } else {
        match &method.return_type {
            TypeRef::Named(_) | TypeRef::Json if method.returns_cow => format!("{result_expr}.into_owned().into()"),
            TypeRef::Named(_) | TypeRef::Json => format!("{result_expr}.into()"),
            TypeRef::String if method.returns_cow => format!("{result_expr}.into_owned()"),
            TypeRef::Optional(inner)
                if method.returns_cow && matches!(inner.as_ref(), TypeRef::String | TypeRef::Bytes) =>
            {
                format!("{result_expr}.map(|v| v.into_owned())")
            }
            TypeRef::Optional(inner) if method.returns_cow && matches!(inner.as_ref(), TypeRef::Named(_)) => {
                format!("{result_expr}.map(|v| v.into_owned().into())")
            }
            _ => result_expr.clone(),
        }
    };

    // The R surface has no wide integers; the sync path appends the same cast. ~keep
    let async_result_wrap = if cfg.async_pattern == AsyncPattern::RBlockOn {
        let cast = crate::codegen::generators::binding_helpers::primitive_return_cast_suffix(
            &method.return_type,
            cfg.cast_uints_to_i32,
            cfg.cast_large_ints_to_f64,
        );
        format!("{async_result_wrap}{cast}")
    } else {
        async_result_wrap
    };

    let adapter_key_inner = format!("{}.{}", type_name, method.name);
    let adapter_override = adapter_bodies.get(&adapter_key_inner).cloned();

    // A field-by-field wrapper delegates by rebuilding the core value from its fields. ~keep
    let value_delegates = !is_opaque
        && !method.sanitized
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && is_container_binding_param(p, opaque_types))
        && crate::codegen::shared::is_delegatable_return(&method.return_type);
    // PyO3 moves the rebuilt value into the future, which owns it until the core method is done. ~keep
    let pyo3_async_value = method.is_async
        && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy
        && adapter_override.is_none()
        && (is_functional_ref_mut || value_delegates);

    let body = if let Some(adapter_body) = adapter_override {
        adapter_body
    } else if !opaque_can_delegate {
        if cfg.has_serde
            && is_opaque
            && !method.sanitized
            && !is_trait_method
            && has_named_params(&method.params, opaque_types)
            && method.error_type.is_some()
            && crate::codegen::shared::is_opaque_delegatable_type(&method.return_type)
        {
            // NOTE: Only executed when has_serde=true, ensuring serde_json calls are gated.
            let err_conv = match cfg.async_pattern {
                AsyncPattern::Pyo3FutureIntoPy => pyo3_err_conv.as_str(),
                AsyncPattern::NapiNativeAsync => ".map_err(alef_napi_err)",
                AsyncPattern::WasmNativeAsync => ".map_err(alef_wasm_err)",
                AsyncPattern::TokioBlockOn | AsyncPattern::RBlockOn => {
                    ".map_err(|e| extendr_api::Error::Other(e.to_string().replace(\":\", \"_\").replace(\"/\", \"_\").replace(\"-\", \"_\").chars().take(255).collect::<String>()))"
                }
                _ => ".map_err(|e| e.to_string())",
            };
            // Argument (de)serialization errors are not the core error type. ~keep
            let serde_err_conv = resolve_err_conv(cfg, None);
            let serde_bindings = gen_serde_let_bindings(
                &method.params,
                opaque_types,
                cfg.core_import,
                &serde_err_conv,
                "        ",
            );
            let serde_call_args = gen_call_args_with_let_bindings_json_str_cast_vec(
                &method.params,
                opaque_types,
                cfg.cast_uints_to_i32,
                cfg.cast_large_ints_to_f64,
            )
            .join(", ");
            let core_call = if self_needs_mutex {
                format!(
                    "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{}({serde_call_args})",
                    method.name
                )
            } else {
                format!("self.inner.{}({serde_call_args})", method.name)
            };
            let core_call = borrow_locked(core_call);
            if matches!(method.return_type, TypeRef::Unit) {
                format!("{serde_bindings}{core_call}{err_conv}?;\n        Ok(())")
            } else {
                let wrap = wrap_return_with_mutex_mapped(
                    "result",
                    &method.return_type,
                    type_name,
                    opaque_types,
                    mutex_types,
                    is_opaque,
                    method.returns_ref,
                    method.returns_cow,
                    mapper,
                );
                let cast = crate::codegen::generators::binding_helpers::primitive_return_cast_suffix(
                    &method.return_type,
                    cfg.cast_uints_to_i32,
                    cfg.cast_large_ints_to_f64,
                );
                format!("{serde_bindings}let result = {core_call}{err_conv}?;\n        Ok({wrap}{cast})")
            }
        } else if is_functional_ref_mut {
            let field_conversions = gen_lossy_binding_to_core_fields_mut(
                typ,
                cfg.core_import,
                cfg.option_duration_on_defaults,
                opaque_types,
                cfg.cast_uints_to_i32,
                cfg.cast_large_ints_to_f64,
                cfg.lossy_skip_types,
            );
            let core_call = format!("core_self.{}({call_args})", method.name);
            let r_async = method.is_async && cfg.async_pattern == AsyncPattern::RBlockOn;
            // The closure is `'static`, so the receiver moves in and comes back with the result. ~keep
            let r_async_call = format!(
                "alef_r_block_on(move || async move {{ let mut core_self = core_self; let result = {core_call}.await; (core_self, result) }})"
            );
            let field_conversions = if r_async {
                field_conversions.replacen("let mut core_self", "let core_self", 1)
            } else {
                field_conversions
            };
            if pyo3_async_value {
                let awaited = match method.error_type {
                    Some(_) => format!("{core_call}.await{pyo3_err_conv}?"),
                    None => format!("{core_call}.await"),
                };
                let future = crate::codegen::template_env::render(
                    "binding_helpers/async_body_pyo3.jinja",
                    crate::alef_context! {
                        result_handling => format!("{awaited};"),
                        extra_binding => "let changed: Self = core_self.into();\n            ",
                        ok_expr => "changed",
                    },
                );
                format!("{ref_let_bindings}{field_conversions}{future}")
            } else if method.error_type.is_some() {
                let err_conv = match cfg.async_pattern {
                    AsyncPattern::Pyo3FutureIntoPy => pyo3_err_conv.as_str(),
                    AsyncPattern::NapiNativeAsync => ".map_err(alef_napi_err)",
                    AsyncPattern::WasmNativeAsync => ".map_err(alef_wasm_err)",
                    AsyncPattern::TokioBlockOn | AsyncPattern::RBlockOn => {
                        ".map_err(|e| extendr_api::Error::Other(e.to_string().replace(\":\", \"_\").replace(\"/\", \"_\").replace(\"-\", \"_\").chars().take(255).collect::<String>()))"
                    }
                    _ => ".map_err(|e| e.to_string())",
                };
                if r_async {
                    format!(
                        "{field_conversions}let (core_self, result) = {r_async_call};\n        result{err_conv}?;\n        Ok(core_self.into())"
                    )
                } else {
                    format!("{field_conversions}{core_call}{err_conv}?;\n        Ok(core_self.into())")
                }
            } else if r_async {
                format!("{field_conversions}let (core_self, _) = {r_async_call};\n        core_self.into()")
            } else {
                format!("{field_conversions}{core_call};\n        core_self.into()")
            }
        } else if value_delegates {
            let is_ref_mut = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut));
            let field_conversions = if is_ref_mut {
                gen_lossy_binding_to_core_fields_mut(
                    typ,
                    cfg.core_import,
                    cfg.option_duration_on_defaults,
                    opaque_types,
                    cfg.cast_uints_to_i32,
                    cfg.cast_large_ints_to_f64,
                    cfg.lossy_skip_types,
                )
            } else {
                gen_lossy_binding_to_core_fields(
                    typ,
                    cfg.core_import,
                    cfg.option_duration_on_defaults,
                    opaque_types,
                    cfg.cast_uints_to_i32,
                    cfg.cast_large_ints_to_f64,
                    cfg.lossy_skip_types,
                )
            };
            let core_call = format!("core_self.{}({call_args})", method.name);
            let core_call = if pyo3_sync_detach {
                format!("py.detach(move || {core_call})")
            } else {
                core_call
            };
            let primitive_cast = || {
                crate::codegen::generators::binding_helpers::primitive_return_cast_suffix(
                    &method.return_type,
                    cfg.cast_uints_to_i32,
                    cfg.cast_large_ints_to_f64,
                )
                .to_string()
            };
            // `map_return` of an empty expression is the suffix that converts the call. ~keep
            let map_suffix = map_return(
                "",
                &method.return_type,
                opaque_types,
                method.returns_ref,
                method.returns_cow,
                mapper.json() == "String",
            );
            let result_wrap = match &method.return_type {
                _ if map_suffix.is_some() => map_suffix.unwrap_or_default(),
                TypeRef::Named(n) if n == type_name && (method.returns_cow || method.returns_ref) => {
                    ".into_owned().into()".to_string()
                }
                TypeRef::Named(_) if method.returns_cow || method.returns_ref => ".into_owned().into()".to_string(),
                TypeRef::Named(n) if n == type_name => ".into()".to_string(),
                TypeRef::Named(_) => ".into()".to_string(),
                TypeRef::String => {
                    if method.returns_cow {
                        ".into_owned()".to_string()
                    } else if method.returns_ref {
                        ".to_owned()".to_string()
                    } else {
                        String::new()
                    }
                }
                TypeRef::Path => {
                    if method.returns_ref {
                        ".to_owned()".to_string()
                    } else {
                        ".to_string_lossy().to_string()".to_string()
                    }
                }
                TypeRef::Bytes => ".to_vec()".to_string(),
                TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Named(_)) => {
                    if method.returns_ref {
                        ".map(|v| v.clone().into())".to_string()
                    } else {
                        ".map(Into::into)".to_string()
                    }
                }
                TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::String | TypeRef::Bytes) => {
                    if method.returns_cow {
                        ".map(|v| v.into_owned())".to_string()
                    } else if method.returns_ref {
                        ".map(|v| v.to_owned())".to_string()
                    } else {
                        String::new()
                    }
                }
                TypeRef::Char => ".to_string()".to_string(),
                TypeRef::Duration if cfg.cast_large_ints_to_f64 => ".as_millis() as f64".to_string(),
                TypeRef::Duration => ".as_millis() as u64".to_string(),
                TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Duration) => {
                    if cfg.cast_large_ints_to_f64 {
                        ".map(|v| v.as_millis() as f64)".to_string()
                    } else {
                        ".map(|v| v.as_millis() as u64)".to_string()
                    }
                }
                TypeRef::Primitive(_) => primitive_cast(),
                TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Primitive(_)) => primitive_cast(),
                TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Primitive(_)) => match primitive_cast() {
                    cast if cast.is_empty() && method.returns_ref => ".to_vec()".to_string(),
                    cast => cast,
                },
                TypeRef::Optional(inner) => match inner.as_ref() {
                    TypeRef::Vec(vec_inner) if matches!(vec_inner.as_ref(), TypeRef::Named(_)) => {
                        if method.returns_ref {
                            ".as_ref().map(|v| v.iter().map(|x| x.clone().into()).collect())".to_string()
                        } else {
                            ".map(|v| v.into_iter().map(Into::into).collect())".to_string()
                        }
                    }
                    TypeRef::Vec(element)
                        if matches!(element.as_ref(), TypeRef::Primitive(_)) && method.returns_ref =>
                    {
                        match element.as_ref() {
                            TypeRef::Primitive(p)
                                if cfg.cast_uints_to_i32 && crate::codegen::conversions::helpers::needs_i32_cast(p) =>
                            {
                                format!(
                                    ".map(|v| v{})",
                                    crate::codegen::generators::binding_helpers::host_list_suffix(p, "i32")
                                )
                            }
                            TypeRef::Primitive(p)
                                if cfg.cast_large_ints_to_f64
                                    && crate::codegen::conversions::helpers::needs_f64_cast(p) =>
                            {
                                format!(
                                    ".map(|v| v{})",
                                    crate::codegen::generators::binding_helpers::host_list_suffix(p, "f64")
                                )
                            }
                            _ => ".map(|v| v.to_vec())".to_string(),
                        }
                    }
                    _ => String::new(),
                },
                // For `&[T]` (returns_ref=true) use `.iter()` to avoid clippy::into_iter_on_ref.
                TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)) => {
                    if method.returns_ref {
                        ".iter().map(|v| v.clone().into()).collect()".to_string()
                    } else {
                        ".into_iter().map(Into::into).collect()".to_string()
                    }
                }
                _ => String::new(),
            };
            let r_async = method.is_async && cfg.async_pattern == AsyncPattern::RBlockOn;
            if pyo3_async_value {
                let result = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
                gen_async_body(
                    &core_call,
                    cfg,
                    method.error_type.is_some(),
                    &format!("{result}{result_wrap}"),
                    false,
                    &format!("{ref_let_bindings}{field_conversions}"),
                    matches!(method.return_type, TypeRef::Unit),
                    Some(&return_type),
                    method.error_type.as_deref(),
                )
            } else if method.error_type.is_some() {
                let err_conv = match cfg.async_pattern {
                    AsyncPattern::Pyo3FutureIntoPy => pyo3_err_conv.as_str(),
                    AsyncPattern::NapiNativeAsync => ".map_err(alef_napi_err)",
                    AsyncPattern::WasmNativeAsync => ".map_err(alef_wasm_err)",
                    AsyncPattern::RBlockOn => {
                        ".map_err(|e| extendr_api::Error::Other(e.to_string().replace(\":\", \"_\").replace(\"/\", \"_\").replace(\"-\", \"_\").chars().take(255).collect::<String>()))"
                    }
                    _ => ".map_err(|e| e.to_string())",
                };
                if r_async {
                    let owned = apply_return_newtype_unwrap("v", &method.return_newtype_wrapper);
                    format!(
                        "{field_conversions}let result = alef_r_block_on(move || async move {{ {core_call}.await.map(|v| {owned}{result_wrap}) }}){err_conv}?;\n        Ok(result)"
                    )
                } else {
                    let unwrapped = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
                    format!(
                        "{field_conversions}let result = {core_call}{err_conv}?;\n        Ok({unwrapped}{result_wrap})"
                    )
                }
            } else if r_async {
                let owned = apply_return_newtype_unwrap(&format!("{core_call}.await"), &method.return_newtype_wrapper);
                format!("{field_conversions}alef_r_block_on(move || async move {{ {owned}{result_wrap} }})")
            } else {
                let unwrapped = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
                format!("{field_conversions}{unwrapped}{result_wrap}")
            }
        } else if is_opaque
            && !method.sanitized
            && (!is_ref_mut_receiver || self_needs_mutex)
            && (!is_owned_receiver || typ.is_clone)
            && method.error_type.is_none()
            && method
                .params
                .iter()
                .all(|p| !p.sanitized && crate::codegen::shared::is_opaque_delegatable_type(&p.ty))
            && matches!(&method.return_type, TypeRef::Named(n) if n == type_name)
        {
            let core_call = if is_owned_receiver {
                if self_needs_mutex {
                    format!(
                        "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().{}({call_args})",
                        method.name
                    )
                } else {
                    format!("(*self.inner).clone().{}({call_args})", method.name)
                }
            } else if self_needs_mutex {
                format!(
                    "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{}({call_args})",
                    method.name
                )
            } else {
                format!("self.inner.{}({call_args})", method.name)
            };
            let core_call = borrow_locked(core_call);
            let unwrapped = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
            let arc_expr = if self_needs_mutex {
                format!("Arc::new(std::sync::Mutex::new({unwrapped}))")
            } else {
                format!("Arc::new({unwrapped})")
            };
            format!("Self {{ inner: {arc_expr} }}")
        } else if !is_opaque
            && !method.sanitized
            && !is_ref_mut_receiver
            && (!is_owned_receiver || typ.is_clone)
            && method.error_type.is_none()
            && method
                .params
                .iter()
                .all(|p| !p.sanitized && is_container_binding_param(p, opaque_types))
            && matches!(&method.return_type, TypeRef::Named(n) if n == type_name)
        {
            let is_ref_mut = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut));
            let field_conversions = if is_ref_mut {
                gen_lossy_binding_to_core_fields_mut(
                    typ,
                    cfg.core_import,
                    cfg.option_duration_on_defaults,
                    opaque_types,
                    cfg.cast_uints_to_i32,
                    cfg.cast_large_ints_to_f64,
                    cfg.lossy_skip_types,
                )
            } else {
                gen_lossy_binding_to_core_fields(
                    typ,
                    cfg.core_import,
                    cfg.option_duration_on_defaults,
                    opaque_types,
                    cfg.cast_uints_to_i32,
                    cfg.cast_large_ints_to_f64,
                    cfg.lossy_skip_types,
                )
            };
            let core_call = format!("core_self.{}({call_args})", method.name);
            let core_call = if method.is_async && cfg.async_pattern == AsyncPattern::RBlockOn {
                format!("alef_r_block_on(move || async move {{ {core_call}.await }})")
            } else {
                core_call
            };
            let result_wrap = if method.returns_cow || method.returns_ref {
                ".into_owned().into()"
            } else {
                ".into()"
            };
            let unwrapped = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
            format!("{field_conversions}{unwrapped}{result_wrap}")
        } else {
            gen_unimplemented_body(
                &method.return_type,
                &format!("{type_name}.{}", method.name),
                method.error_type.is_some(),
                cfg,
                &method.params,
                opaque_types,
            )
        }
    } else if method.is_async {
        let mut inner_clone_line = if is_opaque {
            "let inner = self.inner.clone();\n        ".to_string()
        } else {
            String::new()
        };
        if cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy && !ref_let_bindings.is_empty() {
            inner_clone_line.push_str(&ref_let_bindings);
        }
        let core_call_str = make_async_core_call(&method.name);
        gen_async_body(
            &core_call_str,
            cfg,
            method.error_type.is_some(),
            &async_result_wrap,
            is_opaque,
            &inner_clone_line,
            matches!(method.return_type, TypeRef::Unit),
            Some(&return_type),
            method.error_type.as_deref(),
        )
    } else {
        let (detach_prelude, core_call) = if pyo3_sync_detach {
            if is_opaque {
                let receiver = if self_needs_mutex {
                    "inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)"
                } else {
                    "inner"
                };
                let call = borrow_locked(format!("{receiver}.{}({call_args})", method.name));
                (
                    "let inner = self.inner.clone();\n        ".to_string(),
                    format!("py.detach(move || {call})"),
                )
            } else {
                (
                    format!("let core_self = {core_type_path}::from(self.clone());\n        "),
                    format!(
                        "py.detach(move || {})",
                        borrow_locked(format!("core_self.{}({call_args})", method.name))
                    ),
                )
            }
        } else {
            (String::new(), make_core_call(&method.name))
        };
        if method.error_type.is_some() {
            let err_conv = match cfg.async_pattern {
                AsyncPattern::Pyo3FutureIntoPy => pyo3_err_conv.as_str(),
                AsyncPattern::NapiNativeAsync => ".map_err(alef_napi_err)",
                AsyncPattern::WasmNativeAsync => ".map_err(alef_wasm_err)",
                AsyncPattern::TokioBlockOn | AsyncPattern::RBlockOn => {
                    ".map_err(|e| extendr_api::Error::Other(e.to_string().replace(\":\", \"_\").replace(\"/\", \"_\").replace(\"-\", \"_\").chars().take(255).collect::<String>()))"
                }
                _ => ".map_err(|e| e.to_string())",
            };
            if is_opaque {
                if matches!(method.return_type, TypeRef::Unit) {
                    format!("{detach_prelude}{core_call}{err_conv}?;\n        Ok(())")
                } else {
                    let wrap = wrap_return_with_mutex_mapped(
                        &result_expr,
                        &method.return_type,
                        type_name,
                        opaque_types,
                        mutex_types,
                        is_opaque,
                        method.returns_ref,
                        method.returns_cow,
                        mapper,
                    );
                    let cast = crate::codegen::generators::binding_helpers::primitive_return_cast_suffix(
                        &method.return_type,
                        cfg.cast_uints_to_i32,
                        cfg.cast_large_ints_to_f64,
                    );
                    format!("{detach_prelude}let result = {core_call}{err_conv}?;\n        Ok({wrap}{cast})")
                }
            } else {
                format!("{detach_prelude}{core_call}{err_conv}")
            }
        } else if is_opaque {
            let unwrapped_call = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
            let wrapped = wrap_return_with_mutex_mapped(
                &unwrapped_call,
                &method.return_type,
                type_name,
                opaque_types,
                mutex_types,
                is_opaque,
                method.returns_ref,
                method.returns_cow,
                mapper,
            );
            let cast = crate::codegen::generators::binding_helpers::primitive_return_cast_suffix(
                &method.return_type,
                cfg.cast_uints_to_i32,
                cfg.cast_large_ints_to_f64,
            );
            format!("{detach_prelude}{wrapped}{cast}")
        } else {
            format!("{detach_prelude}{core_call}")
        }
    };
    let adapter_key = format!("{}.{}", type_name, method.name);
    let has_adapter = adapter_bodies.contains_key(&adapter_key);

    // NOTE: For async Pyo3 methods with bindings, the bindings are moved INSIDE the async
    let body = if ref_let_bindings.is_empty() || has_adapter {
        body
    } else if method.is_async && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy {
        body
    } else {
        format!("{ref_let_bindings}{body}")
    };

    let needs_py = method.is_async && cfg.async_pattern == AsyncPattern::Pyo3FutureIntoPy;

    let same_object = if self_needs_mutex && is_ref_mut_receiver && body.contains("alef_lock_each") {
        let error = |message: &str| match cfg.async_pattern {
            AsyncPattern::Pyo3FutureIntoPy => format!("pyo3::exceptions::PyRuntimeError::new_err(\"{message}\")"),
            AsyncPattern::RBlockOn => format!("extendr_api::Error::Other(\"{message}\".to_string())"),
            _ => format!("\"{message}\".to_string()"),
        };
        crate::codegen::handle_locks::same_object_checks(&method.params, mutex_types, type_name, "&self.inner", error)
    } else {
        String::new()
    };
    let fallible = method.error_type.is_some() || !same_object.is_empty();
    let (body, ret) = if same_object.is_empty() {
        (body, ret)
    } else if method.error_type.is_some() {
        (format!("{same_object}{body}"), ret)
    } else {
        (
            format!("{same_object}Ok({{ {body} }})"),
            mapper.wrap_return(&return_type, true),
        )
    };

    let body = format!("{reference_prelude}{body}");

    let body = if needs_py && !opaque_can_delegate && !has_adapter && !pyo3_async_value {
        let err_msg = format!("Not implemented: {type_name}.{}", method.name);
        let suppress = if method.params.is_empty() {
            String::new()
        } else {
            let names: Vec<&str> = method.params.iter().map(|p| p.name.as_str()).collect();
            if names.len() == 1 {
                format!("let _ = {};\n        ", names[0])
            } else {
                format!("let _ = ({});\n        ", names.join(", "))
            }
        };
        format!("{suppress}Err(pyo3::exceptions::PyNotImplementedError::new_err(\"{err_msg}\"))")
    } else {
        body
    };
    let inject_py = needs_py || pyo3_sync_detach;
    let self_param = match (inject_py, params.is_empty()) {
        (true, true) => match needs_py {
            true => "&self, py: Python<'py>",
            false => "&self, py: Python<'_>",
        },
        (true, false) => match needs_py {
            true => "&self, py: Python<'py>, ",
            false => "&self, py: Python<'_>, ",
        },
        (false, true) => "&self",
        (false, false) => "&self, ",
    };

    let ret = if needs_py {
        "PyResult<Bound<'py, PyAny>>".to_string()
    } else if is_functional_ref_mut {
        mapper.wrap_return("Self", method.error_type.is_some())
    } else {
        ret
    };
    let method_lifetime = if needs_py { "<'py>" } else { "" };

    let (sig_start, sig_params, sig_end) = if self_param.len() + params.len() > 100 {
        let wrapped_params = param_strings.join(",\n        ");
        let py_param = if needs_py {
            "\n        py: Python<'py>,"
        } else if pyo3_sync_detach {
            "\n        py: Python<'_>,"
        } else {
            ""
        };
        (
            format!(
                "pub fn {}{method_lifetime}(\n        &self,{}\n        ",
                method.name, py_param
            ),
            wrapped_params,
            "\n    ) -> ".to_string(),
        )
    } else {
        (
            format!("pub fn {}{method_lifetime}({}", method.name, self_param),
            params,
            ") -> ".to_string(),
        )
    };

    let total_params = method.params.len() + 1 + if inject_py { 1 } else { 0 };
    let sig_defaults = if cfg.needs_signature {
        function_sig_defaults(&method.params)
    } else {
        String::new()
    };

    let signature = crate::codegen::template_env::render(
        "generators/methods/method_signature.jinja",
        crate::alef_context! {
            has_too_many_arguments => total_params > 7,
            has_missing_errors_doc => fallible,
            has_should_implement_trait => is_trait_method_name(&method.name),
            needs_signature => cfg.needs_signature,
            signature_prefix => cfg.signature_prefix,
            sig_defaults => sig_defaults,
            signature_suffix => cfg.signature_suffix,
            sig_start => sig_start,
            sig_params => sig_params,
            sig_end => sig_end,
            ret => ret,
            body => body,
        },
    );
    format!("{}{signature}", super::python_export_name_attr(&method.name, cfg))
}
