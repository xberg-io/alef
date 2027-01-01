//! The `StartBackground` convenience method.

use crate::backends::go::gen_bindings::types::needs_omitempty_pointer;
use crate::codegen::naming::go_type_name;
use crate::codegen::shared::binding_fields;
use crate::core::ir::{ApiSurface, ParamDef, PrimitiveType, ServiceDef, TypeRef};

/// The record `StartBackground` passes to `Config`.
pub(super) struct ListenConfig<'a> {
    type_name: &'a str,
    /// Whether the Go struct declares `Host`, and `Port`, as pointers.
    host_pointer: bool,
    port_pointer: bool,
}

/// `StartBackground` calls `Config` with a `Host` and a `Port` and then `Run`, so it exists only for
/// a service that has a `config` configurator taking a record with `host` and `port` fields, and a
/// fallible `run` entrypoint without parameters. ~keep
pub(super) fn start_background_config<'a>(service: &'a ServiceDef, api: &ApiSurface) -> Option<ListenConfig<'a>> {
    let runs = service
        .entrypoints
        .iter()
        .any(|ep| ep.method == "run" && ep.params.is_empty() && ep.error_type.is_some());
    let config = service.configurators.iter().find(|cfg| cfg.name == "config")?;
    let [
        ParamDef {
            ty: TypeRef::Named(name),
            ..
        },
    ] = config.params.as_slice()
    else {
        return None;
    };
    let record = api.types.iter().find(|t| t.name == *name && !t.is_opaque)?;
    let struct_names = api.types.iter().map(|t| t.name.as_str()).collect();
    // The same decision the struct emitter makes. ~keep
    let is_pointer = |field_name: &str, expected: TypeRef| {
        let field = binding_fields(&record.fields).find(|field| field.name == field_name)?;
        match &field.ty {
            TypeRef::Optional(inner) => (**inner == expected).then_some(true),
            ty => (*ty == expected).then(|| field.optional || needs_omitempty_pointer(record, field, &struct_names)),
        }
    };
    let host_pointer = is_pointer("host", TypeRef::String)?;
    let port_pointer = is_pointer("port", TypeRef::Primitive(PrimitiveType::U16))?;
    runs.then_some(ListenConfig {
        type_name: name,
        host_pointer,
        port_pointer,
    })
}

/// Generate a StartBackground convenience method that spawns the service in a goroutine.
///
/// This method is useful for e2e harnesses that need the server running in the background
/// while the test process continues. It blocks until the TCP socket is bound, ensuring
/// the server is reachable when the call returns.
pub(super) fn gen_start_background_method(out: &mut String, service: &ServiceDef, config: &ListenConfig<'_>) {
    let service_name = &service.name;
    out.push_str(&crate::backends::go::template_env::render(
        "service_start_background.jinja",
        crate::alef_context! {
            service_name => service_name,
            config_type => go_type_name(config.type_name),
            host_pointer => config.host_pointer,
            port_pointer => config.port_pointer,
        },
    ));
}
