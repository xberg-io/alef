use crate::codegen::naming::node_type_name;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, HandlerContractDef, MethodDef, ReceiverKind, ServiceDef, TypeRef};
use std::collections::HashSet;

pub(super) fn typescript_type_annotation(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String | TypeRef::Char => "string".to_owned(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "boolean".to_owned(),
                PrimitiveType::F32 | PrimitiveType::F64 => "number".to_owned(),
                _ => "number".to_owned(),
            }
        }
        TypeRef::Bytes => "Buffer".to_owned(),
        TypeRef::Optional(inner) => format!("{} | undefined", typescript_type_annotation(inner)),
        TypeRef::Vec(inner) => format!("{}[]", typescript_type_annotation(inner)),
        TypeRef::Map(k, v) => format!(
            "Record<{}, {}>",
            typescript_type_annotation(k),
            typescript_type_annotation(v)
        ),
        TypeRef::Unit => "void".to_owned(),
        TypeRef::Named(n) => node_type_name(n).to_owned(),
        TypeRef::Json => "any".to_owned(),
        TypeRef::Path => "string".to_owned(),
        TypeRef::Duration => "number".to_owned(),
    }
}

/// Find the `HandlerContractDef` by trait name in the surface.
pub(super) fn find_contract<'a>(api: &'a ApiSurface, trait_name: &str) -> Option<&'a HandlerContractDef> {
    api.handler_contracts.iter().find(|c| c.trait_name == trait_name)
}

/// Whether a configurator's TypeScript wrapper forwards its argument straight
/// through to the native app instance (`this._app.config(JSON.stringify(...))`,
/// see `service_ts_configurator_config_forward.jinja`) rather than only storing
/// it as a private field on the JS-side wrapper.
///
/// Shared between the TypeScript emitter and the native `#[napi]` glue emitter
/// so the two sides can never drift out of sync: whichever configurators the TS
/// side calls into native for are exactly the ones that must get a matching
/// native method.
pub(super) fn is_config_forward_configurator(method: &MethodDef) -> bool {
    method.name == "config" && method.params.len() == 1
}

/// Map a `TypeRef` to a Rust type string for use in generated function signatures.
pub(super) fn typeref_to_rust_type(ty: &TypeRef, core_import: &str) -> String {
    match ty {
        TypeRef::String | TypeRef::Char => "String".to_owned(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "bool".to_owned(),
                PrimitiveType::U8 => "u8".to_owned(),
                PrimitiveType::U16 => "u16".to_owned(),
                PrimitiveType::U32 => "u32".to_owned(),
                PrimitiveType::U64 => "u64".to_owned(),
                PrimitiveType::I8 => "i8".to_owned(),
                PrimitiveType::I16 => "i16".to_owned(),
                PrimitiveType::I32 => "i32".to_owned(),
                PrimitiveType::I64 => "i64".to_owned(),
                PrimitiveType::F32 => "f32".to_owned(),
                PrimitiveType::F64 => "f64".to_owned(),
                PrimitiveType::Usize => "usize".to_owned(),
                PrimitiveType::Isize => "isize".to_owned(),
            }
        }
        TypeRef::Bytes => "Vec<u8>".to_owned(),
        TypeRef::Optional(inner) => format!("Option<{}>", typeref_to_rust_type(inner, core_import)),
        TypeRef::Vec(inner) => format!("Vec<{}>", typeref_to_rust_type(inner, core_import)),
        TypeRef::Map(k, v) => format!(
            "std::collections::HashMap<{}, {}>",
            typeref_to_rust_type(k, core_import),
            typeref_to_rust_type(v, core_import)
        ),
        TypeRef::Unit => "()".to_owned(),
        TypeRef::Named(n) => format!("{core_import}::{n}"),
        TypeRef::Json => "serde_json::Value".to_owned(),
        TypeRef::Path => "std::path::PathBuf".to_owned(),
        TypeRef::Duration => "std::time::Duration".to_owned(),
    }
}

/// Where the service glue locks the wrapped owner when the crate configures no accessor.
const DEFAULT_INNER_ACCESSOR: &str = "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)";

pub(super) fn inner_accessor(config: &ResolvedCrateConfig, service: &ServiceDef) -> String {
    configured_inner_accessor(config, service).unwrap_or_else(|| DEFAULT_INNER_ACCESSOR.to_owned())
}

fn configured_inner_accessor(config: &ResolvedCrateConfig, service: &ServiceDef) -> Option<String> {
    config
        .services
        .iter()
        .find(|sc| sc.owner_type == service.name)
        .and_then(|sc| sc.host_app_inner_accessor.clone())
}

/// The owner's methods that `service.rs` exports, which the owner's class in `lib.rs` must not.
pub(in crate::backends::napi::gen_bindings) fn service_method_names<'a>(
    api: &'a ApiSurface,
    owner: &str,
) -> HashSet<&'a str> {
    api.services
        .iter()
        .filter(|service| service.name == owner)
        .flat_map(|service| {
            let registrations = service.registrations.iter().flat_map(|registration| {
                std::iter::once(registration.method.as_str())
                    .chain(registration.variants.iter().map(|variant| variant.name.as_str()))
            });
            let configurators = service
                .configurators
                .iter()
                .filter(|method| is_config_forward_configurator(method))
                .map(|method| method.name.as_str());
            registrations
                .chain(configurators)
                .chain(service.entrypoints.iter().map(|entrypoint| entrypoint.method.as_str()))
        })
        .collect()
}

/// `api` with every owner the default accessor serves marked as taking exclusive access, so that
/// its class wraps it in the `Mutex` the accessor locks. An entry point takes the owner out.
pub(in crate::backends::napi::gen_bindings) fn lock_service_owners(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> ApiSurface {
    let mut api = api.clone();
    for service in &api.services {
        if configured_inner_accessor(config, service).is_some() {
            continue;
        }
        let Some(owner) = api.types.iter_mut().find(|typ| typ.name == service.name) else {
            continue;
        };
        for entrypoint in &service.entrypoints {
            match owner.methods.iter_mut().find(|method| method.name == entrypoint.method) {
                Some(method) => method.receiver = Some(ReceiverKind::RefMut),
                None => owner.methods.push(MethodDef {
                    name: entrypoint.method.clone(),
                    receiver: Some(ReceiverKind::RefMut),
                    ..MethodDef::default()
                }),
            }
        }
    }
    api
}
