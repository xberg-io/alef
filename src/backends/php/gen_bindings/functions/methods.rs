use crate::adapters::AdapterBodies;
use crate::backends::php::gen_bindings::callbacks::{borrowed, busy_checks, pin, refuse_busy, route, route_blocking};
use crate::backends::php::type_map::PhpMapper;
use crate::codegen::doc_emission;
use crate::codegen::generators;
use crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap;
use crate::codegen::shared;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{EnumDef, FunctionDef, MethodDef, ParamDef, TypeDef, TypeRef};
use ahash::AHashSet;
use heck::ToLowerCamelCase;

use super::super::helpers::{
    gen_php_call_args, gen_php_call_args_with_let_bindings, gen_php_function_params,
    gen_php_lossy_binding_to_core_fields, gen_php_named_let_bindings, guard_panics, has_json_param,
    param_conversion_is_fallible, php_wrap_return, warn_omitted, wrap_body_in_ok,
};
use super::params::{
    PhpEnumReturnSets, PhpFunctionTarget, PhpParamTypeSets, apply_bridge_none_substitutions,
    apply_default_param_substitutions, bridge_param_names, gen_php_serde_let_bindings, has_ref_named_params,
    has_sanitized_recoverable, is_php_bytes_return, override_bytes_return_type, promote_default_params,
    promoted_default_param_names, return_type_sig,
};
use super::stubs::gen_stub_return;

#[allow(clippy::too_many_arguments)]
/// Generate an instance method binding for an opaque struct.
pub(crate) fn gen_instance_method(
    method: &MethodDef,
    mapper: &PhpMapper,
    is_opaque: bool,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    core_import: &str,
    adapter_bodies: &AdapterBodies,
    mutex_types: &AHashSet<String>,
) -> String {
    let string_enum_names = &mapper.enum_names;
    let json_string_enum_names = &mapper.json_string_enum_names;
    let empty_bridges = AHashSet::new();
    let params = gen_php_function_params(&method.params, mapper, opaque_types, &empty_bridges);
    let return_type = mapper.return_type(&method.return_type);
    let adapter_key = format!("{type_name}.{}", method.name);
    // A `Json` parameter is decoded in the call arguments with `?`, so the wrapper returns a result.
    let decodes_fallibly = has_json_param(&method.params)
        || method
            .params
            .iter()
            .any(|p| param_conversion_is_fallible(p, opaque_types, &mapper.enum_names));
    let json_wrap = method.error_type.is_none() && decodes_fallibly && !adapter_bodies.contains_key(&adapter_key);
    let mut return_annotation = mapper.wrap_return(&return_type, method.error_type.is_some() || json_wrap);
    if is_php_bytes_return(&method.return_type) {
        return_annotation = override_bytes_return_type(&return_annotation);
    }

    let can_delegate = shared::can_auto_delegate(method, opaque_types);

    let params_str = if params.is_empty() { String::new() } else { params };

    let self_ref_return =
        method.returns_ref && matches!(&method.return_type, TypeRef::Named(n) if n.as_str() == type_name);
    const PHP_ERR_CONV: &str = ".map_err(alef_php_err)";

    let mut same_object = String::new();
    // A body alef did not render cannot be routed.
    let mut pinned_body = adapter_bodies.contains_key(&adapter_key);
    let body = if let Some(body) = adapter_bodies.get(&adapter_key) {
        body.clone()
    } else if can_delegate && is_opaque && !method.params.iter().any(generators::is_named_list) {
        let call_args = gen_php_call_args(&method.params, opaque_types, &mapper.enum_names);
        let is_owned_receiver = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::Owned));
        let needs_lock = mutex_types.contains(type_name);
        let core_call = if is_owned_receiver && needs_lock {
            format!(
                "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().{}({})",
                method.name, call_args
            )
        } else if is_owned_receiver {
            format!("(*self.inner).clone().{}({})", method.name, call_args)
        } else if needs_lock {
            format!(
                "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{}({})",
                method.name, call_args
            )
        } else {
            format!("self.inner.{}({})", method.name, call_args)
        };
        let receiver = (needs_lock && !matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::Owned)))
            .then_some((
                type_name,
                matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut)),
            ));
        let core_call = crate::codegen::handle_locks::locked_call(core_call, &method.params, mutex_types, receiver);
        if matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut))
            && core_call.contains("alef_lock_each")
        {
            same_object = crate::codegen::handle_locks::same_object_checks(
                &method.params,
                mutex_types,
                type_name,
                "&self.inner",
                |message| format!("ext_php_rs::exception::PhpException::from_message(\"{message}\".to_string())"),
            );
        }
        let borrows_guard = self_ref_return || (needs_lock && method.returns_ref);
        let core_call = if borrows_guard {
            pinned_body = true;
            core_call
        } else {
            route(core_call, &borrowed(true, &method.params, opaque_types))
        };
        if method.error_type.is_some() {
            if matches!(method.return_type, TypeRef::Unit) {
                crate::backends::php::template_env::render(
                    "php_result_unit_body.jinja",
                    crate::alef_context! {
                        core_call => &core_call,
                    },
                )
            } else if self_ref_return {
                format!("{core_call}{PHP_ERR_CONV}?;\n    Ok(Self {{ inner: self.inner.clone() }})")
            } else {
                let wrap = php_wrap_return(
                    &apply_return_newtype_unwrap("result", &method.return_newtype_wrapper),
                    &method.return_type,
                    type_name,
                    opaque_types,
                    true,
                    method.returns_ref,
                    method.returns_cow,
                    mutex_types,
                    json_string_enum_names,
                    string_enum_names,
                );
                crate::backends::php::template_env::render(
                    "php_result_wrapped_body.jinja",
                    crate::alef_context! {
                        core_call => &core_call,
                        wrap => &wrap,
                    },
                )
            }
        } else if self_ref_return {
            format!("{core_call};\n    Self {{ inner: self.inner.clone() }}")
        } else {
            php_wrap_return(
                &apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper),
                &method.return_type,
                type_name,
                opaque_types,
                true,
                method.returns_ref,
                method.returns_cow,
                mutex_types,
                json_string_enum_names,
                string_enum_names,
            )
        }
    } else if is_opaque {
        let let_bindings = gen_php_named_let_bindings(&method.params, opaque_types, enum_names, core_import, None);
        let call_args = gen_php_call_args_with_let_bindings(&method.params, opaque_types, enum_names, mutex_types);
        let needs_lock = mutex_types.contains(type_name);
        let core_call = if needs_lock {
            format!(
                "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{}({})",
                method.name, call_args
            )
        } else {
            format!("self.inner.{}({})", method.name, call_args)
        };
        let receiver = (needs_lock && !matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::Owned)))
            .then_some((
                type_name,
                matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut)),
            ));
        let core_call = crate::codegen::handle_locks::locked_call(core_call, &method.params, mutex_types, receiver);
        if matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut))
            && core_call.contains("alef_lock_each")
        {
            same_object = crate::codegen::handle_locks::same_object_checks(
                &method.params,
                mutex_types,
                type_name,
                "&self.inner",
                |message| format!("ext_php_rs::exception::PhpException::from_message(\"{message}\".to_string())"),
            );
        }
        let borrows_guard = self_ref_return || (needs_lock && method.returns_ref);
        let core_call = if borrows_guard {
            pinned_body = true;
            core_call
        } else {
            route(core_call, &borrowed(true, &method.params, opaque_types))
        };
        if method.error_type.is_some() {
            if matches!(method.return_type, TypeRef::Unit) {
                crate::backends::php::template_env::render(
                    "php_result_unit_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &let_bindings,
                        core_call => &core_call,
                    },
                )
            } else if self_ref_return {
                format!("{let_bindings}{core_call}{PHP_ERR_CONV}?;\n    Ok(Self {{ inner: self.inner.clone() }})")
            } else {
                let wrap = php_wrap_return(
                    &apply_return_newtype_unwrap("result", &method.return_newtype_wrapper),
                    &method.return_type,
                    type_name,
                    opaque_types,
                    true,
                    method.returns_ref,
                    method.returns_cow,
                    mutex_types,
                    json_string_enum_names,
                    string_enum_names,
                );
                crate::backends::php::template_env::render(
                    "php_result_wrapped_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &let_bindings,
                        core_call => &core_call,
                        wrap => &wrap,
                    },
                )
            }
        } else if self_ref_return {
            format!("{let_bindings}{core_call};\n    Self {{ inner: self.inner.clone() }}")
        } else {
            format!(
                "{let_bindings}{}",
                php_wrap_return(
                    &apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper),
                    &method.return_type,
                    type_name,
                    opaque_types,
                    true,
                    method.returns_ref,
                    method.returns_cow,
                    mutex_types,
                    json_string_enum_names,
                    string_enum_names,
                )
            )
        }
    } else {
        warn_omitted(
            type_name,
            &method.name,
            "its receiver, parameters or return type cannot be delegated",
        );
        return String::new();
    };
    let body = if json_wrap { wrap_body_in_ok(&body) } else { body };
    let body = if same_object.is_empty() {
        body
    } else if method.error_type.is_some() || json_wrap {
        format!("{same_object}{body}")
    } else {
        return_annotation = mapper.wrap_return(&return_type, true);
        if is_php_bytes_return(&method.return_type) {
            return_annotation = override_bytes_return_type(&return_annotation);
        }
        format!("{same_object}{}", wrap_body_in_ok(&body))
    };
    let body = if pinned_body {
        pin(body, &return_annotation)
    } else {
        body
    };
    let checks = busy_checks(Some(type_name), &method.params, mutex_types);
    let (body, return_annotation) = refuse_busy(body, return_annotation, checks);
    let (body, return_annotation) = guard_panics(
        body,
        return_annotation,
        &method.params,
        opaque_types,
        &mapper.enum_names,
        mapper.returns_checked(&method.return_type),
    );

    let mut out = String::new();
    // The `#[php_impl]` facade is Rust source, so doc text must be emitted as Rust line
    doc_emission::emit_rustdoc(&mut out, &method.doc, "    ");
    let trait_allow = if generators::is_trait_method_name(&method.name) {
        "#[allow(clippy::should_implement_trait)]\n"
    } else {
        ""
    };
    // that collides with a user-written `pub fn initialize(&self)` during `#[php_impl]`
    // name via `#[php(name = "initialize")]`.
    let (rust_name, php_rename_attr) = match method.name.as_str() {
        "initialize" => (
            "initialize_plugin".to_string(),
            "#[php(name = \"initialize\")]\n    ".to_string(),
        ),
        _ => (method.name.clone(), String::new()),
    };
    let ret_sig = return_type_sig(&return_annotation);
    out.push_str("    ");
    out.push_str(&php_rename_attr);
    out.push_str(trait_allow);
    if params_str.is_empty() {
        out.push_str(&crate::backends::php::template_env::render(
            "php_method_definition_no_params.jinja",
            crate::alef_context! {
                name => &rust_name,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    } else {
        out.push_str(&crate::backends::php::template_env::render(
            "php_method_definition_with_params.jinja",
            crate::alef_context! {
                name => &rust_name,
                params => &params_str,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    }
    out
}

/// A map that [`gen_php_call_args`] converts where it is passed. A `&mut` one needs a binding that
/// outlives the call. Lists are covered by [`generators::is_container_binding_param`]. ~keep
fn is_inline_map_param(param: &ParamDef) -> bool {
    let ty = match &param.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    !param.is_mut && matches!(ty, TypeRef::Map(_, _))
}

/// Generate an instance method binding for a non-opaque struct (uses gen_lossy_binding_to_core_fields).
#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_instance_method_non_opaque(
    method: &MethodDef,
    mapper: &PhpMapper,
    typ: &TypeDef,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    enums: &[EnumDef],
    bridge_type_aliases: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
) -> String {
    let string_enum_names = &mapper.enum_names;
    let json_string_enum_names = &mapper.json_string_enum_names;
    let params = gen_php_function_params(&method.params, mapper, opaque_types, bridge_type_aliases);
    let return_type = mapper.return_type(&method.return_type);
    // A `Json` argument and a list of structs are decoded with `?`, so the wrapper returns a result.
    let decodes_fallibly = has_json_param(&method.params)
        || method
            .params
            .iter()
            .any(|p| param_conversion_is_fallible(p, opaque_types, &mapper.enum_names));
    // Starting the shared runtime can fail, so an async method throws even when the core call cannot. ~keep
    let json_wrap = method.error_type.is_none() && (decodes_fallibly || method.is_async);
    let mut return_annotation = mapper.wrap_return(&return_type, method.error_type.is_some() || json_wrap);
    if is_php_bytes_return(&method.return_type) {
        return_annotation = override_bytes_return_type(&return_annotation);
    }

    let is_ref_mut_receiver = matches!(method.receiver.as_ref(), Some(crate::core::ir::ReceiverKind::RefMut));
    let has_mut_methods = mutex_types.contains(&typ.name);

    let can_delegate = !method.sanitized
        && (!is_ref_mut_receiver || has_mut_methods)
        && method.params.iter().all(|p| {
            !p.sanitized && (generators::is_container_binding_param(p, opaque_types) || is_inline_map_param(p))
        })
        && shared::is_delegatable_return(&method.return_type);

    let params_str = if params.is_empty() { String::new() } else { params };

    let body = if can_delegate {
        let let_bindings =
            gen_php_named_let_bindings(&method.params, opaque_types, &mapper.enum_names, core_import, None);
        let call_args =
            gen_php_call_args_with_let_bindings(&method.params, opaque_types, &mapper.enum_names, mutex_types);
        let field_conversions = gen_php_lossy_binding_to_core_fields(
            typ,
            core_import,
            &mapper.enum_names,
            &mapper.untagged_data_enum_names,
            enums,
        );
        let field_conversions = format!("{let_bindings}{field_conversions}");
        let call = format!("core_self.{}({})", method.name, call_args);
        let core_call = if method.is_async {
            blocking(&call)
        } else {
            route(call, &borrowed(true, &method.params, opaque_types))
        };

        let wrapped_call = php_wrap_return(
            &apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper),
            &method.return_type,
            &typ.name,
            opaque_types,
            typ.is_opaque,
            method.returns_ref,
            method.returns_cow,
            mutex_types,
            json_string_enum_names,
            string_enum_names,
        );

        let is_enum_return =
            matches!(&method.return_type, TypeRef::Named(n) if mapper.debug_enum_names.contains(n.as_str()));

        if method.error_type.is_some() {
            if is_enum_return {
                crate::backends::php::template_env::render(
                    "php_result_debug_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &field_conversions,
                        core_call => &core_call,
                    },
                )
            } else {
                let wrap = php_wrap_return(
                    &apply_return_newtype_unwrap("result", &method.return_newtype_wrapper),
                    &method.return_type,
                    &typ.name,
                    opaque_types,
                    typ.is_opaque,
                    method.returns_ref,
                    method.returns_cow,
                    mutex_types,
                    json_string_enum_names,
                    string_enum_names,
                );
                crate::backends::php::template_env::render(
                    "php_result_wrapped_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &field_conversions,
                        core_call => &core_call,
                        wrap => &wrap,
                    },
                )
            }
        } else if is_enum_return {
            crate::backends::php::template_env::render(
                "php_debug_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &field_conversions,
                    core_call => &core_call,
                },
            )
        } else {
            crate::backends::php::template_env::render(
                "php_wrapped_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &field_conversions,
                    wrapped_call => &wrapped_call,
                },
            )
        }
    } else {
        warn_omitted(
            &typ.name,
            &method.name,
            "its receiver, parameters or return type cannot be delegated",
        );
        return String::new();
    };
    let body = if json_wrap { wrap_body_in_ok(&body) } else { body };
    let body = if method.is_async {
        route_blocking(body, &borrowed(true, &method.params, opaque_types))
    } else {
        body
    };
    let checks = busy_checks(Some(&typ.name), &method.params, mutex_types);
    let (body, return_annotation) = refuse_busy(body, return_annotation, checks);
    let converts_receiver =
        body.contains(".into()") || body.contains("Into::into") || body.contains("::from(self.clone())");
    let (body, return_annotation) = guard_panics(
        body,
        return_annotation,
        &method.params,
        opaque_types,
        &mapper.enum_names,
        converts_receiver || mapper.returns_checked(&method.return_type),
    );

    let trait_allow = if generators::is_trait_method_name(&method.name) {
        "#[allow(clippy::should_implement_trait)]\n"
    } else {
        ""
    };
    // emitting a user `pub fn initialize(&self)` collides during `#[php_impl]` expansion.
    let (rust_name, php_rename_attr) = match method.name.as_str() {
        "initialize" => (
            "initialize_plugin".to_string(),
            "    #[php(name = \"initialize\")]\n".to_string(),
        ),
        _ => (method.name.clone(), String::new()),
    };
    let ret_sig = return_type_sig(&return_annotation);
    if params_str.is_empty() {
        format!(
            "{php_rename_attr}{trait_allow}pub fn {rust_name}(&self){ret_sig} {{\n    \
             {body}\n\
             }}"
        )
    } else {
        format!(
            "{php_rename_attr}{trait_allow}pub fn {rust_name}(&self, {params_str}){ret_sig} {{\n    \
             {body}\n\
             }}"
        )
    }
}

/// Whether the binding declares this static method. `type_stubs.rs` calls it too, so a stub never
/// promises a method the extension does not define.
pub(crate) fn binds_static_method(method: &MethodDef, opaque_types: &AHashSet<String>) -> bool {
    shared::can_auto_delegate_with_named_let_bindings(method, opaque_types)
}

/// `call` run to completion on the extension's shared runtime.
fn blocking(call: &str) -> String {
    // An argument decoded with `?` needs a block that can fail. ~keep
    if call.contains(")?") {
        format!("WORKER_RUNTIME.block_on(async {{ Ok::<_, ext_php_rs::exception::PhpException>({call}.await) }})??")
    } else {
        format!("WORKER_RUNTIME.block_on(async {{ {call}.await }})?")
    }
}

/// Generate a static method binding.
pub(crate) fn gen_static_method(
    method: &MethodDef,
    mapper: &PhpMapper,
    opaque_types: &AHashSet<String>,
    typ: &TypeDef,
    mutex_types: &AHashSet<String>,
    core_import: &str,
) -> String {
    let string_enum_names = &mapper.enum_names;
    let json_string_enum_names = &mapper.json_string_enum_names;
    let empty_bridges = AHashSet::new();
    let params = gen_php_function_params(&method.params, mapper, opaque_types, &empty_bridges);
    let return_type = mapper.return_type(&method.return_type);
    let decodes_fallibly = has_json_param(&method.params)
        || method
            .params
            .iter()
            .any(|p| param_conversion_is_fallible(p, opaque_types, &mapper.enum_names));
    let json_wrap = method.error_type.is_none() && (decodes_fallibly || method.is_async);
    let mut return_annotation = mapper.wrap_return(&return_type, method.error_type.is_some() || json_wrap);
    if is_php_bytes_return(&method.return_type) {
        return_annotation = override_bytes_return_type(&return_annotation);
    }

    let core_type_path = typ.rust_path.replace('-', "_");
    let let_bindings = gen_php_named_let_bindings(&method.params, opaque_types, &mapper.enum_names, core_import, None);
    let call_args = gen_php_call_args_with_let_bindings(&method.params, opaque_types, &mapper.enum_names, mutex_types);

    let body = if binds_static_method(method, opaque_types) {
        let call = format!("{core_type_path}::{}({call_args})", method.name);
        let core_call = if method.is_async {
            crate::codegen::handle_locks::locked_await(&call, &method.params, mutex_types, None).map_or_else(
                || blocking(&call),
                |locked| format!("WORKER_RUNTIME.block_on(async move {{ {locked} }})?"),
            )
        } else {
            route(
                crate::codegen::handle_locks::locked_call(call, &method.params, mutex_types, None),
                &borrowed(false, &method.params, opaque_types),
            )
        };
        let is_enum_return =
            matches!(&method.return_type, TypeRef::Named(n) if mapper.debug_enum_names.contains(n.as_str()));
        if method.error_type.is_some() {
            if is_enum_return {
                format!("{core_call}.map(|val| AlefVariantName::alef_variant_name(&val)).map_err(alef_php_err)")
            } else {
                let wrap = php_wrap_return(
                    &apply_return_newtype_unwrap("val", &method.return_newtype_wrapper),
                    &method.return_type,
                    &typ.name,
                    opaque_types,
                    typ.is_opaque,
                    method.returns_ref,
                    method.returns_cow,
                    mutex_types,
                    json_string_enum_names,
                    string_enum_names,
                );
                if wrap == "val" {
                    format!("{core_call}.map_err(alef_php_err)")
                } else {
                    format!("{core_call}.map(|val| {wrap}).map_err(alef_php_err)")
                }
            }
        } else if is_enum_return {
            format!("AlefVariantName::alef_variant_name(&{core_call})")
        } else {
            php_wrap_return(
                &apply_return_newtype_unwrap(&core_call, &method.return_newtype_wrapper),
                &method.return_type,
                &typ.name,
                opaque_types,
                typ.is_opaque,
                method.returns_ref,
                method.returns_cow,
                mutex_types,
                json_string_enum_names,
                string_enum_names,
            )
        }
    } else {
        warn_omitted(
            &typ.name,
            &method.name,
            "its parameters or return type cannot be converted",
        );
        return String::new();
    };
    let body = format!("{let_bindings}{body}");
    let body = if json_wrap { wrap_body_in_ok(&body) } else { body };
    let body = if method.is_async {
        route_blocking(body, &borrowed(false, &method.params, opaque_types))
    } else {
        body
    };
    let checks = busy_checks(None, &method.params, mutex_types);
    let (body, return_annotation) = refuse_busy(body, return_annotation, checks);
    let (body, return_annotation) = guard_panics(
        body,
        return_annotation,
        &method.params,
        opaque_types,
        &mapper.enum_names,
        mapper.returns_checked(&method.return_type),
    );

    let mut out = String::new();
    doc_emission::emit_rustdoc(&mut out, &method.doc, "    ");
    let trait_allow = if generators::is_trait_method_name(&method.name) {
        "#[allow(clippy::should_implement_trait)]\n"
    } else {
        ""
    };
    let ret_sig = return_type_sig(&return_annotation);
    let php_name = method.name.to_lower_camel_case();
    out.push_str("    ");
    out.push_str(trait_allow);
    if params.is_empty() {
        out.push_str(&crate::backends::php::template_env::render(
            "php_static_method_definition_no_params.jinja",
            crate::alef_context! {
                name => &method.name,
                php_name => &php_name,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    } else {
        out.push_str(&crate::backends::php::template_env::render(
            "php_static_method_definition_with_params.jinja",
            crate::alef_context! {
                name => &method.name,
                php_name => &php_name,
                params => &params,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    }
    out
}

/// Generate a free function binding as a static method body (no `#[php_function]` attribute).
/// Used when functions are placed inside a `#[php_impl]` facade class.
pub(crate) fn gen_function_as_static_method(
    func: &FunctionDef,
    mapper: &PhpMapper,
    type_sets: PhpParamTypeSets<'_>,
    target: PhpFunctionTarget<'_>,
    bridges: &[TraitBridgeConfig],
    has_serde: bool,
    mutex_types: &AHashSet<String>,
) -> String {
    let body = gen_function_body(
        func,
        &type_sets,
        target,
        &PhpEnumReturnSets {
            string_enum_names: &mapper.enum_names,
            json_string_enum_names: &mapper.json_string_enum_names,
            debug_enum_names: &mapper.debug_enum_names,
        },
        bridges,
        has_serde,
        mutex_types,
    );
    let bridge_names = bridge_param_names(bridges);
    let visible_params: Vec<_> = func
        .params
        .iter()
        .filter(|p| !bridge_names.contains(p.name.as_str()))
        .cloned()
        .collect();
    let visible_params = promote_default_params(&visible_params, type_sets.default, type_sets.opaque);
    let params = gen_php_function_params(&visible_params, mapper, type_sets.opaque, &AHashSet::new());
    // Mirrors the `writeback_param` gating in `gen_function_body`: a `&mut T` DTO parameter on a
    // unit-returning sync function makes the binding return the updated `T`. ~keep
    let writeback_return_type = if !func.is_async {
        crate::codegen::mut_writeback::effective_return_type(&func.params, &func.return_type, type_sets.opaque)
    } else {
        None
    };
    let return_type = mapper.return_type(writeback_return_type.as_ref().unwrap_or(&func.return_type));
    let has_fallible_param = func
        .params
        .iter()
        .any(|p| param_conversion_is_fallible(p, type_sets.opaque, type_sets.enums));
    let mut return_annotation = mapper.wrap_return(&return_type, func.error_type.is_some() || has_fallible_param);
    if is_php_bytes_return(&func.return_type) {
        return_annotation = override_bytes_return_type(&return_annotation);
    }

    let promoted = promote_default_params(&func.params, type_sets.default, type_sets.opaque);
    let checks = busy_checks(None, &promoted, mutex_types);
    let (body, return_annotation) = refuse_busy(body, return_annotation, checks);
    let (body, return_annotation) = guard_panics(
        body,
        return_annotation,
        &visible_params,
        type_sets.opaque,
        type_sets.enums,
        mapper.returns_checked(&func.return_type),
    );

    let mut out = String::new();
    doc_emission::emit_rustdoc(&mut out, &func.doc, "    ");
    let ret_sig = return_type_sig(&return_annotation);
    let php_name = func.name.to_lower_camel_case();
    if params.is_empty() {
        out.push_str(&crate::backends::php::template_env::render(
            "php_static_method_definition_no_params.jinja",
            crate::alef_context! {
                name => &func.name,
                php_name => &php_name,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    } else {
        out.push_str(&crate::backends::php::template_env::render(
            "php_static_method_definition_with_params.jinja",
            crate::alef_context! {
                name => &func.name,
                php_name => &php_name,
                params => &params,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    }
    out
}

/// Shared body generation for sync free functions.
fn gen_function_body(
    func: &FunctionDef,
    type_sets: &PhpParamTypeSets<'_>,
    target: PhpFunctionTarget<'_>,
    enum_returns: &PhpEnumReturnSets<'_>,
    bridges: &[TraitBridgeConfig],
    has_serde: bool,
    mutex_types: &AHashSet<String>,
) -> String {
    let PhpFunctionTarget {
        core_import,
        error_converter,
    } = target;
    let bridge_names = bridge_param_names(bridges);
    let can_delegate = shared::can_auto_delegate_function(func, type_sets.opaque);
    let force_ok = func.error_type.is_none()
        && func
            .params
            .iter()
            .any(|p| param_conversion_is_fallible(p, type_sets.opaque, type_sets.enums));
    // A `&mut T` DTO parameter on a unit-returning sync function cannot write back through the
    // mutated intermediate (the PHP object handed to the binding is a `&T` reference, converted
    // to an owned clone), so the binding returns the updated `T` instead. Scoped to sync
    // functions; `generate_bindings` calls `reject_unsupported_writeback` before this runs, so
    // any shape this module cannot express has already been rejected. ~keep
    let writeback_param = if !func.is_async {
        crate::codegen::mut_writeback::writeback_param(&func.params, &func.return_type, type_sets.opaque)
    } else {
        None
    };
    let writeback_var = writeback_param.map(|p| format!("{}_core", p.name));
    if can_delegate {
        let promoted_params = promote_default_params(&func.params, type_sets.default, type_sets.opaque);
        let promoted_names = promoted_default_param_names(&func.params, type_sets.default, type_sets.opaque);
        let let_bindings = gen_php_named_let_bindings(
            &promoted_params,
            type_sets.opaque,
            type_sets.enums,
            core_import,
            type_sets.type_paths,
        );
        let raw_call_args =
            gen_php_call_args_with_let_bindings(&promoted_params, type_sets.opaque, type_sets.enums, mutex_types);
        let raw_call_args = apply_default_param_substitutions(&raw_call_args, &promoted_params, &promoted_names);
        let call_args = apply_bridge_none_substitutions(&raw_call_args, func, &bridge_names);
        let core_fn_path = {
            let path = func.rust_path.replace('-', "_");
            if path.starts_with(core_import) {
                path
            } else {
                format!("{core_import}::{}", func.name)
            }
        };
        let core_call = crate::codegen::handle_locks::locked_call(
            format!("{core_fn_path}({call_args})"),
            &func.params,
            mutex_types,
            None,
        );
        let core_call = route(core_call, &borrowed(false, &func.params, type_sets.opaque));
        let is_enum_return =
            matches!(&func.return_type, TypeRef::Named(n) if enum_returns.debug_enum_names.contains(n.as_str()));
        // Note: `can_delegate` (this branch's guard) is never true when `writeback_var` is
        // `Some` -- `writeback_param` only selects `is_ref && is_mut` Named DTO params, and any
        // `is_ref` Named DTO param already makes `can_auto_delegate_function` return false (see
        // `shared::is_named_ref_param`). The write-back rewrite for PHP free functions lives in
        // `gen_function_body`'s final (non-`can_delegate`) branch below, which is what PHP's
        // by-reference `&Record`-style params actually take. ~keep
        if func.error_type.is_some() {
            if is_enum_return {
                crate::backends::php::template_env::render(
                    "php_result_debug_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &let_bindings,
                        core_call => &core_call,
                        error_converter => error_converter,
                    },
                )
            } else {
                let wrap = php_wrap_return(
                    &apply_return_newtype_unwrap("result", &func.return_newtype_wrapper),
                    &func.return_type,
                    "",
                    type_sets.opaque,
                    false,
                    func.returns_ref,
                    false,
                    mutex_types,
                    enum_returns.json_string_enum_names,
                    enum_returns.string_enum_names,
                );
                crate::backends::php::template_env::render(
                    "php_result_wrapped_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &let_bindings,
                        core_call => &core_call,
                        error_converter => error_converter,
                        wrap => &wrap,
                    },
                )
            }
        } else if is_enum_return {
            crate::backends::php::template_env::render(
                "php_debug_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    core_call => &core_call,
                        error_converter => error_converter,
                },
            )
        } else {
            let wrapped_call = php_wrap_return(
                &apply_return_newtype_unwrap(&core_call, &func.return_newtype_wrapper),
                &func.return_type,
                "",
                type_sets.opaque,
                false,
                func.returns_ref,
                false,
                mutex_types,
                enum_returns.json_string_enum_names,
                enum_returns.string_enum_names,
            );
            let body_template = if force_ok {
                "php_ok_wrapped_body_with_let_bindings.jinja"
            } else {
                "php_wrapped_body_with_let_bindings.jinja"
            };
            crate::backends::php::template_env::render(
                body_template,
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    wrapped_call => &wrapped_call,
                },
            )
        }
    } else if func.sanitized
        && !has_sanitized_recoverable(&func.params)
        && !(has_serde && func.error_type.is_some() && has_ref_named_params(&func.params, type_sets.opaque))
    {
        gen_stub_return(&func.return_type, func.error_type.is_some(), &func.name)
    } else {
        let promoted_params = promote_default_params(&func.params, type_sets.default, type_sets.opaque);
        let promoted_names = promoted_default_param_names(&func.params, type_sets.default, type_sets.opaque);
        let needs_serde = func.error_type.is_some()
            && (has_ref_named_params(&func.params, type_sets.opaque) || has_sanitized_recoverable(&func.params));
        let let_bindings = if has_serde && needs_serde {
            gen_php_serde_let_bindings(
                &promoted_params,
                type_sets.opaque,
                type_sets.enums,
                core_import,
                type_sets.type_paths,
            )
        } else {
            gen_php_named_let_bindings(
                &promoted_params,
                type_sets.opaque,
                type_sets.enums,
                core_import,
                type_sets.type_paths,
            )
        };
        let raw_call_args =
            gen_php_call_args_with_let_bindings(&promoted_params, type_sets.opaque, type_sets.enums, mutex_types);
        let raw_call_args = apply_default_param_substitutions(&raw_call_args, &promoted_params, &promoted_names);
        let call_args = apply_bridge_none_substitutions(&raw_call_args, func, &bridge_names);
        let core_fn_path = {
            let path = func.rust_path.replace('-', "_");
            if path.starts_with(core_import) {
                path
            } else {
                format!("{core_import}::{}", func.name)
            }
        };
        let core_call = crate::codegen::handle_locks::locked_call(
            format!("{core_fn_path}({call_args})"),
            &func.params,
            mutex_types,
            None,
        );
        let core_call = route(core_call, &borrowed(false, &func.params, type_sets.opaque));
        if let Some(var) = &writeback_var {
            // The core call mutates `{var}` and returns `()`; the binding hands back the
            // mutated intermediate instead of the (discarded) unit value. This is the branch
            // PHP's free functions actually take for a `&mut T` DTO param: `can_delegate`
            // (above) is always false for a by-reference Named DTO param, so `writeback_var`
            // is only ever consulted here. ~keep
            let wrap_expr = format!("{var}.into()");
            if func.error_type.is_some() {
                crate::backends::php::template_env::render(
                    "php_result_wrapped_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &let_bindings,
                        core_call => &core_call,
                        error_converter => error_converter,
                        wrap => &wrap_expr,
                    },
                )
            } else {
                let wrapped_call = format!("{core_call};\n    {wrap_expr}");
                crate::backends::php::template_env::render(
                    "php_wrapped_body_with_let_bindings.jinja",
                    crate::alef_context! {
                        let_bindings => &let_bindings,
                        wrapped_call => &wrapped_call,
                    },
                )
            }
        } else if func.error_type.is_some() {
            let wrap = php_wrap_return(
                &apply_return_newtype_unwrap("result", &func.return_newtype_wrapper),
                &func.return_type,
                "",
                type_sets.opaque,
                false,
                func.returns_ref,
                false,
                mutex_types,
                enum_returns.json_string_enum_names,
                enum_returns.string_enum_names,
            );
            crate::backends::php::template_env::render(
                "php_result_wrapped_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    core_call => &core_call,
                        error_converter => error_converter,
                    wrap => &wrap,
                },
            )
        } else {
            let wrapped_call = php_wrap_return(
                &apply_return_newtype_unwrap(&core_call, &func.return_newtype_wrapper),
                &func.return_type,
                "",
                type_sets.opaque,
                false,
                func.returns_ref,
                false,
                mutex_types,
                enum_returns.json_string_enum_names,
                enum_returns.string_enum_names,
            );
            let body_template = if force_ok {
                "php_ok_wrapped_body_with_let_bindings.jinja"
            } else {
                "php_wrapped_body_with_let_bindings.jinja"
            };
            crate::backends::php::template_env::render(
                body_template,
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    wrapped_call => &wrapped_call,
                },
            )
        }
    }
}
