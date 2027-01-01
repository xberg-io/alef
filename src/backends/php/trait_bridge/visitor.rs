//! Visitor bridges: a PHP object whose methods the core calls while it walks a document.

use super::marshal::Marshal;
use crate::codegen::generators::trait_bridge::{TraitBridgeSpec, visitor_param_type};
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, TypeRef};
use std::collections::HashSet;

/// The wrapper struct, its trait impl and the decoder of the result type.
pub(super) fn gen_visitor_bridge(spec: &TraitBridgeSpec, api: &ApiSurface) -> String {
    let bridge = spec.bridge_config;
    let (Some(result_type), Some(metadata)) = (
        bridge.result_type.as_deref(),
        crate::codegen::visitor_result::visitor_result_metadata(api, bridge),
    ) else {
        tracing::warn!(
            trait_name = %bridge.trait_name,
            "skipping the PHP visitor bridge: its result_type is not in the API surface"
        );
        return String::new();
    };
    let result_path = spec
        .type_paths
        .get(result_type)
        .cloned()
        .unwrap_or_else(|| format!("{}::{result_type}", spec.core_import));
    let methods: Vec<&MethodDef> = spec
        .trait_def
        .methods
        .iter()
        .filter(|method| method.trait_source.is_none())
        .filter(|method| super::interfaces::named_type_name(&method.return_type) == Some(result_type))
        .collect();
    let empty = HashSet::new();
    let marshal = Marshal {
        type_paths: &spec.type_paths,
        struct_params: &empty,
        struct_returns: &empty,
        context_type: bridge.context_type.as_deref(),
    };
    let rendered: Vec<minijinja::Value> = methods
        .iter()
        .map(|method| {
            let signature: Vec<String> = method
                .params
                .iter()
                .map(|p| {
                    let ty = visitor_param_type(&p.ty, p.is_ref, p.optional, &spec.type_paths);
                    format!("{}: {ty}", p.name)
                })
                .collect();
            let template_values: Vec<minijinja::Value> = method
                .params
                .iter()
                .filter_map(|p| {
                    template_value(p, bridge.context_type.as_deref()).map(|value| {
                        crate::alef_context! {
                            key => p.name.strip_prefix('_').unwrap_or(&p.name),
                            value => value,
                        }
                    })
                })
                .collect();
            crate::alef_context! {
                name => &method.name,
                signature => signature,
                args => method.params.iter().map(|p| marshal.arg(p)).collect::<Vec<_>>(),
                template_values => template_values,
            }
        })
        .collect();
    let default_variant = &metadata.default_variant.name;

    crate::backends::php::template_env::render(
        "visitor_bridge.jinja",
        crate::alef_context! {
            struct_name => spec.wrapper_name(),
            trait_path => spec.trait_path(),
            method_names => methods.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(),
            methods => rendered,
            result_path => &result_path,
            default_variant => default_variant,
            unit_variants => crate::codegen::visitor_result::variant_contexts(&metadata.unit_variants),
            payload_variants => crate::codegen::visitor_result::variant_contexts(&metadata.string_payload_variants),
            unknown_string_expr => crate::codegen::visitor_result::unknown_string_result_expr(
                &result_path,
                &metadata,
                "text",
            ),
        },
    )
}

/// The `String` that replaces `{name}` in a payload the callback returns, for scalar parameters.
fn template_value(param: &ParamDef, context_type: Option<&str>) -> Option<String> {
    let name = &param.name;
    let (ty, optional) = match &param.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, param.optional),
    };
    match ty {
        TypeRef::Named(type_name) if Some(type_name.as_str()) == context_type => None,
        TypeRef::String | TypeRef::Char | TypeRef::Primitive(_) => Some(if optional {
            format!("{name}.map(|value| value.to_string()).unwrap_or_default()")
        } else {
            format!("{name}.to_string()")
        }),
        _ => None,
    }
}
