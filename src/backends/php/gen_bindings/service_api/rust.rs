use super::helpers::{build_ctor_call, render};
use super::type_mapping::{find_contract, typeref_to_rust_type};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{
    ApiSurface, EntrypointDef, HandlerContractDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, RegistrationDef,
    ServiceDef, TypeRef,
};
use heck::{ToSnakeCase, ToUpperCamelCase};

/// The `#[php_function]` name of one service entrypoint.
fn entrypoint_function_name(service: &ServiceDef, ep: &EntrypointDef) -> String {
    format!("{}_{}", service.name.to_snake_case(), ep.method)
}

/// Generate the Rust ext-php-rs glue module (`service.rs`).
///
/// For each service this emits:
/// - A `Php{ContractName}Bridge` struct that names a PHP callable in a thread-local registry and
///   `impl`s the handler contract trait.
/// - A `#[php_function]` `{snake_service}_{entrypoint}` that accepts the collected registrations list
///   and any entrypoint params, builds the native service, and drives it on the calling thread.
pub(in crate::backends::php::gen_bindings) fn gen_service_rs(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let allow_service_handler_callbacks = config
        .php
        .as_ref()
        .is_some_and(|php| php.allow_service_handler_callbacks);
    if !allow_service_handler_callbacks && api.services.iter().any(|service| !service.registrations.is_empty()) {
        return crate::backends::php::trait_bridge::disabled_code();
    }

    let core_import = config.core_import_name();
    let _routing = crate::backends::php::gen_bindings::callbacks::Routing::of(api, config);
    let mut out = render("php_service_rust_header.jinja", crate::alef_context! {});

    let mut names: Vec<&str> = api
        .services
        .iter()
        .flat_map(|s| s.registrations.iter())
        .map(|r| r.callback_contract.as_str())
        .collect();
    names.sort_unstable();
    names.dedup();
    for contract in names.iter().filter_map(|n| find_contract(api, n)) {
        gen_handler_bridge(&mut out, contract, &core_import);
    }

    for service in &api.services {
        for ep in &service.entrypoints {
            gen_run_php_function(&mut out, service, ep, api, &core_import);
        }
    }

    let names: Vec<String> = api
        .services
        .iter()
        .flat_map(|service| {
            service
                .entrypoints
                .iter()
                .map(move |ep| entrypoint_function_name(service, ep))
        })
        .collect();
    out.push_str(&render(
        "php_service_register.jinja",
        crate::alef_context! { names => names },
    ));
    out
}

/// Emit the `Php{ContractName}Bridge` struct + trait impl.
fn gen_handler_bridge(out: &mut String, contract: &HandlerContractDef, core_import: &str) {
    let trait_name = &contract.trait_name;
    let bridge_name = format!("Php{}Bridge", trait_name.to_upper_camel_case());
    let dispatch_name = &contract.dispatch.name;

    let wire_path = |name: Option<&str>| match name {
        None | Some("Value" | "serde_json::Value") => "serde_json::Value".to_string(),
        Some(path) if path.contains("::") => path.split("::").last().unwrap_or(path).to_string(),
        Some(name) => format!("{core_import}::{name}"),
    };
    let req_path = wire_path(contract.wire_request_type.as_deref());
    let resp_path = wire_path(contract.wire_response_type.as_deref());

    let extra_param: String = contract
        .dispatch_extra_params
        .iter()
        .map(|p| format!(", {p}"))
        .collect();
    let wire_name = contract.wire_param_name.as_deref().unwrap_or("request");

    let box_err = "Box<dyn std::error::Error + Send + Sync>";
    let wire_output = format!("Result<{resp_path}, {box_err}>");
    let output_type = contract
        .dispatch_return_type
        .clone()
        .unwrap_or_else(|| wire_output.clone());
    let tail = match &contract.response_adapter {
        Some(adapter) => format!("{adapter}(outcome)"),
        None => "outcome".to_string(),
    };

    out.push_str(&render(
        "php_service_handler_bridge.jinja",
        crate::alef_context! {
            trait_name => trait_name,
            bridge_name => &bridge_name,
            core_import => core_import,
            dispatch_name => dispatch_name,
            extra_param => &extra_param,
            wire_name => wire_name,
            req_path => &req_path,
            output_type => &output_type,
            wire_output => &wire_output,
            box_err => box_err,
            resp_path => &resp_path,
            tail => &tail,
        },
    ));
}

/// How a parameter of type `ty` is read from the `&Zval` expression `zval`, as an owned core value.
fn zval_conversion(ty: &TypeRef, zval: &str, name: &str, api: &ApiSurface, core_import: &str) -> String {
    let invalid = format!("ok_or_else(|| PhpException::from_message(\"invalid value for `{name}`\".into()))?");
    let read = |rust_type: &str| format!("<{rust_type} as FromZval>::from_zval({zval}).{invalid}");
    match ty {
        TypeRef::Named(n) => match api.types.iter().find(|t| t.name == *n) {
            Some(typ) => {
                let object = read(&format!("&ZendClassObject<crate::{n}>"));
                let borrow = format!("{object}.try_borrow().map_err(|e| PhpException::from_message(e.to_string()))?");
                if !typ.is_opaque {
                    format!("{core_import}::{n}::from((*{borrow}).clone())")
                } else if crate::codegen::generators::structs::type_needs_mutex(typ) {
                    clone_locked(&borrow)
                } else {
                    format!("{borrow}.inner.as_ref().clone()")
                }
            }
            None => format!(
                "serde_json::from_value::<{core_import}::{n}>(serde_json::Value::String({}))\
                 .map_err(|e| PhpException::from_message(e.to_string()))?",
                read("String")
            ),
        },
        TypeRef::Bytes => format!("{zval}.zend_str().{invalid}.as_bytes().to_vec()"),
        TypeRef::Path => format!("std::path::PathBuf::from({})", read("String")),
        TypeRef::Duration => format!("std::time::Duration::from_secs_f64({})", read("f64")),
        TypeRef::Json => format!(
            "serde_json::from_str::<serde_json::Value>(&{})\
             .map_err(|e| PhpException::from_message(e.to_string()))?",
            read("String")
        ),
        TypeRef::Primitive(PrimitiveType::Usize) => read("usize"),
        TypeRef::Optional(inner) => format!(
            "if {zval}.is_null() {{ None }} else {{ Some({}) }}",
            zval_conversion(inner, zval, name, api, core_import)
        ),
        other => read(&typeref_to_rust_type(other, core_import)),
    }
}

/// Clone what the mutex-held handle `borrow` guards. Where callbacks run, a service call made
/// from one must not wait for a lock that the call running the callback holds.
fn clone_locked(borrow: &str) -> String {
    const LOCK: &str = "lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()";
    if !crate::backends::php::gen_bindings::callbacks::routed() {
        return format!("{borrow}.inner.{LOCK}");
    }
    format!(
        "{{\n            let held = {borrow};\n            \
         crate::callbacks::reject_busy(Some(&*held.inner))?;\n            \
         let value = held.inner.{LOCK};\n            value\n        }}"
    )
}

/// The `#[php_function]` signature type of an entrypoint parameter.
fn signature_type(param: &ParamDef, core_import: &str) -> String {
    match &param.ty {
        TypeRef::Named(_) => "&Zval".to_owned(),
        other => typeref_to_rust_type(other, core_import),
    }
}

/// The values one `match method_name` arm needs to register a handler on the owner.
fn registration_context(reg: &RegistrationDef, api: &ApiSurface, core_import: &str) -> Option<minijinja::Value> {
    let contract = find_contract(api, &reg.callback_contract)?;
    let params: Vec<minijinja::Value> = reg
        .metadata_params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let value = zval_conversion(&param.ty, "value", &param.name, api, core_import);
            crate::alef_context! { name => &param.name, index => index, value => value }
        })
        .collect();
    let args: String = reg.metadata_params.iter().map(|p| format!("{}, ", p.name)).collect();
    Some(crate::alef_context! {
        method => &reg.method,
        bridge_name => format!("Php{}Bridge", contract.trait_name.to_upper_camel_case()),
        trait_path => format!("{core_import}::{}", contract.trait_name),
        params => params,
        args => args,
        fallible => reg.error_type.is_some(),
    })
}

/// Whether the owned value of `ty` derefs to the type the core borrows, such as `String` to `str`.
fn derefs(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Optional(inner) => derefs(inner),
        TypeRef::String | TypeRef::Bytes | TypeRef::Path | TypeRef::Vec(_) => true,
        _ => false,
    }
}

/// The values one `match method_name` arm needs to apply a configurator to the owner.
fn configurator_context(method: &MethodDef, api: &ApiSurface, core_import: &str) -> minijinja::Value {
    let params: Vec<minijinja::Value> = method
        .params
        .iter()
        .enumerate()
        .map(|(index, param)| {
            let ty = match &param.ty {
                ty if param.optional && !matches!(ty, TypeRef::Optional(_)) => TypeRef::Optional(Box::new(ty.clone())),
                ty => ty.clone(),
            };
            let value = zval_conversion(&ty, "value", &param.name, api, core_import);
            crate::alef_context! { name => &param.name, index => index, value => value }
        })
        .collect();
    let args = method
        .params
        .iter()
        .map(|param| match (param.is_ref, param.optional) {
            (false, _) => param.name.clone(),
            (true, false) => format!("&{}", param.name),
            (true, true) if derefs(&param.ty) => format!("{}.as_deref()", param.name),
            (true, true) => format!("{}.as_ref()", param.name),
        })
        .collect::<Vec<_>>()
        .join(", ");
    crate::alef_context! {
        method => &method.name,
        params => params,
        args => args,
        owned => matches!(method.receiver, Some(ReceiverKind::Owned)),
        fallible => method.error_type.is_some(),
    }
}

/// Emit the `#[php_function]` entry point for one service × entrypoint.
fn gen_run_php_function(
    out: &mut String,
    service: &ServiceDef,
    ep: &EntrypointDef,
    api: &ApiSurface,
    core_import: &str,
) {
    let param_sig: String = ep
        .params
        .iter()
        .map(|p| format!(", {}: {}", p.name, signature_type(p, core_import)))
        .collect();
    let conversions: Vec<minijinja::Value> = ep
        .params
        .iter()
        .filter(|p| matches!(p.ty, TypeRef::Named(_)))
        .map(|p| {
            let value = zval_conversion(&p.ty, &p.name, &p.name, api, core_import);
            crate::alef_context! { name => &p.name, value => value }
        })
        .collect();
    let registrations: Vec<minijinja::Value> = service
        .registrations
        .iter()
        .filter_map(|reg| registration_context(reg, api, core_import))
        .collect();
    let configurators: Vec<minijinja::Value> = service
        .configurators
        .iter()
        .map(|method| configurator_context(method, api, core_import))
        .collect();
    let args = ep.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");

    out.push_str(&render(
        "php_service_rust_function.jinja",
        crate::alef_context! {
            owner_path => &service.rust_path,
            ep_method => &ep.method,
            fn_name => entrypoint_function_name(service, ep),
            param_sig => &param_sig,
            conversions => conversions,
            ctor_call => build_ctor_call(service, &service.rust_path, core_import),
            registrations => registrations,
            configurators => configurators,
            args => args,
            is_async => ep.is_async,
            fallible => ep.error_type.is_some(),
            callbacks => crate::backends::php::gen_bindings::callbacks::routed(),
        },
    ));
}
