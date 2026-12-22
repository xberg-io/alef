//! Literals for a node enum the binding takes as a plain `serde_json::Value`.
//!
//! An internally tagged enum whose payloads all flatten (a chat message list, say) has no
//! `#[napi]` type: the binding deserializes the raw object. Its `.d.ts` union still declares the
//! payload members in camelCase, so copying the fixture's serde keys through fails `tsc`. Only
//! struct member names are translated: every value, map key and flattened entry reaches core as
//! JSON, so it keeps its serde form.

use super::*;
use crate::core::ir::FieldDef;
use std::collections::HashSet;

/// An object member, and the type of its value.
struct Member<'a> {
    name: String,
    ty: Option<&'a TypeRef>,
    ambiguous: bool,
}

struct Wire<'a> {
    docs_files: &'a [crate::e2e::fixture::FixtureDocsFileInput],
    type_defs: &'a [TypeDef],
    enums: &'a [EnumDef],
}

/// The literal for `value`, keyed the way the `.d.ts` union declares it. `None` for every other
/// passthrough enum shape, whose wire value must reach the binding unchanged.
pub(super) fn tagged_literal(
    value: &serde_json::Value,
    enum_def: &EnumDef,
    docs_files: &[crate::e2e::fixture::FixtureDocsFileInput],
    pointer: &str,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
) -> Option<String> {
    if !crate::backends::napi::is_fully_flattened_internal_enum(enum_def, type_defs) {
        return None;
    }
    let tag = enum_def.serde_tag.as_deref()?;
    let object = value.as_object()?;
    let tag_value = object.get(tag)?;
    let variant = enum_def.variants.iter().find(|variant| {
        tag_value.as_str()
            == Some(&crate::codegen::naming::wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enum_def.serde_rename_all.as_deref(),
            ))
    })?;
    let wire = Wire {
        docs_files,
        type_defs,
        enums,
    };
    let payload = variant.fields.first().and_then(|field| wire.struct_of(&field.ty));
    let tag_entry = format!(
        "{}: {}",
        js_object_key(&crate::codegen::json_wire_types::js_tag_key(enum_def)),
        json_to_js(tag_value)
    );
    Some(wire.object(object, payload, pointer, Some((tag, tag_entry))))
}

impl<'a> Wire<'a> {
    fn struct_of(&self, ty: &TypeRef) -> Option<&'a TypeDef> {
        match ty {
            TypeRef::Optional(inner) => self.struct_of(inner),
            TypeRef::Named(name) => self.type_defs.iter().find(|definition| definition.name == *name),
            _ => None,
        }
    }

    /// An object literal for a struct, each member once and in fixture order. `tag` is the
    /// discriminant member of a tagged payload, already rendered.
    fn object(
        &self,
        object: &serde_json::Map<String, serde_json::Value>,
        owner: Option<&'a TypeDef>,
        pointer: &str,
        tag: Option<(&str, String)>,
    ) -> String {
        let is_tag = |key: &str| tag.as_ref().is_some_and(|(tag_key, _)| *tag_key == key);
        if let Some(definition) = owner {
            let mut members = object.clone();
            members.retain(|key, _| !is_tag(key));
            let site = RefusalSite::Nested {
                via: format!("member `{pointer}`"),
            };
            refuse_undeclared_json_keys(&members, &definition.name, self.type_defs, site);
        }
        let mut needs_cast = false;
        let entries: Vec<String> = object
            .iter()
            .map(|(key, value)| match &tag {
                Some((tag_key, entry)) if tag_key == key => entry.clone(),
                _ => {
                    let child = json_pointer_child(pointer, key);
                    match owner.and_then(|definition| self.member(definition, key)) {
                        Some(member) => {
                            needs_cast |= member.ambiguous;
                            let value = self.value(value, member.ty, &child);
                            format!("{}: {value}", js_object_key(&member.name))
                        }
                        None => format!(
                            "{}: {}",
                            node_field_public_key(None, key),
                            self.value(value, None, &child)
                        ),
                    }
                }
            })
            .collect();
        let literal = if entries.is_empty() {
            "{}".to_string()
        } else {
            format!("{{ {} }}", entries.join(", "))
        };
        // The typings group flattened entries under one member, which the wire does not have, and
        // cannot name two fields that share a declared name.
        if needs_cast || owner.is_some_and(|definition| definition.fields.iter().any(|field| field.serde_flatten)) {
            format!("{literal} as never")
        } else {
            literal
        }
    }

    /// The member to write for wire key `key` of `owner`. A flattened struct contributes its own
    /// members; a flattened map keeps the key, which is data. A declared field, at any depth, wins
    /// over a map.
    fn member(&self, owner: &'a TypeDef, key: &str) -> Option<Member<'a>> {
        self.declared_member(owner, key, &mut HashSet::new())
            .or_else(|| self.catch_all_member(owner, key, &mut HashSet::new()))
    }

    fn flattened_fields(owner: &'a TypeDef) -> impl Iterator<Item = &'a FieldDef> {
        owner
            .fields
            .iter()
            .filter(|field| field.serde_flatten && !field.serde_skip)
    }

    fn flattened_structs(&self, owner: &'a TypeDef) -> impl Iterator<Item = &'a TypeDef> {
        Self::flattened_fields(owner).filter_map(|field| self.struct_of(&field.ty))
    }

    /// `visited` ends the walk at a struct that flattens itself, directly or through others.
    fn declared_member(&self, owner: &'a TypeDef, key: &str, visited: &mut HashSet<&'a str>) -> Option<Member<'a>> {
        if !visited.insert(owner.name.as_str()) {
            return None;
        }
        if let Some(field) = resolve_owner_field(Some(owner), key).filter(|field| !field.serde_flatten) {
            let (name, ambiguous) = declared_name(owner, field);
            return Some(Member {
                name,
                ty: Some(&field.ty),
                ambiguous,
            });
        }
        self.flattened_structs(owner)
            .find_map(|inner| self.declared_member(inner, key, visited))
    }

    fn catch_all_member(&self, owner: &'a TypeDef, key: &str, visited: &mut HashSet<&'a str>) -> Option<Member<'a>> {
        if !visited.insert(owner.name.as_str()) {
            return None;
        }
        let data = |ty| Member {
            name: key.to_string(),
            ty,
            ambiguous: false,
        };
        Self::flattened_fields(owner)
            .find_map(|field| {
                let ty = match &field.ty {
                    TypeRef::Optional(inner) => inner.as_ref(),
                    other => other,
                };
                match ty {
                    TypeRef::Map(_, value) => Some(data(Some(value.as_ref()))),
                    TypeRef::Json => Some(data(None)),
                    _ => None,
                }
            })
            .or_else(|| {
                self.flattened_structs(owner)
                    .find_map(|inner| self.catch_all_member(inner, key, visited))
            })
    }

    fn value(&self, value: &serde_json::Value, ty: Option<&'a TypeRef>, pointer: &str) -> String {
        if let Some(file) = self.docs_files.iter().find(|file| file.field == pointer) {
            return docs_file_expression(file);
        }
        let ty = match ty {
            Some(TypeRef::Optional(inner)) => Some(inner.as_ref()),
            other => other,
        };
        match (ty, value) {
            (_, serde_json::Value::Null) => json_to_js(value),
            (Some(TypeRef::Named(name)), _) => match (self.struct_of(&TypeRef::Named(name.clone())), value) {
                (Some(definition), serde_json::Value::Object(object)) => {
                    self.object(object, Some(definition), pointer, None)
                }
                _ => match self.enums.iter().find(|definition| definition.name == *name) {
                    Some(definition) if declares_scalars(definition, value) => json_to_js(value),
                    // The typings name the enum, whose members napi spells its own way.
                    Some(_) => format!("{} as never", json_to_js(value)),
                    None => json_to_js(value),
                },
            },
            // The typings declare a `Uint8Array`; core reads the JSON.
            (Some(TypeRef::Bytes), _) => format!("{} as never", json_to_js(value)),
            (Some(TypeRef::Vec(inner)), serde_json::Value::Array(items)) => {
                let items: Vec<String> = items
                    .iter()
                    .enumerate()
                    .map(|(index, item)| {
                        self.value(item, Some(inner), &json_pointer_child(pointer, &index.to_string()))
                    })
                    .collect();
                format!("[{}]", items.join(", "))
            }
            (Some(TypeRef::Map(_, inner)), serde_json::Value::Object(object)) => {
                let entries: Vec<String> = object
                    .iter()
                    .map(|(key, item)| {
                        let child = json_pointer_child(pointer, key);
                        format!("{}: {}", js_object_key(key), self.value(item, Some(inner), &child))
                    })
                    .collect();
                format!("{{ {} }}", entries.join(", "))
            }
            _ => json_to_js(value),
        }
    }
}

/// Whether the union the typings declare for an untagged enum already admits `value` as written.
/// Only scalars and arrays of them qualify: object members may be spelled differently there.
fn declares_scalars(definition: &EnumDef, value: &serde_json::Value) -> bool {
    definition.serde_untagged
        && definition.variants.iter().any(|variant| {
            !variant.binding_excluded
                && variant.is_tuple
                && matches!(variant.fields.as_slice(), [only] if is_scalar_literal_of(&only.ty, value))
        })
}

fn is_scalar_literal_of(ty: &TypeRef, value: &serde_json::Value) -> bool {
    use crate::core::ir::PrimitiveType;
    match (ty, value) {
        (TypeRef::Optional(inner), _) => is_scalar_literal_of(inner, value),
        (TypeRef::String | TypeRef::Char | TypeRef::Path, serde_json::Value::String(_)) => true,
        (TypeRef::Primitive(PrimitiveType::Bool), serde_json::Value::Bool(_)) => true,
        (TypeRef::Primitive(primitive), serde_json::Value::Number(_)) => *primitive != PrimitiveType::Bool,
        (TypeRef::Vec(inner), serde_json::Value::Array(items)) => {
            items.iter().all(|item| is_scalar_literal_of(inner, item))
        }
        _ => false,
    }
}

/// The member name for `field`, and whether the typings cannot express it. They declare the
/// camelCased Rust name, unless a sibling's wire name claims it, in which case the binding reads
/// the camelCased wire name instead. So does each of two fields declared under one name, which
/// the input mirror accepts for neither.
fn declared_name(owner: &TypeDef, field: &FieldDef) -> (String, bool) {
    let camel_wire = |other: &FieldDef| {
        let wire = crate::codegen::naming::wire_field_name(
            &other.name,
            other.serde_rename.as_deref(),
            owner.serde_rename_all.as_deref(),
        );
        crate::codegen::naming::apply_serde_rename_all(&wire, Some("camelCase"))
    };
    let declared = crate::codegen::naming::to_node_name(&field.name);
    let siblings = || {
        owner
            .fields
            .iter()
            .filter(|other| other.name != field.name && !other.serde_skip)
    };
    let ambiguous = siblings().any(|other| crate::codegen::naming::to_node_name(&other.name) == declared);
    if ambiguous || siblings().any(|other| camel_wire(other) == declared) {
        (camel_wire(field), ambiguous)
    } else {
        (declared, false)
    }
}
