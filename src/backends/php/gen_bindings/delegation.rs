//! `from_json` through the core type's own `Deserialize`.
//!
//! A mirror struct's derived `Deserialize` restates serde field by field and gets defaults wrong.
//! Where the core value converts back without loss, the mirror reads the core type and converts it.
//! What the mirror also accepted (camelCase and Rust field names, a `Duration` as integer
//! milliseconds) is rewritten to the wire form first, following the types into nested structs,
//! lists, maps and enum payloads. ~keep

use super::types::{php_binding_keeps_field, ty_is_or_wraps_json};
use crate::codegen::naming::{to_php_name, wire_field_name, wire_variant_value};
use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::core::ir::{ApiSurface, CoreWrapper, EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};
use std::collections::BTreeMap;

/// What decides whether a mirror struct can be read through its core type.
pub(super) struct Eligibility<'a> {
    pub(super) api: &'a ApiSurface,
    pub(super) exclude_types: &'a [String],
    pub(super) core_to_binding: &'a AHashSet<String>,
    pub(super) opaque_names: &'a [String],
    pub(super) never_skip_cfg_field_names: &'a [String],
}

/// The structs whose `from_json` reads the core type.
///
/// Unlike the shared delegation rule, a `#[cfg]` field does not rule a struct out: this binding
/// knows its feature set, so the core-to-binding conversion fills every field it declares. ~keep
pub(super) fn delegated_types(input: &Eligibility<'_>) -> AHashSet<String> {
    input
        .api
        .types
        .iter()
        .filter(|typ| typ.has_serde && !typ.is_trait && !typ.is_opaque)
        .filter(|typ| !input.exclude_types.contains(&typ.name) && input.core_to_binding.contains(&typ.name))
        .filter(|typ| !loses_a_parsed_value(typ, input))
        .map(|typ| typ.name.clone())
        .collect()
}

/// Whether `From<core>` would replace a value core parsed with a placeholder.
fn loses_a_parsed_value(typ: &TypeDef, input: &Eligibility<'_>) -> bool {
    typ.fields
        .iter()
        // Core never reads a `#[serde(skip)]` field. ~keep
        .filter(|field| !field.serde_skip && php_binding_keeps_field(field, input.never_skip_cfg_field_names))
        .any(|field| {
            (field.sanitized && field.core_wrapper != CoreWrapper::Cow)
                || crate::codegen::generators::structs::field_references_opaque_type(&field.ty, input.opaque_names)
        })
}

/// The delegating `Deserialize` impls, and the `alias_keys` module they call.
pub(super) fn gen_delegating_impls(
    api: &ApiSurface,
    delegated: &AHashSet<String>,
    core_import: &str,
    never_skip_cfg_field_names: &[String],
) -> Vec<String> {
    let walks = key_walks(api, never_skip_cfg_field_names);
    let mut needed: Vec<&str> = Vec::new();
    let mut items = Vec::new();
    for typ in api.types.iter().filter(|typ| delegated.contains(&typ.name)) {
        let walk = walks.get_key_value(typ.name.as_str()).map(|(name, walk)| {
            needed.push(name);
            walk.symbol.clone()
        });
        items.push(crate::backends::php::template_env::render(
            "php_delegating_deserialize.jinja",
            crate::alef_context! {
                name => &typ.name,
                core_path => crate::codegen::generators::structs::qualified_core_path(typ, core_import, &[]),
                walk => walk,
            },
        ));
    }

    let mut functions: BTreeMap<&str, &KeyWalk> = BTreeMap::new();
    while let Some(name) = needed.pop() {
        let walk = &walks[name];
        if functions.insert(name, walk).is_none() {
            needed.extend(walk.children.iter().map(String::as_str));
        }
    }
    if !functions.is_empty() {
        let functions: Vec<minijinja::Value> = functions
            .values()
            .map(|walk| crate::alef_context! { name => &walk.symbol, lines => &walk.lines })
            .collect();
        items.push(crate::backends::php::template_env::render(
            "php_alias_keys_module.jinja",
            crate::alef_context! { functions },
        ));
    }
    items
}

/// The `alias_keys` function of one type.
struct KeyWalk {
    symbol: String,
    lines: Vec<String>,
    children: Vec<String>,
}

/// A statement that walks the value of type `ty` at `value`, when some type in it has keys to
/// rename. `walkable` names those types; the ones used are added to `children`. ~keep
fn walk_value(ty: &TypeRef, value: &str, walkable: &AHashSet<String>, children: &mut Vec<String>) -> Option<String> {
    match ty {
        TypeRef::Duration => Some(format!("millis({value});")),
        TypeRef::Named(name) if walkable.contains(name) => {
            children.push(name.clone());
            Some(format!("{}({value});", function_name(name)))
        }
        TypeRef::Optional(inner) => walk_value(inner, value, walkable, children),
        TypeRef::Vec(inner) | TypeRef::Map(_, inner) => {
            let helper = if matches!(ty, TypeRef::Vec(_)) {
                "each"
            } else {
                "values"
            };
            let body = walk_value(inner, "item", walkable, children)?;
            Some(format!("{helper}({value}, |item| {{ {body} }});"))
        }
        _ => None,
    }
}

/// The statement that walks the value under `key`, as [`walk_value`].
fn walk_at(key: &str, ty: &TypeRef, walkable: &AHashSet<String>, children: &mut Vec<String>) -> Option<String> {
    let body = walk_value(ty, "inner", walkable, children)?;
    Some(format!("at(value, {key:?}, |inner| {{ {body} }});"))
}

fn function_name(type_name: &str) -> String {
    format!("walk_{}", crate::codegen::naming::pascal_to_snake(type_name))
}

/// The `(accepted, wire)` pairs of the declared fields of a struct or struct variant.
fn field_renames<'a>(
    fields: impl Iterator<Item = &'a FieldDef> + Clone,
    rename_all: Option<&str>,
) -> Vec<(String, String)> {
    let wire_name = |field: &FieldDef| wire_field_name(&field.name, field.serde_rename.as_deref(), rename_all);
    let wire_names: AHashSet<String> = fields.clone().map(wire_name).collect();
    let mut renames = Vec::new();
    for field in fields {
        let wire = wire_name(field);
        let mut accepted = vec![field.name.clone(), to_php_name(&field.name)];
        accepted.extend(field.serde_rename.clone());
        accepted.sort();
        accepted.dedup();
        renames.extend(
            accepted
                .into_iter()
                .filter(|alias| !wire_names.contains(alias))
                .map(|alias| (alias, wire.clone())),
        );
    }
    renames
}

fn rename_statement(renames: &[(String, String)]) -> Option<String> {
    if renames.is_empty() {
        return None;
    }
    let pairs: Vec<String> = renames
        .iter()
        .map(|(alias, wire)| format!("({alias:?}, {wire:?})"))
        .collect();
    Some(format!("rename(value, &[{}]);", pairs.join(", ")))
}

fn holds_duration(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => holds_duration(inner),
        _ => false,
    }
}

fn struct_walk(
    typ: &TypeDef,
    walkable: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut children = Vec::new();
    let renames = field_renames(
        typ.fields
            .iter()
            .filter(|field| php_binding_keeps_field(field, never_skip_cfg_field_names)),
        typ.serde_rename_all.as_deref(),
    );
    let mut lines: Vec<String> = rename_statement(&renames).into_iter().collect();
    let custom = &typ.serde_deserialization.custom_deserialize_fields;
    for field in typ
        .fields
        .iter()
        .filter(|field| is_walked(field, never_skip_cfg_field_names))
    {
        // A custom reader takes its own `Duration` form, often a bare number. ~keep
        if custom.contains(&field.name) && holds_duration(&field.ty) {
            continue;
        }
        // A flattened struct's keys sit beside this struct's own. ~keep
        if field.serde_flatten {
            if !matches!(field.ty, TypeRef::Map(_, _)) {
                lines.extend(walk_value(&field.ty, "value", walkable, &mut children));
            }
            continue;
        }
        let wire = wire_field_name(
            &field.name,
            field.serde_rename.as_deref(),
            typ.serde_rename_all.as_deref(),
        );
        lines.extend(walk_at(&wire, &field.ty, walkable, &mut children));
    }
    (lines, children)
}

/// Whether the field's wire value has the shape of its type. A codec or raw JSON does not. ~keep
fn is_walked(field: &FieldDef, never_skip_cfg_field_names: &[String]) -> bool {
    php_binding_keeps_field(field, never_skip_cfg_field_names)
        && field.serde_with.is_none()
        && !ty_is_or_wraps_json(&field.ty)
}

/// The walk of an enum's variant payloads, wherever its representation puts them. An untagged enum
/// names no variant, so its value is handed to core as it is. ~keep
fn enum_walk(enum_def: &EnumDef, walkable: &AHashSet<String>) -> (Vec<String>, Vec<String>) {
    let repr = serde_enum_repr(enum_def);
    let mut children = Vec::new();
    let mut arms = Vec::new();
    for variant in &enum_def.variants {
        let statements = variant_walk(enum_def, variant, walkable, &mut children);
        if !statements.is_empty() {
            let wire = wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enum_def.serde_rename_all.as_deref(),
            );
            arms.push((wire, statements.join(" ")));
        }
    }
    if arms.is_empty() {
        return (Vec::new(), children);
    }
    let lines = match repr {
        SerdeEnumRepr::Untagged => Vec::new(),
        SerdeEnumRepr::External => arms
            .iter()
            .map(|(wire, body)| format!("at(value, {wire:?}, |value| {{ {body} }});"))
            .collect(),
        SerdeEnumRepr::Internal { tag } => vec![match_tag(&tag, &arms)],
        SerdeEnumRepr::Adjacent { tag, content } => {
            let arms: Vec<(String, String)> = arms
                .into_iter()
                .map(|(wire, body)| (wire, format!("at(value, {content:?}, |value| {{ {body} }});")))
                .collect();
            vec![match_tag(&tag, &arms)]
        }
    };
    (lines, children)
}

fn match_tag(tag: &str, arms: &[(String, String)]) -> String {
    // A `match` of one arm is `clippy::single_match` in the generated crate. ~keep
    if let [(wire, body)] = arms {
        return format!("if value.get({tag:?}).and_then(Value::as_str) == Some({wire:?}) {{ {body} }}");
    }
    let arms: Vec<String> = arms
        .iter()
        .map(|(wire, body)| format!("Some({wire:?}) => {{ {body} }}"))
        .collect();
    format!(
        "match value.get({tag:?}).and_then(Value::as_str).map(str::to_owned).as_deref() {{ {} _ => {{}} }}",
        arms.join(" ")
    )
}

/// The statements that walk one variant's payload, found at `value`.
fn variant_walk(
    enum_def: &EnumDef,
    variant: &EnumVariant,
    walkable: &AHashSet<String>,
    children: &mut Vec<String>,
) -> Vec<String> {
    if crate::codegen::conversions::is_tuple_variant(&variant.fields) {
        return match variant.fields.as_slice() {
            [field] if field.serde_with.is_none() => {
                walk_value(&field.ty, "value", walkable, children).into_iter().collect()
            }
            _ => Vec::new(),
        };
    }
    let rename_all = enum_def.rename_all_fields.as_deref();
    let renames = field_renames(variant.fields.iter(), rename_all);
    let walks = variant
        .fields
        .iter()
        .filter(|field| field.serde_with.is_none() && !ty_is_or_wraps_json(&field.ty))
        .filter_map(|field| {
            let wire = wire_field_name(&field.name, field.serde_rename.as_deref(), rename_all);
            walk_at(&wire, &field.ty, walkable, children)
        });
    rename_statement(&renames).into_iter().chain(walks).collect()
}

/// The types that have a key to rename somewhere below them, with their functions.
fn key_walks(api: &ApiSurface, never_skip_cfg_field_names: &[String]) -> AHashMap<String, KeyWalk> {
    let mut walkable = AHashSet::new();
    loop {
        let structs = api
            .types
            .iter()
            .map(|typ| (&typ.name, struct_walk(typ, &walkable, never_skip_cfg_field_names)));
        let enums = api.enums.iter().map(|e| (&e.name, enum_walk(e, &walkable)));
        let walks: AHashMap<String, KeyWalk> = structs
            .chain(enums)
            .filter(|(_, (lines, _))| !lines.is_empty())
            .map(|(name, (lines, children))| {
                let symbol = function_name(name);
                (
                    name.clone(),
                    KeyWalk {
                        symbol,
                        lines,
                        children,
                    },
                )
            })
            .collect();
        if walks.len() == walkable.len() {
            return walks;
        }
        walkable = walks.keys().cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(name: &str, ty: TypeRef) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            default: Some("/* serde(default) */".to_string()),
            ..Default::default()
        }
    }

    fn config(name: &str, fields: Vec<FieldDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: format!("core::{name}"),
            has_serde: true,
            fields,
            ..Default::default()
        }
    }

    fn delegated(types: Vec<TypeDef>) -> Vec<String> {
        let names: AHashSet<String> = types.iter().map(|typ| typ.name.clone()).collect();
        let api = ApiSurface {
            types,
            ..Default::default()
        };
        let mut delegated: Vec<String> = delegated_types(&Eligibility {
            api: &api,
            exclude_types: &[],
            core_to_binding: &names,
            opaque_names: &["Handle".to_string()],
            never_skip_cfg_field_names: &[],
        })
        .into_iter()
        .collect();
        delegated.sort();
        delegated
    }

    #[test]
    fn a_cfg_field_does_not_keep_a_struct_from_delegating() {
        let mut gated = field("html", TypeRef::String);
        gated.cfg = Some("feature = \"html\"".to_string());
        let mut typ = config("Config", vec![gated]);
        typ.has_stripped_cfg_fields = true;
        assert_eq!(delegated(vec![typ]), ["Config"]);
    }

    #[test]
    fn a_struct_core_cannot_be_read_for_keeps_its_derived_deserialize() {
        let mut no_serde = config("NoSerde", vec![field("a", TypeRef::String)]);
        no_serde.has_serde = false;
        let opaque = config("Opaque", vec![field("handle", TypeRef::Named("Handle".to_string()))]);
        let mut sanitized = field("a", TypeRef::String);
        sanitized.sanitized = true;
        let sanitized = config("Sanitized", vec![sanitized]);
        assert_eq!(delegated(vec![no_serde, opaque, sanitized]), [""; 0]);
    }

    /// Core never reads a `#[serde(skip)]` field, so the conversion drops nothing it parsed.
    #[test]
    fn a_lossy_field_serde_skips_does_not_keep_a_struct_from_delegating() {
        let mut handle = field("handle", TypeRef::Named("Handle".to_string()));
        handle.serde_skip = true;
        let mut sanitized = field("callback", TypeRef::String);
        sanitized.sanitized = true;
        sanitized.serde_skip = true;
        assert_eq!(delegated(vec![config("Config", vec![handle, sanitized])]), ["Config"]);
    }

    #[test]
    fn durations_flattened_fields_and_data_enums_delegate() {
        let named = |name: &str| TypeRef::Named(name.to_string());
        let mut flattened = field("rest", named("Leaf"));
        flattened.serde_flatten = true;
        let types = vec![
            config("Timed", vec![field("timeout", TypeRef::Duration)]),
            config("Flat", vec![flattened]),
            config("Holder", vec![field("e", named("External"))]),
            config("Leaf", vec![field("a", TypeRef::String)]),
        ];
        assert_eq!(delegated(types), ["Flat", "Holder", "Leaf", "Timed"]);
    }

    #[test]
    fn a_tag_with_one_variant_to_walk_is_tested_not_matched() {
        let one = [("tokenizer".to_string(), "walk(value);".to_string())];
        assert_eq!(
            match_tag("type", &one),
            "if value.get(\"type\").and_then(Value::as_str) == Some(\"tokenizer\") { walk(value); }"
        );
        let two = [one[0].clone(), ("words".to_string(), "walk(value);".to_string())];
        assert!(match_tag("type", &two).starts_with("match value.get(\"type\")"));
    }
}
