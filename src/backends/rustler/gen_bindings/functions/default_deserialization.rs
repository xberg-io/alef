use super::shared::{render_preamble, resolve_core_type_path};
use crate::backends::rustler::template_env;
use crate::core::ir::{ParamDef, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

/// Build the deserialization preamble for `Option<String>` JSON params that
/// correspond to default-typed core types, and for `TypeRef::Json` params that
/// need String → serde_json::Value conversion. Returns an empty string when no
/// param needs JSON deserialization.
pub(super) fn build_default_deser_preamble(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_import: &str,
    operation: &str,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> String {
    let mut lines: Vec<String> = Vec::new();
    for parameter in params {
        lines.extend(deserialization_lines(
            parameter,
            opaque_types,
            default_types,
            term_decoded_types,
            core_import,
            operation,
            types_by_name,
        ));
    }
    render_preamble(&lines)
}

fn deserialization_lines(
    parameter: &ParamDef,
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_import: &str,
    operation: &str,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> Vec<String> {
    match &parameter.ty {
        TypeRef::Named(name) if term_decoded_types.contains(name) => {
            let core_type = resolve_core_type_path(name, types_by_name, core_import);
            let mut lines = vec![render_term_deser_line(&parameter.name, name, &core_type, operation)];
            if parameter.is_ref && parameter.is_mut {
                lines.push(render_let_binding(
                    &format!("mut {}_mut", parameter.name),
                    &core_type,
                    &format!("{}_core.unwrap_or_default()", parameter.name),
                ));
            }
            lines
        }
        TypeRef::Named(name) if default_types.contains(name) => {
            named_deserialization_lines(parameter, name, core_import, operation, types_by_name)
        }
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) if !opaque_types.contains(name) => vec_deser_lines(
                parameter,
                name,
                term_decoded_types.contains(name),
                core_import,
                operation,
                types_by_name,
            ),
            _ => Vec::new(),
        },
        TypeRef::Json => json_deserialization_lines(parameter, operation),
        _ => Vec::new(),
    }
}

fn named_deserialization_lines(
    parameter: &ParamDef,
    name: &str,
    core_import: &str,
    operation: &str,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> Vec<String> {
    let core_type = resolve_core_type_path(name, types_by_name, core_import);
    let mut lines = vec![render_fallible_deser_line(
        &parameter.name,
        &format!("{}_core", parameter.name),
        &core_type,
        true,
        operation,
    )];
    if parameter.is_ref && parameter.is_mut {
        lines.push(render_let_binding(
            &format!("mut {}_mut", parameter.name),
            &core_type,
            &format!("{}_core.unwrap_or_default()", parameter.name),
        ));
    }
    lines
}

fn vec_deserialization_lines(
    parameter: &ParamDef,
    inner_name: &str,
    core_import: &str,
    operation: &str,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> Vec<String> {
    let inner_type = resolve_core_type_path(inner_name, types_by_name, core_import);
    let core_type = format!("Vec<{inner_type}>");
    let output_name = if parameter.optional {
        format!("{}_core", parameter.name)
    } else {
        format!("{}_core_option", parameter.name)
    };
    let mut lines = vec![render_fallible_deser_line(
        &parameter.name,
        &output_name,
        &core_type,
        true,
        operation,
    )];
    if !parameter.optional {
        let binding_name = if parameter.is_ref && parameter.is_mut {
            format!("mut {}_core", parameter.name)
        } else {
            format!("{}_core", parameter.name)
        };
        lines.push(render_let_binding(
            &binding_name,
            &core_type,
            &format!("{}_core_option.unwrap_or_default()", parameter.name),
        ));
    }
    lines
}

/// Deserialization for a top-level `Vec<T>` whose element type has a generated `from_term`
/// decoder. Each element decodes from its own native map/`Struct{}` (bytes as Erlang binaries),
/// then converts into the core type — no `Jason.encode!`/`serde_json::from_str` round trip.
///
/// The parameter itself is a `rustler::Term`; a `nil` argument means "not supplied" and yields
/// `None`, preserving the previous `Option<String>` behaviour, while a non-list is a contextual
/// error. The output binding names (`{name}_core` when optional, `{name}_core_option` plus an
/// `unwrap_or_default` binding otherwise) match `vec_deserialization_lines` so call-arg builders
/// stay unchanged.
fn vec_term_deserialization_lines(
    parameter: &ParamDef,
    inner_name: &str,
    core_import: &str,
    operation: &str,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> Vec<String> {
    let inner_type = resolve_core_type_path(inner_name, types_by_name, core_import);
    let core_type = format!("Vec<{inner_type}>");
    let output_name = if parameter.optional {
        format!("{}_core", parameter.name)
    } else {
        format!("{}_core_option", parameter.name)
    };
    let name = &parameter.name;
    let mut lines = vec![format!(
        "let {output_name}: Option<{core_type}> = if rustler::types::atom::nil().eq(&{name}) {{\n    \
             None\n\
         }} else {{\n    \
             let __alef_elements = <rustler::ListIterator as rustler::Decoder>::decode({name})\n        \
                 .map_err(|error| format!(\"failed to deserialize parameter `{name}` for `{operation}`: expected a list of {inner_name}: {{error:?}}\"))?;\n    \
             Some(__alef_elements\n        \
                 .map(|__alef_element| {inner_name}::from_term(__alef_element)\n            \
                     .map_err(|error| format!(\"failed to deserialize parameter `{name}` for `{operation}`: {{error}}\"))\n            \
                     .map(Into::into))\n        \
                 .collect::<Result<Vec<{inner_type}>, String>>()?)\n\
         }};"
    )];
    if !parameter.optional {
        let binding_name = if parameter.is_ref && parameter.is_mut {
            format!("mut {name}_core")
        } else {
            format!("{name}_core")
        };
        lines.push(render_let_binding(
            &binding_name,
            &core_type,
            &format!("{name}_core_option.unwrap_or_default()"),
        ));
    }
    lines
}

/// Public entry point for the two deserialization shapes above, keyed by whether the element type
/// is term-decoded.
pub(super) fn vec_deser_lines(
    parameter: &ParamDef,
    inner_name: &str,
    term_decoded: bool,
    core_import: &str,
    operation: &str,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> Vec<String> {
    if term_decoded {
        vec_term_deserialization_lines(parameter, inner_name, core_import, operation, types_by_name)
    } else {
        vec_deserialization_lines(parameter, inner_name, core_import, operation, types_by_name)
    }
}

fn json_deserialization_lines(parameter: &ParamDef, operation: &str) -> Vec<String> {
    let output_name = if parameter.is_mut {
        format!("mut {}_json", parameter.name)
    } else {
        format!("{}_json", parameter.name)
    };
    vec![render_fallible_deser_line(
        &parameter.name,
        &output_name,
        "serde_json::Value",
        parameter.optional,
        operation,
    )]
}

fn render_let_binding(variable_name: &str, variable_type: &str, expression: &str) -> String {
    template_env::render(
        "rust_let_binding.jinja",
        crate::alef_context! {
            var_name => variable_name,
            var_type => variable_type,
            expr => expression,
        },
    )
    .trim_end()
    .to_string()
}

pub(super) fn render_json_string_param(name: &str) -> String {
    template_env::render("rust_json_string_param.rs.jinja", crate::alef_context! { name => name })
        .trim_end()
        .to_string()
}

pub(super) fn render_ok_expression(expression: &str) -> String {
    template_env::render(
        "rust_ok_expression.rs.jinja",
        crate::alef_context! { expression => expression },
    )
    .trim_end()
    .to_string()
}

/// Deserialization line for a `has_default` DTO parameter that arrives as a native term.
///
/// The mirror struct's `from_term` walks the Elixir map/`%Struct{}` and decodes `bytes` fields
/// through `AlefBytes`, so a byte payload stays an Erlang binary instead of the JSON path's
/// decimal array. `nil` still means "not supplied" and yields `None`, preserving the default
/// argument behaviour. Error text matches the JSON path so callers see the same context.
pub(super) fn render_term_deser_line(name: &str, binding_type: &str, core_type: &str, operation: &str) -> String {
    template_env::render(
        "default_deser_from_term.rs.jinja",
        crate::alef_context! {
            name => name,
            binding_type => binding_type,
            core_type => core_type,
            operation => operation,
        },
    )
    .trim_end()
    .to_string()
}

pub(super) fn render_fallible_deser_line(
    name: &str,
    output_name: &str,
    core_type: &str,
    input_optional: bool,
    operation: &str,
) -> String {
    template_env::render(
        "default_deser_without_error.rs.jinja",
        crate::alef_context! {
            name => name,
            output_name => output_name,
            core_type => core_type,
            input_optional => input_optional,
            operation => operation,
        },
    )
    .trim_end()
    .to_string()
}
