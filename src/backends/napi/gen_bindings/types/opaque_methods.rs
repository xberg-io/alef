//! NAPI opaque-type method wrappers, split out of types.rs.

use super::*;

/// Generate NAPI methods for an opaque struct (delegates to self.inner).
///
/// NOTE: NAPI-RS (TypeScript/Node.js) intentionally does NOT emit fluent builder classes
/// for DTO types (non-opaque structs with #[napi(object)]). TypeScript idiomatically uses
/// object literals for construction: `convert(html, { headingStyle: 'atx', wrap: true })`
/// rather than fluent builders like `new ConversionOptionsBuilder().headingStyle(...).build()`.
/// This contrasts with the Java backend, which nests builders inside records for idiomatic
/// Java construction patterns. DTO methods (withers returning Self) are exposed as free functions
/// accepting the instance as the first parameter (see gen_dto_method_fns).
#[allow(clippy::too_many_arguments)]
pub(in crate::backends::napi::gen_bindings) fn gen_opaque_struct_methods(
    typ: &TypeDef,
    mapper: &NapiMapper,
    cfg: &RustBindingConfig,
    opaque_types: &AHashSet<String>,
    prefix: &str,
    adapter_bodies: &crate::adapters::AdapterBodies,
    streaming_item_types: &ahash::AHashMap<String, String>,
    capsule_type_names: &AHashSet<String>,
    (mutex_types, async_held): (&AHashSet<String>, &AHashSet<String>),
    capsule_types: &std::collections::HashMap<String, crate::core::config::NodeCapsuleTypeConfig>,
    env_bound_types: &AHashSet<String>,
    inputs: Option<&super::super::containers::ContainerContext>,
) -> String {
    let mut impl_builder = ImplBuilder::new(&format!("{prefix}{}", typ.name));
    impl_builder.add_attr("napi");

    let (instance, statics) = partition_methods(&typ.methods);

    for method in &instance {
        if opaque_instance_method_is_dropped(method, &typ.name, adapter_bodies, capsule_type_names, opaque_types) {
            continue;
        }
        impl_builder.add_method(&gen_opaque_instance_method(
            method,
            mapper,
            typ,
            cfg,
            opaque_types,
            prefix,
            adapter_bodies,
            streaming_item_types,
            (mutex_types, async_held),
            capsule_types,
            env_bound_types,
            inputs,
        ));
    }
    for method in &statics {
        if opaque_static_method_is_dropped(method, &typ.name, adapter_bodies) {
            continue;
        }
        impl_builder.add_method(&gen_static_method(
            method,
            mapper,
            typ,
            (cfg, inputs),
            opaque_types,
            prefix,
            (mutex_types, async_held),
        ));
    }

    impl_builder.build()
}

/// True when `gen_opaque_struct_methods` drops an opaque instance method entirely — no
/// `#[napi]` wrapper is generated for it, for any of three reasons: `sanitized` with no adapter
/// override; a capsule-typed return (an external capsule type can't be constructed from a plain
/// `#[napi]` return); or an opaque-by-value param with no adapter override (opaque types only
/// implement `FromNapiValue` by reference, so a plain `#[napi]` method can't take one by value).
///
/// `gen_dts` (`errors.rs`) calls this same function to decide whether to declare the method in
/// `index.d.ts`, so the `.d.ts` can never promise an instance method the runtime binding drops.
/// ~keep
pub(in crate::backends::napi::gen_bindings) fn opaque_instance_method_is_dropped(
    method: &MethodDef,
    type_name: &str,
    adapter_bodies: &crate::adapters::AdapterBodies,
    capsule_type_names: &AHashSet<String>,
    opaque_types: &AHashSet<String>,
) -> bool {
    let adapter_key = format!("{type_name}.{}", method.name);
    if method.sanitized && !adapter_bodies.contains_key(&adapter_key) {
        return true;
    }
    let returns_capsule = match &method.return_type {
        TypeRef::Named(name) => capsule_type_names.contains(name),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => capsule_type_names.contains(name),
            _ => false,
        },
        _ => false,
    };
    if returns_capsule {
        return true;
    }
    // FromNapiValue and cannot appear as plain `#[napi]` method params. These methods (e.g.
    let has_opaque_by_value_param = method.params.iter().any(|p| {
        let inner_ty = match &p.ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            other => other,
        };
        matches!(inner_ty, TypeRef::Named(name) if opaque_types.contains(name) && !p.is_ref)
    });
    has_opaque_by_value_param && !adapter_bodies.contains_key(&adapter_key)
}

/// True when `gen_opaque_struct_methods` drops an opaque static method entirely — `sanitized`
/// with no adapter override is the only reason (unlike instance methods, `gen_static_method`
/// always emits a real `#[napi]` wrapper, falling back to an unimplemented body rather than
/// dropping the method, when it can't auto-delegate).
///
/// `gen_dts` calls this same function so `index.d.ts` never promises a static method the
/// runtime binding drops. ~keep
pub(in crate::backends::napi::gen_bindings) fn opaque_static_method_is_dropped(
    method: &MethodDef,
    type_name: &str,
    adapter_bodies: &crate::adapters::AdapterBodies,
) -> bool {
    let adapter_key = format!("{type_name}.{}", method.name);
    method.sanitized && !adapter_bodies.contains_key(&adapter_key)
}

/// Generate an opaque instance method that delegates to self.inner.
#[allow(clippy::too_many_arguments)]
pub(in crate::backends::napi::gen_bindings) fn gen_opaque_instance_method(
    method: &MethodDef,
    mapper: &NapiMapper,
    typ: &TypeDef,
    cfg: &RustBindingConfig,
    opaque_types: &AHashSet<String>,
    prefix: &str,
    adapter_bodies: &crate::adapters::AdapterBodies,
    streaming_item_types: &ahash::AHashMap<String, String>,
    (mutex_types, async_held): (&AHashSet<String>, &AHashSet<String>),
    capsule_types: &std::collections::HashMap<String, crate::core::config::NodeCapsuleTypeConfig>,
    env_bound_types: &AHashSet<String>,
    inputs: Option<&super::super::containers::ContainerContext>,
) -> String {
    let fallible_inputs = super::super::inputs::has_inputs(inputs, &method.params);
    let has_promoted_required = !promoted_required(&method.params).is_empty();
    let params = function_params(&method.params, &|ty| {
        if let crate::core::ir::TypeRef::Named(name) = ty
            && let Some(capsule_cfg) = capsule_types.get(name)
        {
            return format!(
                "{}::{}",
                capsule_cfg.from_module.replace('-', "_"),
                capsule_cfg.type_name
            );
        }
        let binding_type = super::super::inputs::binding_type(inputs, ty);
        let mapped = boundary_type(mapper, &binding_type);
        if matches!(&binding_type, TypeRef::Named(name) if opaque_types.contains(name)) {
            return format!("&{mapped}");
        }
        mapped
    });
    let adapter_key_for_stream = format!("{}.{}", typ.name, method.name);
    let stream_item = streaming_item_types.get(&adapter_key_for_stream);
    let return_type = if stream_item.is_some() {
        format!("{}Iterator", method.name.to_pascal_case())
    } else {
        boundary_type(mapper, &method.return_type)
    };
    let async_unit_result = async_unit_returns_result(method.is_async, &return_type, cfg);
    let fallible = method.error_type.is_some() || has_promoted_required || fallible_inputs || async_unit_result;
    let return_annotation = mapper.wrap_return(&return_type, fallible);

    let js_name = to_node_name(&method.name);
    let js_name_attr = if js_name != method.name {
        format!("(js_name = \"{}\")", js_name)
    } else {
        String::new()
    };

    let async_kw = if method.is_async { "async " } else { "" };

    let type_name = &typ.name;
    let is_owned_receiver = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::Owned));
    let is_ref_mut_receiver = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut));

    let has_mut_methods = typ
        .methods
        .iter()
        .any(|m| matches!(m.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut)));

    let self_ref_return =
        method.returns_ref && matches!(&method.return_type, crate::core::ir::TypeRef::Named(n) if n == type_name);

    let call_args =
        super::super::inputs::call_args(napi_gen_call_args(&method.params, opaque_types), inputs, &method.params);

    let has_named_ref_param = method.params.iter().any(|p| {
        crate::codegen::shared::is_named_ref_param_pub(p, opaque_types)
            && !crate::codegen::shared::is_lent_in_call(p)
            && !crate::codegen::str_slices::is_borrowed_dto(p, opaque_types)
    });
    let opaque_can_delegate = !method.sanitized
        && (!is_ref_mut_receiver || has_mut_methods)
        && (!is_owned_receiver || typ.is_clone)
        && !has_named_ref_param
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && crate::codegen::shared::is_delegatable_param(&p.ty, opaque_types))
        && crate::codegen::shared::is_opaque_delegatable_type(&method.return_type);

    // A `Mutex`-held handle keeps its guard across `.await`, which makes the future non-`Send`.
    // The key is whether the type has any `&mut self` method, not this receiver. ~keep
    let make_async_core_call = |method_name: &str| -> String {
        if has_mut_methods {
            format!(
                "alef_run_local(vec![alef_handle_key(&inner)], move || async move {{ \
                 inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{method_name}({call_args}).await }})"
            )
        } else {
            format!("inner.{method_name}({call_args})")
        }
    };

    // Only a type some async export holds can be found locked by a synchronous method. ~keep
    let throws_when_busy = has_mut_methods && !method.is_async && async_held.contains(type_name);
    let locked_inner = if throws_when_busy {
        "alef_lock_now(&self.inner)?"
    } else {
        "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)"
    };

    let async_result = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
    let async_result_wrap = napi_wrap_return(
        &async_result,
        &method.return_type,
        type_name,
        opaque_types,
        true,
        method.returns_ref,
        prefix,
        mutex_types,
    );

    let adapter_key = format!("{type_name}.{}", method.name);
    let adapter_body = adapter_bodies.get(&adapter_key);
    let mut refuses_arguments = false;
    let mut same_object = String::new();
    let body = if let Some(adapter_body) = adapter_body {
        adapter_body.clone()
    } else if !opaque_can_delegate {
        if cfg.has_serde
            && !method.sanitized
            && generators::has_named_params(&method.params, opaque_types)
            && method.error_type.is_some()
            && crate::codegen::shared::is_opaque_delegatable_type(&method.return_type)
        {
            let err_conv = ".map_err(alef_napi_err)";
            let mut serde_bindings =
                generators::gen_serde_let_bindings(&method.params, opaque_types, cfg.core_import, err_conv, "        ");
            serde_bindings.push_str(&napi_method_param_bindings(&method.params, method.is_async));
            let serde_call_args = if has_promoted_required {
                generators::gen_call_args_with_let_bindings_mutex_no_promote(&method.params, opaque_types, mutex_types)
            } else {
                generators::gen_call_args_with_let_bindings_mutex(&method.params, opaque_types, mutex_types)
            };
            let serde_call_args = napi_apply_primitive_casts_to_call_args(&serde_call_args, &method.params);
            let core_call = if has_mut_methods && method.is_async {
                serde_bindings.push_str("let inner = self.inner.clone();\n        ");
                make_async_core_call(&method.name).replace(&format!("({call_args})"), &format!("({serde_call_args})"))
            } else if has_mut_methods {
                format!("{locked_inner}.{}({serde_call_args})", method.name)
            } else {
                format!("self.inner.{}({serde_call_args})", method.name)
            };
            let await_suffix = if method.is_async { ".await" } else { "" };
            if matches!(method.return_type, TypeRef::Unit) {
                format!("{serde_bindings}{core_call}{await_suffix}{err_conv}?;\n    Ok(())")
            } else if self_ref_return {
                format!(
                    "{serde_bindings}{core_call}{await_suffix}{err_conv}?;\n    Ok(Self {{ inner: self.inner.clone() }})"
                )
            } else {
                let result = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
                let wrap = napi_wrap_return(
                    &result,
                    &method.return_type,
                    type_name,
                    opaque_types,
                    true,
                    method.returns_ref,
                    prefix,
                    mutex_types,
                );
                format!("{serde_bindings}let result = {core_call}{await_suffix}{err_conv}?;\n    Ok({wrap})")
            }
        } else {
            generators::gen_unimplemented_body(
                &method.return_type,
                &format!("{type_name}.{}", method.name),
                method.error_type.is_some(),
                cfg,
                &method.params,
                opaque_types,
            )
        }
    } else if method.is_async {
        let mut inner_clone_line = format!(
            "let inner = self.inner.clone();\n    {}",
            napi_method_param_bindings(&method.params, true)
        );
        let receiver = if has_mut_methods {
            "inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)"
        } else {
            "inner"
        };
        let core_call_str = crate::backends::napi::gen_bindings::functions::locked_in_future(
            &format!("{receiver}.{}({call_args})", method.name),
            &method.params,
            opaque_types,
            mutex_types,
            has_mut_methods.then_some((type_name.as_str(), is_ref_mut_receiver)),
            &mut inner_clone_line,
        )
        .unwrap_or_else(|| make_async_core_call(&method.name));
        if is_ref_mut_receiver {
            same_object = crate::codegen::handle_locks::same_object_checks(
                &method.params,
                mutex_types,
                type_name,
                "&self.inner",
                |message| format!("napi::Error::from_reason(\"{message}\")"),
            );
        }
        generators::gen_async_body(
            &core_call_str,
            cfg,
            method.error_type.is_some(),
            &async_result_wrap,
            true,
            &inner_clone_line,
            matches!(method.return_type, TypeRef::Unit),
            Some(&return_type),
        )
    } else {
        let use_let_bindings = generators::has_named_params(&method.params, opaque_types);
        let (mut let_bindings, call_args_for_call) = if use_let_bindings {
            let bindings = if has_promoted_required {
                generators::gen_named_let_bindings_no_promote(
                    &method.params,
                    opaque_types,
                    &ahash::AHashSet::new(),
                    cfg.core_import,
                    cfg.type_paths,
                )
            } else {
                generators::gen_named_let_bindings_pub_with_paths(
                    &method.params,
                    opaque_types,
                    &ahash::AHashSet::new(),
                    cfg.core_import,
                    cfg.type_paths,
                )
            };
            let args = napi_apply_primitive_casts_to_call_args(
                &if has_promoted_required {
                    generators::gen_call_args_with_let_bindings_mutex_no_promote(
                        &method.params,
                        opaque_types,
                        mutex_types,
                    )
                } else {
                    generators::gen_call_args_with_let_bindings_mutex(&method.params, opaque_types, mutex_types)
                },
                &method.params,
            );
            (bindings, args)
        } else {
            (String::new(), napi_gen_call_args(&method.params, opaque_types))
        };
        let call_args_for_call = super::super::inputs::call_args(call_args_for_call, inputs, &method.params);
        let_bindings.push_str(&napi_method_param_bindings(&method.params, false));
        let core_call = if is_owned_receiver && has_mut_methods {
            format!("{locked_inner}.clone().{}({})", method.name, call_args_for_call)
        } else if is_owned_receiver {
            format!("(*self.inner).clone().{}({})", method.name, call_args_for_call)
        } else if has_mut_methods {
            format!("{locked_inner}.{}({})", method.name, call_args_for_call)
        } else {
            format!("self.inner.{}({})", method.name, call_args_for_call)
        };
        let receiver = (has_mut_methods && !is_owned_receiver).then_some((type_name.as_str(), is_ref_mut_receiver));
        let core_call = crate::codegen::handle_locks::locked_call_refusing(
            core_call,
            &method.params,
            mutex_types,
            receiver,
            Some((crate::codegen::handle_locks::Busy::Node, async_held)),
        );
        refuses_arguments = core_call.contains("alef_lock_each_with");
        if is_ref_mut_receiver && core_call.contains("alef_lock_each") {
            same_object = crate::codegen::handle_locks::same_object_checks(
                &method.params,
                mutex_types,
                type_name,
                "&self.inner",
                |message| format!("napi::Error::from_reason(\"{message}\")"),
            );
        }
        if method.error_type.is_some() {
            let err_conv = ".map_err(alef_napi_err)";
            if matches!(method.return_type, TypeRef::Unit) {
                format!("{let_bindings}{core_call}{err_conv}?;\n    Ok(())")
            } else if self_ref_return {
                format!("{let_bindings}{core_call}{err_conv}?;\n    Ok(Self {{ inner: self.inner.clone() }})")
            } else {
                let result = apply_return_newtype_unwrap("result", &method.return_newtype_wrapper);
                let wrap = napi_wrap_return(
                    &result,
                    &method.return_type,
                    type_name,
                    opaque_types,
                    true,
                    method.returns_ref,
                    prefix,
                    mutex_types,
                );
                format!("{let_bindings}let result = {core_call}{err_conv}?;\n    Ok({wrap})")
            }
        } else if self_ref_return {
            format!("{let_bindings}{core_call};\n    Self {{ inner: self.inner.clone() }}")
        } else {
            let result = apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper);
            format!(
                "{let_bindings}{}",
                napi_wrap_return(
                    &result,
                    &method.return_type,
                    type_name,
                    opaque_types,
                    true,
                    method.returns_ref,
                    prefix,
                    mutex_types,
                )
            )
        }
    };

    let body = if adapter_body.is_some() {
        super::super::inputs::prepare_adapter_bindings(body, inputs, &method.params)
    } else {
        super::super::inputs::prepare_bindings(body, inputs, &method.params, &method.params, true)
    };
    let body = super::super::inputs::wrap_body(
        body,
        fallible_inputs,
        method.error_type.is_some() || has_promoted_required || async_unit_result,
    );
    let body = wrap_promoted_required_body(
        body,
        &method.params,
        method.error_type.is_some(),
        method.is_async,
        matches!(method.return_type, TypeRef::Unit),
    );
    // A body that borrows through `?` or refuses its arguments must return a `Result` even when the
    // core call cannot fail.
    let refuses = throws_when_busy || refuses_arguments || !same_object.is_empty();
    let (sync_body, return_annotation) = if refuses && !fallible && adapter_body.is_none() {
        (
            format!("{same_object}Ok({{\n    {body}\n    }})"),
            mapper.wrap_return(&return_type, true),
        )
    } else {
        (format!("{same_object}{body}"), return_annotation)
    };

    let mut attrs = String::new();
    let sanitized_method_doc =
        crate::codegen::doc_emission::sanitize_rust_idioms(&method.doc, crate::codegen::doc_emission::DocTarget::TsDoc);
    crate::codegen::doc_emission::emit_rustdoc(&mut attrs, &sanitized_method_doc, "");
    if method.params.len() + 1 > 7 {
        attrs.push_str("#[allow(clippy::too_many_arguments)]\n");
    }
    if method.error_type.is_some() || has_promoted_required {
        attrs.push_str("#[allow(clippy::missing_errors_doc)]\n");
    }
    if has_mut_methods && method.is_async {
        attrs.push_str("#[allow(clippy::await_holding_lock)]\n");
    }
    if generators::is_trait_method_name(&method.name) {
        attrs.push_str("#[allow(clippy::should_implement_trait)]\n");
    }
    // A gated method keeps its gate rather than being filtered: `#[napi]` expands to a real Rust
    // item, the scaffolded `-node` crate declares every referenced cfg feature as a default-on
    // passthrough (`scaffold::languages::node`), and `rustc` resolves the gate — the same contract
    // top-level functions already get from `support::prepend_cfg`. `method.cfg` already carries its
    // `impl` block's gate AND-combined; `typ.cfg` is deliberately not folded in, because nothing in
    // this backend gates the struct or its impl block on it. ~keep
    attrs.push_str(&method.rust_cfg_attribute());
    let sync_item = format!(
        "{attrs}#[napi{js_name_attr}]\npub {async_kw}fn {}(&self, {params}) -> {return_annotation} {{\n    \
         {sync_body}\n}}",
        method.name
    );

    // Additive `*Async` entry point: a sync method runs on the JS thread, so offer the same work
    // on NAPI's thread pool without changing the sync signature. Streaming adapters and
    // already-async methods own their threading model, and a borrowed return cannot be moved into
    // the task.
    let async_js_name = to_node_name(&format!("{}_async", method.name));
    // A sibling method may already resolve to that JS name (`foo_async`), which would register the
    // same export twice.
    if method.is_async
        || adapter_body.is_some()
        || method.name.ends_with("_async")
        || typ
            .methods
            .iter()
            .any(|other| other.name != method.name && to_node_name(&other.name) == async_js_name)
    {
        return sync_item;
    }
    let capsule_names: AHashSet<String> = capsule_types.keys().cloned().collect();
    if !super::super::async_variants::call_supports_async_variant(
        &method.params,
        &method.return_type,
        method.returns_ref,
        method.returns_cow,
        opaque_types,
        &capsule_names,
        env_bound_types,
    ) {
        return sync_item;
    }
    let variant = super::super::async_variants::gen_method_variant(
        &format!("{}_async", method.name),
        &async_js_name,
        &params,
        &return_type,
        &blocking_worker_lock(&body),
        fallible,
        &method.rust_cfg_attribute(),
    );
    format!("{sync_item}\n\n{variant}")
}

/// The task of an async variant runs on a worker, where waiting for the handle is safe, so it
/// takes the blocking lock. The body may have been serialized from tokens, which spaces the
/// try-lock call out.
fn blocking_worker_lock(body: &str) -> String {
    static TRY_LOCK: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"alef_lock_now\s*\(\s*&\s*self\s*\.\s*inner\s*\)\s*\?").expect("static regex")
    });
    static TRY_LOCK_EACH: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"alef_lock_each_with\s*\(\s*(\w+)\s*,\s*alef_lock_now\s*\)\s*\?").expect("static regex")
    });
    let body = TRY_LOCK.replace_all(
        body,
        "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)",
    );
    TRY_LOCK_EACH.replace_all(&body, "alef_lock_each($1)").into_owned()
}
