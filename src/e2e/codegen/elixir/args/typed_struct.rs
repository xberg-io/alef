//! Type-aware Elixir struct-literal rendering for e2e fixture arguments.
//!
//! A nested DTO field must reach the Rustler `NifStruct` decoder as a typed struct literal
//! rather than a string-keyed map, and enum fields must match their derived Rustler decoder
//! shape: atoms for unit enums, a flat `%{__struct__: ...}` map for flat `NifStruct` data
//! enums. This module walks the IR field types while rendering one fixture object.

use crate::core::ir::{EnumDef, FieldDef, TypeDef, TypeRef};
use crate::e2e::escape::escape_elixir;
use heck::{ToLowerCamelCase, ToSnakeCase};
use std::collections::HashMap;

use super::{render_elixir_value, render_enum_typed_value};

pub(super) struct OptionsDefaultTarget<'a> {
    pub(super) opts_type: &'a str,
    pub(super) options_fn: &'a str,
}

#[derive(Clone, Copy)]
pub(super) struct TypedRenderContext<'a> {
    pub(super) module_path: &'a str,
    pub(super) enums: &'a [EnumDef],
    pub(super) type_defs: &'a [TypeDef],
    pub(super) configured_enum_fields: &'a HashMap<String, String>,
    pub(super) mock_base_var: Option<&'a str>,
    pub(super) docs_files: &'a [crate::e2e::fixture::FixtureDocsFileInput],
}

/// The call's configured `enum_fields` plus every field of `type_name` that the IR declares as a
/// unit-only enum (or a list of them).
///
/// The NIF decodes such a field from an atom; a struct literal that passed the fixture's JSON
/// string (`kind: "bytes"`) failed with `kind: expected ExtractInputKind` unless `alef.toml`
/// happened to list the field in `enum_fields`. Deriving it from the IR removes that hand-kept
/// list. Both the snake_case and camelCase spellings are keyed because fixtures use either. ~keep
pub(super) fn struct_enum_fields(type_name: &str, ctx: &super::ArgEmitContext<'_>) -> HashMap<String, String> {
    let mut fields = ctx.enum_fields.clone();
    let Some(type_def) = ctx.type_defs.iter().find(|t| t.name == type_name) else {
        return fields;
    };
    for field in &type_def.fields {
        let mut ty = &field.ty;
        while let TypeRef::Optional(inner) | TypeRef::Vec(inner) = ty {
            ty = inner;
        }
        let TypeRef::Named(enum_name) = ty else {
            continue;
        };
        let is_unit_enum = ctx
            .enums
            .iter()
            .any(|e| &e.name == enum_name && e.variants.iter().all(|v| v.fields.is_empty()));
        if is_unit_enum {
            fields.entry(field.name.clone()).or_insert_with(|| enum_name.clone());
            fields
                .entry(field.name.to_lower_camel_case())
                .or_insert_with(|| enum_name.clone());
        }
    }
    fields
}

pub(super) fn render_typed_struct_fields(
    obj: &serde_json::Map<String, serde_json::Value>,
    type_name: &str,
    enum_fields: &HashMap<String, String>,
    render: TypedRenderContext<'_>,
) -> String {
    render_typed_struct_fields_at(obj, Some(type_name), enum_fields, render, "")
}

fn render_typed_struct_fields_at(
    obj: &serde_json::Map<String, serde_json::Value>,
    type_name: Option<&str>,
    enum_fields: &HashMap<String, String>,
    render: TypedRenderContext<'_>,
    pointer_prefix: &str,
) -> String {
    obj.iter()
        .map(|(key, value)| {
            let snake_key = key.to_snake_case();
            let pointer = format!("{pointer_prefix}/{key}");
            let elixir_val = render_struct_field_value(key, value, type_name, enum_fields, &render, &pointer);
            format!("{snake_key}: {elixir_val}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(super) fn render_struct_field_value(
    key: &str,
    value: &serde_json::Value,
    type_name: Option<&str>,
    enum_fields: &HashMap<String, String>,
    render: &TypedRenderContext<'_>,
    pointer: &str,
) -> String {
    if let Some(file) = render.docs_files.iter().find(|file| file.field == pointer) {
        return render_docs_file(file);
    }
    if let Some(enum_name) = enum_fields.get(key) {
        if let Some(enum_def) = render.enums.iter().find(|enum_def| &enum_def.name == enum_name)
            && let Some(rendered) = render_ir_enum_field_value(enum_def, value, render, pointer)
        {
            return rendered;
        }
        return render_enum_typed_value(value, render.mock_base_var);
    }
    if let Some(type_name) = type_name
        && let Some(field) = ir_field_for_key(type_name, key, render.type_defs)
    {
        return render_typed_value(&field.ty, value, render, pointer);
    }
    render_elixir_value(value, render.mock_base_var)
}

fn render_docs_file(file: &crate::e2e::fixture::FixtureDocsFileInput) -> String {
    crate::e2e::template_env::render(
        "elixir/docs_file_read.jinja",
        crate::alef_context! { path => escape_elixir(&file.path) },
    )
    .trim_end()
    .to_string()
}

fn ir_field_for_key<'a>(type_name: &str, key: &str, type_defs: &'a [TypeDef]) -> Option<&'a FieldDef> {
    let type_def = type_defs.iter().find(|type_def| type_def.name == type_name)?;
    type_def.fields.iter().find(|field| {
        field.name == key || field.name.to_lower_camel_case() == key || field.serde_rename.as_deref() == Some(key)
    })
}

fn elixir_app_root(module_path: &str) -> &str {
    module_path.split('.').next().unwrap_or(module_path)
}

fn render_typed_value(
    ty: &TypeRef,
    value: &serde_json::Value,
    render: TypedRenderContext<'_>,
    pointer: &str,
) -> String {
    match ty {
        TypeRef::Optional(inner) => {
            if value.is_null() {
                "nil".to_string()
            } else {
                render_typed_value(inner, value, render, pointer)
            }
        }
        TypeRef::Vec(inner) => render_typed_list(inner, value, render, pointer),
        TypeRef::Named(name) => render_typed_named(name, value, render, pointer),
        _ => render_elixir_value(value, render.mock_base_var),
    }
}

fn render_typed_list(
    inner: &TypeRef,
    value: &serde_json::Value,
    render: TypedRenderContext<'_>,
    pointer: &str,
) -> String {
    let serde_json::Value::Array(items) = value else {
        return render_elixir_value(value, render.mock_base_var);
    };
    let rendered: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(index, item)| render_typed_value(inner, item, render, &format!("{pointer}/{index}")))
        .collect();
    format!("[{}]", rendered.join(", "))
}

fn render_typed_named(name: &str, value: &serde_json::Value, render: TypedRenderContext<'_>, pointer: &str) -> String {
    if let Some(enum_def) = render.enums.iter().find(|enum_def| &enum_def.name == name)
        && let Some(rendered) = render_ir_enum_field_value(enum_def, value, render, pointer)
    {
        return rendered;
    }
    if let Some(type_def) = render.type_defs.iter().find(|type_def| &type_def.name == name)
        && !type_def.is_opaque
        && !type_def.is_trait
        && !type_def.fields.is_empty()
        && let Some(obj) = value.as_object()
    {
        let nested_enum_fields = nested_enum_fields(name, render);
        let fields = render_typed_struct_fields_at(obj, Some(name), &nested_enum_fields, render, pointer);
        return format!("%{}.{}{{{}}}", elixir_app_root(render.module_path), name, fields);
    }
    render_elixir_value(value, render.mock_base_var)
}

fn nested_enum_fields(name: &str, render: TypedRenderContext<'_>) -> HashMap<String, String> {
    let mut fields = render.configured_enum_fields.clone();
    let Some(type_def) = render.type_defs.iter().find(|t| t.name == name) else {
        return fields;
    };
    for field in &type_def.fields {
        let mut ty = &field.ty;
        while let TypeRef::Optional(inner) | TypeRef::Vec(inner) = ty {
            ty = inner;
        }
        let TypeRef::Named(enum_name) = ty else {
            continue;
        };
        let is_unit_enum = render
            .enums
            .iter()
            .any(|e| &e.name == enum_name && e.variants.iter().all(|v| v.fields.is_empty()));
        if is_unit_enum {
            fields.entry(field.name.clone()).or_insert_with(|| enum_name.clone());
            fields
                .entry(field.name.to_lower_camel_case())
                .or_insert_with(|| enum_name.clone());
        }
    }
    fields
}

fn render_ir_enum_field_value(
    enum_def: &EnumDef,
    value: &serde_json::Value,
    render: TypedRenderContext<'_>,
    pointer: &str,
) -> Option<String> {
    let is_unit_enum = enum_def.variants.iter().all(|variant| variant.fields.is_empty());
    if is_unit_enum {
        return Some(render_enum_typed_value(value, render.mock_base_var));
    }
    if crate::backends::rustler::gen_bindings::helpers::is_flat_data_enum(enum_def) {
        return render_flat_data_enum_field_value(enum_def, value, render, pointer);
    }
    match value {
        serde_json::Value::String(_) | serde_json::Value::Array(_) => {
            Some(render_enum_typed_value(value, render.mock_base_var))
        }
        _ => None,
    }
}

fn flat_enum_wire(enum_def: &EnumDef, variant: &crate::core::ir::EnumVariant) -> String {
    crate::codegen::naming::wire_variant_value(
        &variant.name,
        variant.serde_rename.as_deref(),
        enum_def.serde_rename_all.as_deref(),
    )
}

fn flat_enum_variant_payload<'a>(
    enum_def: &'a EnumDef,
    value: &serde_json::Value,
    type_defs: &[TypeDef],
) -> Option<(&'a crate::core::ir::EnumVariant, Option<serde_json::Value>)> {
    use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};

    match value {
        serde_json::Value::String(wire) => {
            let variant = enum_def
                .variants
                .iter()
                .find(|variant| flat_enum_wire(enum_def, variant) == *wire)?;
            Some((variant, None))
        }
        serde_json::Value::Object(obj) => match serde_enum_repr(enum_def) {
            SerdeEnumRepr::External => enum_def.variants.iter().find_map(|variant| {
                let wire = flat_enum_wire(enum_def, variant);
                Some((variant, Some(obj.get(&wire)?.clone())))
            }),
            SerdeEnumRepr::Internal { tag } => {
                let variant = find_object_variant(enum_def, obj.get(&tag)?)?;
                let payload = if variant.fields.is_empty() {
                    None
                } else if crate::codegen::serde_enum_repr::serde_flattens_newtype_payload(enum_def, variant, type_defs)
                {
                    let mut flattened = obj.clone();
                    flattened.remove(&tag);
                    Some(serde_json::Value::Object(flattened))
                } else {
                    return None;
                };
                Some((variant, payload))
            }
            SerdeEnumRepr::Adjacent { tag, content } => {
                let variant = find_object_variant(enum_def, obj.get(&tag)?)?;
                Some((variant, obj.get(&content).cloned()))
            }
            SerdeEnumRepr::Untagged => None,
        },
        _ => None,
    }
}

fn find_object_variant<'a>(
    enum_def: &'a EnumDef,
    tag_value: &serde_json::Value,
) -> Option<&'a crate::core::ir::EnumVariant> {
    let wire = tag_value.as_str()?;
    enum_def
        .variants
        .iter()
        .find(|variant| flat_enum_wire(enum_def, variant) == wire)
}

fn render_flat_data_enum_field_value(
    enum_def: &EnumDef,
    value: &serde_json::Value,
    render: TypedRenderContext<'_>,
    pointer: &str,
) -> Option<String> {
    let (variant, payload) = flat_enum_variant_payload(enum_def, value, render.type_defs)?;
    let app_root = elixir_app_root(render.module_path);
    let discriminator = crate::backends::rustler::elixir_escape::elixir_atom_body(
        crate::codegen::serde_enum_repr::tagged_object_tag_key(enum_def),
    );
    let wire = flat_enum_wire(enum_def, variant);
    let mut fields = vec![
        format!("__struct__: {app_root}.{}", enum_def.name),
        format!("{discriminator}: \"{}\"", escape_elixir(&wire)),
    ];
    for candidate in &enum_def.variants {
        if candidate.fields.is_empty() || !candidate.is_tuple {
            continue;
        }
        let key = crate::codegen::naming::pascal_to_snake(&candidate.name);
        let rendered = if candidate.name == variant.name {
            render_enum_payload(candidate, payload.as_ref(), render, pointer)
        } else {
            "nil".to_string()
        };
        fields.push(format!("{key}: {rendered}"));
    }
    Some(format!("%{{{}}}", fields.join(", ")))
}

fn render_enum_payload(
    variant: &crate::core::ir::EnumVariant,
    payload: Option<&serde_json::Value>,
    render: TypedRenderContext<'_>,
    pointer: &str,
) -> String {
    let Some(payload) = payload else {
        return "nil".to_string();
    };
    let Some(field) = variant.fields.first() else {
        return "nil".to_string();
    };
    render_typed_value(&field.ty, payload, render, pointer)
}
