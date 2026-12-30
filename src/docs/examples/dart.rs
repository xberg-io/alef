//! Argument values for Dart reference examples.
//!
//! flutter_rust_bridge gives every non-nullable field of a mirrored struct or enum variant a
//! `required` named argument, so an example has to construct values with all of them.

use super::{sample_bytes_value, sample_primitive_value};
use crate::backends::dart::type_map::{DartMapper, dart_primitive_is_bigint};
use crate::codegen::naming::{dart_value_identifier, pascal_to_camel};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::Language;
use crate::core::ir::{ApiSurface, EnumDef, FieldDef, TypeRef};
use crate::docs::naming::type_name;
use heck::ToLowerCamelCase;

/// A Dart expression of type `ty`. `building` holds the types already being constructed, so a
/// self-referential one ends instead of recursing.
pub(super) fn value<'a>(ty: &'a TypeRef, api: &'a ApiSurface, building: &mut Vec<&'a str>) -> String {
    match ty {
        TypeRef::Named(name) => named(name, api, building),
        TypeRef::String | TypeRef::Char | TypeRef::Path => "\"value\"".to_string(),
        TypeRef::Json => "\"{}\"".to_string(),
        TypeRef::Bytes => sample_bytes_value(Language::Dart),
        TypeRef::Primitive(primitive) if dart_primitive_is_bigint(primitive) => "BigInt.from(42)".to_string(),
        TypeRef::Primitive(primitive) => sample_primitive_value(primitive, Language::Dart),
        TypeRef::Duration => "Duration(seconds: 1)".to_string(),
        TypeRef::Vec(_) => match DartMapper.map_type(ty).as_str() {
            typed if typed.starts_with("List<") => "[]".to_string(),
            typed => format!("{typed}(0)"),
        },
        TypeRef::Map(_, _) => "{}".to_string(),
        TypeRef::Optional(_) | TypeRef::Unit => "null".to_string(),
    }
}

fn named<'a>(name: &'a str, api: &'a ApiSurface, building: &mut Vec<&'a str>) -> String {
    const UNBUILDABLE: &str = "throw UnimplementedError()";
    if building.contains(&name) {
        return UNBUILDABLE.to_string();
    }
    let class = type_name(name, Language::Dart, "");
    building.push(name);
    let expression = if let Some(def) = api.enums.iter().find(|def| def.name == name) {
        enum_value(def, &class, api, building)
    } else {
        match api.types.iter().find(|typ| typ.name == name) {
            Some(typ) if !typ.is_opaque && !typ.is_trait => {
                format!("{class}({})", arguments(&typ.fields, api, building))
            }
            Some(_) => UNBUILDABLE.to_string(),
            // A type the surface does not describe is assumed to need no arguments.
            None => format!("{class}()"),
        }
    };
    building.pop();
    expression
}

fn enum_value<'a>(def: &'a EnumDef, class: &str, api: &'a ApiSurface, building: &mut Vec<&'a str>) -> String {
    let variants = || def.variants.iter().filter(|variant| !variant.binding_excluded);
    let unit_only = variants().all(|variant| variant.fields.is_empty());
    let Some(variant) = variants()
        .find(|variant| variant.is_default)
        .or_else(|| variants().find(|variant| variant.fields.is_empty()))
        .or_else(|| variants().next())
    else {
        return "throw UnimplementedError()".to_string();
    };
    let constructor = dart_value_identifier(&pascal_to_camel(&variant.name));
    if unit_only {
        format!("{class}.{constructor}")
    } else {
        format!("{class}.{constructor}({})", arguments(&variant.fields, api, building))
    }
}

fn arguments<'a>(fields: &'a [FieldDef], api: &'a ApiSurface, building: &mut Vec<&'a str>) -> String {
    crate::codegen::shared::binding_fields(fields)
        .filter(|field| !field.optional && !matches!(field.ty, TypeRef::Optional(_)))
        .map(|field| {
            let name = field.name.trim_start_matches('_').to_lower_camel_case();
            let name = dart_value_identifier(&name);
            format!("{name}: {}", value(&field.ty, api, building))
        })
        .collect::<Vec<_>>()
        .join(", ")
}
