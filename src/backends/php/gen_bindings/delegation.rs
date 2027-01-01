//! `from_json` through the core type's own `Deserialize`.
//!
//! A mirror struct's derived `Deserialize` restates serde field by field and gets defaults wrong.
//! Where the core value converts back without loss, the mirror reads the core type and converts it.
//! The keys the mirror also accepted (camelCase, and the Rust name of a renamed field) are renamed
//! to the wire names first, following the types into nested structs, lists, maps and enum payloads. ~keep

use super::types::{is_labeled_string_enum, php_binding_keeps_field, ty_is_or_wraps_json};
use crate::codegen::naming::{to_php_name, wire_field_name, wire_variant_value};
use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::core::ir::{ApiSurface, CoreWrapper, EnumDef, FieldDef, TypeDef, TypeRef};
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
        .filter(|typ| crate::codegen::generators::struct_mirror_deserialize_disagrees_with_core(typ))
        .filter(|typ| !loses_a_parsed_value(typ, input))
        .filter(|typ| !differs_on_the_wire(&TypeRef::Named(typ.name.clone()), input.api, &mut AHashSet::new()))
        .map(|typ| typ.name.clone())
        .collect()
}

/// Whether `From<core>` would replace a value core parsed with a placeholder.
fn loses_a_parsed_value(typ: &TypeDef, input: &Eligibility<'_>) -> bool {
    typ.fields
        .iter()
        .filter(|field| php_binding_keeps_field(field, input.never_skip_cfg_field_names))
        .any(|field| {
            (field.sanitized && field.core_wrapper != CoreWrapper::Cow)
                || crate::codegen::generators::structs::field_references_opaque_type(&field.ty, input.opaque_names)
        })
}

/// Whether some type reachable from `ty` is not written by the mirror the way core reads it, so
/// that reading it through core would reject or silently drop a value the binding wrote:
///
/// - A `Duration` without a custom codec (the mirror holds integer milliseconds),
/// - A `#[serde(flatten)]` field (the mirror nests it under the field name),
/// - A data enum the mirror restates in another shape ([`enum_differs_on_the_wire`]). ~keep
fn differs_on_the_wire(ty: &TypeRef, api: &ApiSurface, seen: &mut AHashSet<String>) -> bool {
    match ty {
        TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => differs_on_the_wire(inner, api, seen),
        TypeRef::Map(key, value) => differs_on_the_wire(key, api, seen) || differs_on_the_wire(value, api, seen),
        TypeRef::Named(name) if seen.insert(name.clone()) => {
            let enums = || api.enums.iter().filter(|e| &e.name == name);
            if enums().any(enum_differs_on_the_wire) {
                return true;
            }
            let struct_fields = api.types.iter().filter(|t| &t.name == name).flat_map(|t| &t.fields);
            let variant_fields = enums().flat_map(|e| &e.variants).flat_map(|v| &v.fields);
            struct_fields.chain(variant_fields).any(|field| {
                field.serde_flatten || (field.serde_with.is_none() && differs_on_the_wire(&field.ty, api, seen))
            })
        }
        _ => false,
    }
}

/// A data enum's mirror is a flat class or a JSON string. It writes what core reads only when the
/// enum is untagged, a labeled string enum, or internally tagged with struct variants whose field
/// names are their wire names. ~keep
fn enum_differs_on_the_wire(enum_def: &EnumDef) -> bool {
    let has_data = enum_def.variants.iter().any(|variant| !variant.fields.is_empty());
    match serde_enum_repr(enum_def) {
        SerdeEnumRepr::Untagged => false,
        SerdeEnumRepr::Adjacent { .. } => has_data,
        SerdeEnumRepr::External => has_data && !is_labeled_string_enum(enum_def),
        SerdeEnumRepr::Internal { .. } => enum_def.variants.iter().any(|variant| {
            crate::codegen::conversions::is_tuple_variant(&variant.fields)
                || variant.fields.iter().any(|field| {
                    let wire = wire_field_name(
                        &field.name,
                        field.serde_rename.as_deref(),
                        enum_def.rename_all_fields.as_deref(),
                    );
                    wire != field.name
                })
        }),
    }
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
            walk.function.clone()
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
            .map(|walk| crate::alef_context! { name => &walk.function, lines => &walk.lines })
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
    function: String,
    lines: Vec<String>,
    children: Vec<String>,
}

/// A statement that walks the value of type `ty` at `value`, when some type in it has keys to
/// rename. `walkable` names those types; the ones used are added to `children`. ~keep
fn walk_value(ty: &TypeRef, value: &str, walkable: &AHashSet<String>, children: &mut Vec<String>) -> Option<String> {
    match ty {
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

/// The `(accepted, wire)` pairs of a struct's declared fields.
fn struct_renames(typ: &TypeDef, never_skip_cfg_field_names: &[String]) -> Vec<(String, String)> {
    let wire_name = |field: &FieldDef| {
        wire_field_name(
            &field.name,
            field.serde_rename.as_deref(),
            typ.serde_rename_all.as_deref(),
        )
    };
    let wire_names: AHashSet<String> = typ.fields.iter().map(wire_name).collect();
    let mut renames = Vec::new();
    for field in typ
        .fields
        .iter()
        .filter(|field| php_binding_keeps_field(field, never_skip_cfg_field_names))
    {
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

fn struct_walk(
    typ: &TypeDef,
    walkable: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
) -> (Vec<String>, Vec<String>) {
    let mut lines = Vec::new();
    let mut children = Vec::new();
    let renames = struct_renames(typ, never_skip_cfg_field_names);
    if !renames.is_empty() {
        let pairs: Vec<String> = renames
            .iter()
            .map(|(alias, wire)| format!("({alias:?}, {wire:?})"))
            .collect();
        lines.push(format!("rename(value, &[{}]);", pairs.join(", ")));
    }
    for field in typ.fields.iter().filter(|field| {
        php_binding_keeps_field(field, never_skip_cfg_field_names)
            && field.serde_with.is_none()
            && !ty_is_or_wraps_json(&field.ty)
    }) {
        let wire = wire_field_name(
            &field.name,
            field.serde_rename.as_deref(),
            typ.serde_rename_all.as_deref(),
        );
        lines.extend(walk_at(&wire, &field.ty, walkable, &mut children));
    }
    (lines, children)
}

/// The walk of an internally tagged enum's struct variants, whose fields sit beside the tag. No
/// other payload has keys to rename in a delegated type: an untagged one is handed to core as it is,
/// and [`enum_differs_on_the_wire`] keeps the rest out. ~keep
fn enum_walk(enum_def: &EnumDef, walkable: &AHashSet<String>) -> (Vec<String>, Vec<String>) {
    let mut children = Vec::new();
    let SerdeEnumRepr::Internal { tag } = serde_enum_repr(enum_def) else {
        return (Vec::new(), children);
    };
    let mut arms = Vec::new();
    for variant in &enum_def.variants {
        if crate::codegen::conversions::is_tuple_variant(&variant.fields) {
            continue;
        }
        let statements: Vec<String> = variant
            .fields
            .iter()
            .filter_map(|field| walk_at(&field.name, &field.ty, walkable, &mut children))
            .collect();
        if !statements.is_empty() {
            let wire = wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enum_def.serde_rename_all.as_deref(),
            );
            arms.push(format!("Some({wire:?}) => {{ {} }}", statements.join(" ")));
        }
    }
    if arms.is_empty() {
        return (Vec::new(), children);
    }
    let lines = vec![format!(
        "match value.get({tag:?}).and_then(Value::as_str).map(str::to_owned).as_deref() {{ {} _ => {{}} }}",
        arms.join(" ")
    )];
    (lines, children)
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
                let function = function_name(name);
                (
                    name.clone(),
                    KeyWalk {
                        function,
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
    use crate::core::ir::EnumVariant;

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
        let timed = config("Timed", vec![field("timeout", TypeRef::Duration)]);
        let holder = config(
            "Holder",
            vec![field(
                "timed",
                TypeRef::Vec(Box::new(TypeRef::Named("Timed".to_string()))),
            )],
        );
        assert_eq!(delegated(vec![no_serde, opaque, sanitized, timed, holder]), [""; 0]);
    }

    #[test]
    fn a_struct_reaching_a_shape_the_mirror_writes_differently_does_not_delegate() {
        let named = |name: &str| TypeRef::Named(name.to_string());
        let variant = |fields| EnumVariant {
            name: "Data".to_string(),
            is_tuple: true,
            fields,
            ..Default::default()
        };
        let tagged = |name: &str, tag: Option<&str>, content: Option<&str>| EnumDef {
            name: name.to_string(),
            serde_tag: tag.map(str::to_string),
            serde_content: content.map(str::to_string),
            variants: vec![variant(vec![
                field("_0", TypeRef::String),
                field("_1", TypeRef::String),
            ])],
            ..Default::default()
        };
        let mut flattened = field("rest", named("Leaf"));
        flattened.serde_flatten = true;
        let api = ApiSurface {
            types: vec![
                config("Flat", vec![flattened]),
                config("Internal", vec![field("e", named("InternalEnum"))]),
                config("Adjacent", vec![field("e", named("AdjacentEnum"))]),
                config("External", vec![field("e", named("ExternalEnum"))]),
                config("Holder", vec![field("inner", TypeRef::Vec(Box::new(named("Flat"))))]),
                config("Leaf", vec![field("a", TypeRef::String)]),
            ],
            enums: vec![
                tagged("InternalEnum", Some("type"), None),
                tagged("AdjacentEnum", Some("type"), Some("value")),
                tagged("ExternalEnum", None, None),
            ],
            ..Default::default()
        };
        let names: AHashSet<String> = api.types.iter().map(|typ| typ.name.clone()).collect();
        let delegated = delegated_types(&Eligibility {
            api: &api,
            exclude_types: &[],
            core_to_binding: &names,
            opaque_names: &[],
            never_skip_cfg_field_names: &[],
        });
        assert_eq!(delegated.into_iter().collect::<Vec<_>>(), ["Leaf"]);
    }

    #[test]
    fn a_duration_with_a_custom_codec_delegates() {
        let mut timeout = field("timeout", TypeRef::Duration);
        timeout.serde_with = Some("duration_ms".to_string());
        assert_eq!(delegated(vec![config("Timed", vec![timeout])]), ["Timed"]);
    }
}
