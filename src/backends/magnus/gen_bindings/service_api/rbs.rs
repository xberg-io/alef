//! RBS for the classes `service.rb` defines: one declaration per generated method.

use crate::core::ir::{ParamDef, PrimitiveType, ServiceDef, TypeRef};

const HANDLER: &str = "(json_value request) -> json_value";

fn rbs_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String | TypeRef::Char | TypeRef::Bytes | TypeRef::Path => "String".to_owned(),
        TypeRef::Primitive(PrimitiveType::Bool) => "bool".to_owned(),
        TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => "Float".to_owned(),
        TypeRef::Primitive(_) => "Integer".to_owned(),
        TypeRef::Optional(inner) => format!("{}?", rbs_type(inner)),
        _ => "untyped".to_owned(),
    }
}

/// The parameters of a method, mirroring `ruby_params`.
fn rbs_params(params: &[ParamDef]) -> Vec<String> {
    let first_defaulted = params.iter().rposition(|p| !p.optional).map_or(0, |i| i + 1);
    params
        .iter()
        .enumerate()
        .map(|(i, p)| match (p.optional, i >= first_defaulted) {
            (true, true) => format!("?{}? {}", rbs_type(&p.ty).trim_end_matches('?'), p.name),
            (true, false) => format!("{}? {}", rbs_type(&p.ty).trim_end_matches('?'), p.name),
            (false, _) => format!("{} {}", rbs_type(&p.ty), p.name),
        })
        .collect()
}

fn method(name: &str, params: &[String], block: bool, returns: &str) -> String {
    let block = if block {
        format!(" {{ {HANDLER} }}")
    } else {
        String::new()
    };
    format!("    def {name}: ({}){block} -> {returns}", params.join(", "))
}

/// The RBS declaration of one service class.
pub(crate) fn gen_service_rbs(service: &ServiceDef) -> String {
    let mut lines = vec![format!("  class {}", service.name)];
    lines.push(method(
        "initialize",
        &rbs_params(&service.constructor.params),
        false,
        "void",
    ));
    for configurator in &service.configurators {
        lines.push(method(
            &configurator.name,
            &rbs_params(&configurator.params),
            false,
            "self",
        ));
    }
    for reg in &service.registrations {
        lines.push(method(&reg.method, &rbs_params(&reg.metadata_params), true, "self"));
        let direct = format!("register_{}", reg.method);
        let mut params: Vec<String> = reg
            .metadata_params
            .iter()
            .map(|p| format!("{} {}", rbs_type(&p.ty), p.name))
            .collect();
        params.push(format!("^{HANDLER} {}", reg.callback_param));
        lines.push(method(&direct, &params, false, "self"));
        for variant in &reg.variants {
            lines.push(method(
                &variant.name,
                &rbs_params(&variant.signature_params),
                true,
                "self",
            ));
        }
    }
    for entrypoint in &service.entrypoints {
        lines.push(method(
            &entrypoint.method,
            &rbs_params(&entrypoint.params),
            false,
            "nil",
        ));
    }
    lines.push("  end".to_owned());
    lines.join("\n")
}
