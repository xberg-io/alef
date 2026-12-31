//! The `StartBackground` convenience method.

use crate::core::ir::{ApiSurface, ParamDef, PrimitiveType, ServiceDef, TypeRef};

/// The type `StartBackground` builds: it calls `Config` with a `Host` and a `Port` and then `Run`,
/// so it exists only for a service that has a `config` configurator taking a record with optional
/// `host` and `port` fields, and a fallible `run` entrypoint without parameters. ~keep
pub(super) fn start_background_config_type<'a>(service: &'a ServiceDef, api: &ApiSurface) -> Option<&'a str> {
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
    let has_optional = |field_name: &str, ty: TypeRef| {
        record.fields.iter().any(|field| {
            field.name == field_name
                && match &field.ty {
                    TypeRef::Optional(inner) => **inner == ty,
                    declared => field.optional && *declared == ty,
                }
        })
    };
    let fits =
        runs && has_optional("host", TypeRef::String) && has_optional("port", TypeRef::Primitive(PrimitiveType::U16));
    fits.then_some(name.as_str())
}

/// Generate a StartBackground convenience method that spawns the service in a goroutine.
///
/// This method is useful for e2e harnesses that need the server running in the background
/// while the test process continues. It blocks until the TCP socket is bound, ensuring
/// the server is reachable when the call returns.
pub(super) fn gen_start_background_method(out: &mut String, service: &ServiceDef, config_type: &str) {
    let service_name = &service.name;
    out.push_str(&crate::backends::go::template_env::render(
        "service_start_background.jinja",
        crate::alef_context! {
            service_name => service_name,
            config_type => config_type,
        },
    ));
}
