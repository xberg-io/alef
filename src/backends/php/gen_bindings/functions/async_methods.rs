use crate::adapters::AdapterBodies;
use crate::backends::php::gen_bindings::callbacks::{borrowed, busy_checks, pin, refuse_busy, route_blocking};
use crate::backends::php::type_map::PhpMapper;
use crate::codegen::doc_emission;
use crate::codegen::generators;
use crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap;
use crate::codegen::shared;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeRef};
use ahash::AHashSet;
use heck::ToLowerCamelCase;

use super::super::helpers::{
    gen_php_call_args, gen_php_call_args_with_let_bindings, gen_php_function_params, gen_php_named_let_bindings,
    guard_panics, has_json_param, param_conversion_is_fallible, php_wrap_return, warn_omitted,
};
use super::params::{
    PhpEnumReturnSets, PhpFunctionTarget, PhpParamTypeSets, apply_bridge_none_substitutions,
    apply_default_param_substitutions, bridge_param_names, gen_php_serde_let_bindings, has_ref_named_params,
    has_sanitized_recoverable, is_php_bytes_return, override_bytes_return_type, promote_default_params,
    promoted_default_param_names, return_type_sig,
};
use super::stubs::gen_stub_return;

/// Generate an async free function binding as a static method body (no `#[php_function]` attribute).
/// Used when functions are placed inside a `#[php_impl]` facade class.
pub(crate) fn gen_async_function_as_static_method(
    func: &FunctionDef,
    mapper: &PhpMapper,
    type_sets: PhpParamTypeSets<'_>,
    target: PhpFunctionTarget<'_>,
    bridges: &[TraitBridgeConfig],
    mutex_types: &AHashSet<String>,
) -> String {
    let enum_returns = PhpEnumReturnSets {
        string_enum_names: &mapper.enum_names,
        json_string_enum_names: &mapper.json_string_enum_names,
        debug_enum_names: &mapper.debug_enum_names,
    };
    let body = gen_async_function_body(
        func,
        &type_sets,
        target,
        &mapper.debug_enum_names,
        bridges,
        mutex_types,
        &enum_returns,
    );
    let body = route_blocking(body, &borrowed(false, &func.params, type_sets.opaque));
    let bridge_names = bridge_param_names(bridges);
    let visible_params: Vec<_> = func
        .params
        .iter()
        .filter(|p| !bridge_names.contains(p.name.as_str()))
        .cloned()
        .collect();
    let visible_params = promote_default_params(&visible_params, type_sets.default, type_sets.opaque);
    let params = gen_php_function_params(&visible_params, mapper, type_sets.opaque, &AHashSet::new());
    let return_type = mapper.return_type(&func.return_type);
    let json_wrap = func.error_type.is_none() && has_fallible_param(func, &type_sets);
    let mut return_annotation = mapper.wrap_return(&return_type, func.error_type.is_some() || json_wrap);
    if is_php_bytes_return(&func.return_type) {
        return_annotation = override_bytes_return_type(&return_annotation);
    }

    let (body, return_annotation) = fallible_on_runtime(body, return_annotation);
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
            "php_async_static_method_definition_no_params.jinja",
            crate::alef_context! {
                name => &func.name,
                php_name => &php_name,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    } else {
        out.push_str(&crate::backends::php::template_env::render(
            "php_async_static_method_definition_with_params.jinja",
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

/// An adapter body with no blocking call to route still has to finish as a routed call does.
fn finish_adapter(body: String, is_adapter: bool, return_annotation: &str) -> String {
    if is_adapter && !body.contains("alef_call!") {
        pin(body, return_annotation)
    } else {
        body
    }
}

/// Starting the shared runtime can fail, so a body that blocks on it throws even when the core call
/// cannot fail.
fn fallible_on_runtime(body: String, annotation: String) -> (String, String) {
    if annotation.starts_with("PhpResult<") || !body.contains("WORKER_RUNTIME.block_on(") {
        return (body, annotation);
    }
    (
        format!("Ok({{\n        {body}\n    }})"),
        format!("PhpResult<{annotation}>"),
    )
}

/// Whether decoding an argument of `func` can fail, so that an infallible function returns a result.
fn has_fallible_param(func: &FunctionDef, type_sets: &PhpParamTypeSets<'_>) -> bool {
    func.params
        .iter()
        .any(|p| param_conversion_is_fallible(p, type_sets.opaque, type_sets.enums))
}

/// `core_call` with the handles it borrows locked inside the future.
fn held(
    core_call: String,
    params: &[ParamDef],
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
) -> String {
    crate::codegen::handle_locks::locked_await(&core_call, params, mutex_types, receiver)
        .map_or(core_call, |locked| format!("async move {{ {locked} }}"))
}

/// Shared body generation for async free functions (block_on variant).
fn gen_async_function_body(
    func: &FunctionDef,
    type_sets: &PhpParamTypeSets<'_>,
    target: PhpFunctionTarget<'_>,
    enum_names: &AHashSet<String>,
    bridges: &[TraitBridgeConfig],
    mutex_types: &AHashSet<String>,
    enum_returns: &PhpEnumReturnSets<'_>,
) -> String {
    let PhpFunctionTarget {
        core_import,
        error_converter,
    } = target;
    let bridge_names = bridge_param_names(bridges);
    let can_delegate = shared::can_auto_delegate_function(func, type_sets.opaque);
    let needs_serde = func.error_type.is_some()
        && (has_ref_named_params(&func.params, type_sets.opaque) || has_sanitized_recoverable(&func.params));
    // As in the sync form, a borrowed struct or slice is lent from its `_core` binding. ~keep
    let lends = !func.sanitized
        && crate::codegen::str_slices::params_lend_by_borrow(&func.params, type_sets.opaque)
        && shared::is_delegatable_return(&func.return_type);
    if can_delegate || lends || needs_serde {
        let promoted_params = promote_default_params(&func.params, type_sets.default, type_sets.opaque);
        let promoted_names = promoted_default_param_names(&func.params, type_sets.default, type_sets.opaque);
        let let_bindings = if needs_serde && !can_delegate {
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
        let core_call = format!("{core_fn_path}({call_args})");
        let core_call = held(core_call, &func.params, mutex_types, None);
        let is_enum_return = matches!(&func.return_type, TypeRef::Named(n) if enum_names.contains(n.as_str()));
        let result_wrap = if is_enum_return {
            "AlefVariantName::alef_variant_name(&result)".to_string()
        } else {
            php_wrap_return(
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
            )
        };
        if func.error_type.is_some() {
            crate::backends::php::template_env::render(
                "php_async_result_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    core_call => &core_call,
                        error_converter => error_converter,
                    result_wrap => &result_wrap,
                },
            )
        } else {
            crate::backends::php::template_env::render(
                "php_async_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    core_call => &core_call,
                        error_converter => error_converter,
                    result_wrap => &result_wrap,
                    fallible => func.error_type.is_none() && has_fallible_param(func, type_sets),
                },
            )
        }
    } else {
        gen_stub_return(&func.return_type, func.error_type.is_some(), &func.name)
    }
}

/// Generate an async instance method binding for PHP (block on runtime).
#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_async_instance_method(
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
    let is_ref_mut = matches!(method.receiver, Some(ReceiverKind::RefMut));

    let body = if let Some(body) = adapter_bodies.get(&adapter_key) {
        body.clone()
    } else if can_delegate && is_opaque && !method.params.iter().any(generators::is_named_list) {
        let call_args = gen_php_call_args(&method.params, opaque_types, &mapper.enum_names);
        let inner_clone = "let inner = self.inner.clone();\n    ";
        let needs_lock = mutex_types.contains(type_name);
        let inner_name = if needs_lock {
            "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)"
        } else {
            "inner"
        };
        let core_call = if needs_lock {
            format!("{inner_name}.{}({})", method.name, call_args)
        } else {
            format!("inner.{}({})", method.name, call_args)
        };
        let receiver = needs_lock.then_some((type_name, is_ref_mut));
        let core_call = held(core_call, &method.params, mutex_types, receiver);
        let result_wrap = php_wrap_return(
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
        if method.error_type.is_some() {
            crate::backends::php::template_env::render(
                "php_async_result_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => inner_clone,
                    core_call => &core_call,
                    result_wrap => &result_wrap,
                },
            )
        } else {
            crate::backends::php::template_env::render(
                "php_async_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => inner_clone,
                    core_call => &core_call,
                    result_wrap => &result_wrap,
                    fallible => json_wrap,
                },
            )
        }
    } else if is_opaque {
        let named_let_bindings =
            gen_php_named_let_bindings(&method.params, opaque_types, enum_names, core_import, None);
        let call_args = gen_php_call_args_with_let_bindings(&method.params, opaque_types, enum_names, mutex_types);
        let needs_lock = mutex_types.contains(type_name);
        let (let_bindings, core_call) = if needs_lock {
            let core_call = format!(
                "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{}({})",
                method.name, call_args
            );
            (named_let_bindings, core_call)
        } else {
            let inner_prefix = "let inner = self.inner.clone();\n    ".to_string();
            let let_bindings = format!("{inner_prefix}{named_let_bindings}");
            let core_call = format!("inner.{}({})", method.name, call_args);
            (let_bindings, core_call)
        };
        let receiver = needs_lock.then_some((type_name, is_ref_mut));
        let core_call = held(core_call, &method.params, mutex_types, receiver);
        let result_wrap = php_wrap_return(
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
        if method.error_type.is_some() {
            crate::backends::php::template_env::render(
                "php_async_result_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    core_call => &core_call,
                    result_wrap => &result_wrap,
                },
            )
        } else {
            crate::backends::php::template_env::render(
                "php_async_body_with_let_bindings.jinja",
                crate::alef_context! {
                    let_bindings => &let_bindings,
                    core_call => &core_call,
                    result_wrap => &result_wrap,
                    fallible => json_wrap,
                },
            )
        }
    } else {
        warn_omitted(
            type_name,
            &method.name,
            "its parameters or return type cannot be delegated",
        );
        return String::new();
    };

    let body = route_blocking(body, &borrowed(true, &method.params, opaque_types));
    let body = finish_adapter(body, adapter_bodies.contains_key(&adapter_key), &return_annotation);

    let same_object = if is_ref_mut && is_opaque {
        crate::codegen::handle_locks::same_object_checks(
            &method.params,
            mutex_types,
            type_name,
            "&self.inner",
            |message| format!("ext_php_rs::exception::PhpException::from_message(\"{message}\".to_string())"),
        )
    } else {
        String::new()
    };
    let (body, return_annotation) = if same_object.is_empty() {
        (body, return_annotation)
    } else if return_annotation.starts_with("PhpResult<") {
        (format!("{same_object}{body}"), return_annotation)
    } else {
        (
            format!("{same_object}Ok({{\n        {body}\n    }})"),
            mapper.wrap_return(&return_type, true),
        )
    };

    let (body, return_annotation) = fallible_on_runtime(body, return_annotation);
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
    doc_emission::emit_rustdoc(&mut out, &method.doc, "    ");
    let ret_sig = return_type_sig(&return_annotation);
    out.push_str("    ");
    if params.is_empty() {
        out.push_str(&crate::backends::php::template_env::render(
            "php_async_instance_method_definition_no_params.jinja",
            crate::alef_context! {
                name => &method.name,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    } else {
        out.push_str(&crate::backends::php::template_env::render(
            "php_async_instance_method_definition_with_params.jinja",
            crate::alef_context! {
                name => &method.name,
                params => &params,
                ret_sig => &ret_sig,
                body => &body,
            },
        ));
    }
    out
}

/// Generate an async static method binding for PHP (block on runtime).
pub(crate) fn gen_async_static_method(type_name: &str, method: &MethodDef) -> String {
    warn_omitted(type_name, &method.name, "async static methods are not supported");
    String::new()
}
