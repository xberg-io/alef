//! `from_json` through the core type's own `Deserialize`.
//!
//! A mirror struct's derived `Deserialize` restates serde field by field and gets defaults wrong.
//! Where the core value converts back without loss, the mirror reads the core type and converts it.
//! The keys the mirror also accepted (camelCase, and the Rust name of a renamed field) are renamed
//! to the wire names first, following the types into nested structs, lists, maps and enum payloads. ~keep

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
        .filter(|typ| crate::codegen::generators::struct_mirror_deserialize_disagrees_with_core(typ))
        .filter(|typ| !loses_a_parsed_value(typ, input))
        .filter(|typ| !reaches_plain_duration(&TypeRef::Named(typ.name.clone()), input.api, &mut AHashSet::new()))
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

/// Whether reading `ty` reaches a `Duration` with serde's own `{"secs", "nanos"}` shape. The mirror
/// takes integer milliseconds there, which core would reject. ~keep
fn reaches_plain_duration(ty: &TypeRef, api: &ApiSurface, seen: &mut AHashSet<String>) -> bool {
    match ty {
        TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => reaches_plain_duration(inner, api, seen),
        TypeRef::Map(key, value) => reaches_plain_duration(key, api, seen) || reaches_plain_duration(value, api, seen),
        TypeRef::Named(name) if seen.insert(name.clone()) => {
            let struct_fields = api.types.iter().filter(|t| &t.name == name).flat_map(|t| &t.fields);
            let variant_fields = api
                .enums
                .iter()
                .filter(|e| &e.name == name)
                .flat_map(|e| &e.variants)
                .flat_map(|v| &v.fields);
            struct_fields
                .chain(variant_fields)
                .any(|field| field.serde_with.is_none() && reaches_plain_duration(&field.ty, api, seen))
        }
        _ => false,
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

/// Where the next type sits below a JSON value.
enum Step<'a> {
    /// The value itself.
    Here,
    Key(&'a str),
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

fn walk_at(step: &Step<'_>, ty: &TypeRef, walkable: &AHashSet<String>, children: &mut Vec<String>) -> Option<String> {
    match step {
        Step::Here => walk_value(ty, "value", walkable, children),
        Step::Key(key) => {
            let body = walk_value(ty, "inner", walkable, children)?;
            Some(format!("at(value, {key:?}, |inner| {{ {body} }});"))
        }
    }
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
        .filter(|field| php_binding_keeps_field(field, never_skip_cfg_field_names) && !field.serde_flatten)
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
        let step = if field.serde_flatten {
            Step::Here
        } else {
            Step::Key(&wire)
        };
        lines.extend(walk_at(&step, &field.ty, walkable, &mut children));
    }
    (lines, children)
}

/// The statements for one variant's payload, which sits at `step`.
fn variant_walk(
    enum_def: &EnumDef,
    variant: &EnumVariant,
    step: &Step<'_>,
    walkable: &AHashSet<String>,
    children: &mut Vec<String>,
) -> Vec<String> {
    if crate::codegen::conversions::is_tuple_variant(&variant.fields) {
        return match variant.fields.as_slice() {
            [payload] => walk_at(step, &payload.ty, walkable, children).into_iter().collect(),
            _ => Vec::new(),
        };
    }
    let fields: Vec<String> = variant
        .fields
        .iter()
        .filter_map(|field| {
            let wire = wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                enum_def.rename_all_fields.as_deref(),
            );
            walk_at(&Step::Key(&wire), &field.ty, walkable, children)
        })
        .collect();
    match step {
        Step::Here => fields,
        Step::Key(_) if fields.is_empty() => fields,
        Step::Key(key) => vec![format!("at(value, {key:?}, |value| {{ {} }});", fields.join(" "))],
    }
}

fn enum_walk(enum_def: &EnumDef, walkable: &AHashSet<String>) -> (Vec<String>, Vec<String>) {
    let mut children = Vec::new();
    let repr = serde_enum_repr(enum_def);
    // Core is handed an untagged payload as it is, so the mirror never accepted other keys there. ~keep
    if matches!(repr, SerdeEnumRepr::Untagged) {
        return (Vec::new(), children);
    }
    let mut arms = Vec::new();
    for variant in &enum_def.variants {
        let wire = wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            enum_def.serde_rename_all.as_deref(),
        );
        let step = match &repr {
            SerdeEnumRepr::Internal { .. } => Step::Here,
            SerdeEnumRepr::Adjacent { content, .. } => Step::Key(content),
            SerdeEnumRepr::External | SerdeEnumRepr::Untagged => Step::Key(&wire),
        };
        let statements = variant_walk(enum_def, variant, &step, walkable, &mut children);
        if !statements.is_empty() {
            arms.push((wire.clone(), statements.join(" ")));
        }
    }
    let lines = match repr.tag() {
        _ if arms.is_empty() => Vec::new(),
        Some(tag) => {
            let arms: Vec<String> = arms
                .iter()
                .map(|(wire, body)| format!("Some({wire:?}) => {{ {body} }}"))
                .collect();
            vec![format!(
                "match value.get({tag:?}).and_then(Value::as_str).map(str::to_owned).as_deref() \
                 {{ {} _ => {{}} }}",
                arms.join(" ")
            )]
        }
        None => arms.into_iter().map(|(_, body)| body).collect(),
    };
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
    fn a_duration_with_a_custom_codec_delegates() {
        let mut timeout = field("timeout", TypeRef::Duration);
        timeout.serde_with = Some("duration_ms".to_string());
        assert_eq!(delegated(vec![config("Timed", vec![timeout])]), ["Timed"]);
    }
}
