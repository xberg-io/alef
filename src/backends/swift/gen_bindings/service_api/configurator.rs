//! Which service configurators Swift can call, and with what arguments.

use super::{typeref_to_rust_ffi_type, typeref_to_swift_type};
use crate::core::ir::{ApiSurface, MethodDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};
use heck::{ToLowerCamelCase, ToSnakeCase};

/// How the arguments of a configurator cross into Rust.
pub(crate) enum ConfiguratorInput<'a> {
    /// Each parameter is a string or a scalar.
    Direct,
    /// One serializable struct, passed as JSON. With `host` and `port` fields, Swift takes those.
    Json {
        config: &'a TypeDef,
        host_port: Option<&'a TypeRef>,
    },
}

/// `None` for a signature Swift cannot express, which then gets no method.
pub(crate) fn configurator_input<'a>(method: &'a MethodDef, api: &'a ApiSurface) -> Option<ConfiguratorInput<'a>> {
    let scalar = |ty: &TypeRef| matches!(ty, TypeRef::String | TypeRef::Primitive(_));
    if method.params.iter().all(|param| scalar(&param.ty) && !param.optional) {
        return Some(ConfiguratorInput::Direct);
    }
    let [param] = method.params.as_slice() else {
        return None;
    };
    let TypeRef::Named(name) = &param.ty else {
        return None;
    };
    let config = api
        .types
        .iter()
        .find(|ty| ty.name == *name && ty.has_serde && !ty.is_opaque)?;
    let field = |wanted: &str| {
        config
            .fields
            .iter()
            .find(|field| field.name == wanted)
            .map(|field| &field.ty)
    };
    let is_port = |ty: &TypeRef| matches!(ty, TypeRef::Primitive(p) if *p != PrimitiveType::Bool);
    let host_port = match (field("host"), field("port")) {
        (Some(TypeRef::String), Some(port)) if is_port(port) => Some(port),
        _ => None,
    };
    Some(ConfiguratorInput::Json { config, host_port })
}

/// The values the bridge declaration, the Rust shim and the Swift method of one configurator share.
pub(crate) fn configurator_context(method: &MethodDef, api: &ApiSurface) -> Option<minijinja::Value> {
    let input = configurator_input(method, api)?;
    let snake = method.name.to_snake_case();
    let param = |name: &str, rust_type: String, swift_type: String| {
        crate::alef_context! { name => name, rust_type => rust_type, swift_type => swift_type }
    };
    let (params, config_path, host_port) = match input {
        ConfiguratorInput::Direct => {
            let params: Vec<_> = method
                .params
                .iter()
                .map(|p| param(&p.name, typeref_to_rust_ffi_type(&p.ty), typeref_to_swift_type(&p.ty)))
                .collect();
            (params, None, false)
        }
        ConfiguratorInput::Json { config, host_port } => {
            let params = match host_port {
                Some(port) => vec![
                    param("host", "String".to_owned(), "String".to_owned()),
                    param("port", typeref_to_rust_ffi_type(port), typeref_to_swift_type(port)),
                ],
                None => vec![param("json", "String".to_owned(), "String".to_owned())],
            };
            (params, Some(config.rust_path.clone()), host_port.is_some())
        }
    };
    Some(crate::alef_context! {
        name => &snake,
        camel => snake.to_lower_camel_case(),
        params => params,
        is_json => config_path.is_some(),
        host_port => host_port,
        config_path => config_path.unwrap_or_default(),
        owned => matches!(method.receiver, Some(ReceiverKind::Owned)),
        fallible => method.error_type.is_some(),
    })
}
