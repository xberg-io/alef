//! Tests of the generated Elixir wrappers (`[crates.elixir] wrapper_tests`).

use std::path::Path;

use heck::ToSnakeCase;

use crate::backends::rustler::gen_bindings::helpers::elixir_safe_param_name;
use crate::core::backend::GeneratedFile;
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::{ApiSurface, TypeRef};

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("wrappers_test.exs.template");

/// The test script, in `alef_wrappers/` beside `lib_dir`: it replaces the native module, so it
/// must stay out of `test/`, where `mix test` would run it beside the tests that need the NIF.
pub(super) fn generate(
    lib_dir: &Path,
    app_name: &str,
    app_module: &str,
    api: &ApiSurface,
    tuple_natives: &[String],
) -> GeneratedFile {
    let tuples: Vec<String> = tuple_natives.iter().map(|name| format!("{name:?}")).collect();
    let untagged: Vec<String> = api
        .enums
        .iter()
        .filter(|definition| definition.serde_untagged)
        .map(|definition| format!("{app_module}.{}", definition.name))
        .collect();
    let suite = SUITE
        .replace("@APP@", app_module)
        .replace("@PATH@", app_name)
        .replace("@UNTAGGED@", &untagged.join(", "))
        .replace("@TUPLES@", &tuples.join(", "))
        .replace("@LISTS@", &lists(api))
        .replace("@RETURNS@", &returns(api))
        .replace("@FIELDS@", &fields(api, app_module))
        .replace("@ARGS@", &constructor_args(api, app_module));
    GeneratedFile {
        path: lib_dir
            .parent()
            .unwrap_or(Path::new(""))
            .join("alef_wrappers/wrappers_test.exs"),
        content: format!("{}{suite}", hash::header(CommentStyle::Hash)),
        generated_header: true,
    }
}

/// The Elixir term describing the sample a value of `ty` needs: a wrapper maps over a list and
/// decodes JSON text, so neither takes a bare string.
fn shape(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Json => ":json".to_string(),
        TypeRef::Optional(inner) => shape(inner),
        TypeRef::Vec(inner) => format!("{{:list, {}}}", shape(inner)),
        TypeRef::Map(_, value) => format!("{{:map, {}}}", shape(value)),
        _ => ":text".to_string(),
    }
}

fn is_list(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Vec(_) => true,
        TypeRef::Optional(inner) => is_list(inner),
        _ => false,
    }
}

/// `{function, parameter}` of every list parameter.
fn lists(api: &ApiSurface) -> String {
    let mut entries = Vec::new();
    for function in &api.functions {
        for param in function.params.iter().filter(|param| is_list(&param.ty)) {
            let name = elixir_safe_param_name(&param.name);
            entries.push(format!(
                "{{{:?}, {:?}}}",
                function.name.to_snake_case(),
                name.trim_start_matches('_')
            ));
        }
    }
    entries.join(", ")
}

fn returns(api: &ApiSurface) -> String {
    api.functions
        .iter()
        .map(|function| {
            format!(
                "{:?} => {}",
                function.name.to_snake_case(),
                shape(&function.return_type)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fields(api: &ApiSurface, app_module: &str) -> String {
    api.types
        .iter()
        .map(|typ| {
            let fields: Vec<String> = typ
                .fields
                .iter()
                .map(|field| format!("{:?} => {}", field.name.to_snake_case(), shape(&field.ty)))
                .collect();
            format!("\"{app_module}.{}\" => %{{{}}}", typ.name, fields.join(", "))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The parameters of each enum's variant constructors.
fn constructor_args(api: &ApiSurface, app_module: &str) -> String {
    api.enums
        .iter()
        .map(|definition| {
            let constructors: Vec<String> = crate::codegen::generators::collect_all_variant_constructors(definition)
                .iter()
                .map(|constructor| {
                    let shapes: Vec<String> = constructor.params.iter().map(|param| shape(&param.ty)).collect();
                    format!(
                        "{:?} => [{}]",
                        elixir_safe_param_name(&constructor.snake_name),
                        shapes.join(", ")
                    )
                })
                .collect();
            format!(
                "\"{app_module}.{}\" => %{{{}}}",
                definition.name,
                constructors.join(", ")
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}
