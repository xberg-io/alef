//! JSON documents the PHP `from_json` accepts.
//!
//! `from_json` reads the core type, so a document has to name every key serde requires. A fixture
//! states only what it cares about; the rest is filled from the core `Default` where alef read its
//! value, and generation fails where it did not. ~keep

use crate::core::ir::{CoreWrapper, DefaultValue, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef};
use crate::e2e::fixture::Fixture;
use heck::ToLowerCamelCase;
use serde_json::{Map, Value};

/// `value` completed into a document `{type_name}::from_json` accepts. The error names the keys
/// that have no known value.
pub(super) fn complete(
    type_name: &str,
    value: &Value,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
) -> Result<Value, Vec<String>> {
    Completion {
        type_defs,
        enums,
        stand_in: false,
    }
    .run(type_name, value)
}

/// The document a test double returns. The fixture authors what it asserts; any other required key
/// takes the core default, or its type's zero, since no behaviour of the library reads it here. ~keep
pub(super) fn complete_stand_in(
    type_name: &str,
    value: &Value,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
    fixture: &Fixture,
) -> Value {
    let completion = Completion {
        type_defs,
        enums,
        stand_in: true,
    };
    or_panic(completion.run(type_name, value), type_name, value, fixture)
}

/// [`complete`], stopping generation when it cannot. A fixture that expects an error keeps its
/// document as authored, which may be the error it is about.
pub(super) fn complete_or_panic(
    type_name: &str,
    value: &Value,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
    fixture: &Fixture,
) -> Value {
    or_panic(complete(type_name, value, type_defs, enums), type_name, value, fixture)
}

fn or_panic(completed: Result<Value, Vec<String>>, type_name: &str, value: &Value, fixture: &Fixture) -> Value {
    match completed {
        Ok(completed) => completed,
        Err(_) if fixture.assertions.iter().any(|a| a.assertion_type == "error") => value.clone(),
        Err(unknown) => panic!(
            "PHP e2e generator: fixture `{}` builds `{type_name}` with `from_json`, which requires {} and has no \
             default alef can read; set them in the fixture input",
            fixture.id,
            unknown.join(", ")
        ),
    }
}

/// Whether the binding's `from_json` for `typ` reads the core type's derived wire shape.
fn reads_derived_core_shape(typ: &TypeDef, type_defs: &[TypeDef]) -> bool {
    let opaque: Vec<String> = type_defs
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    typ.has_serde
        && !typ.is_trait
        && !typ.is_opaque
        && typ.serde_container_conversion == Default::default()
        && !typ.fields.iter().any(|field| {
            (field.sanitized && field.core_wrapper != CoreWrapper::Cow)
                || crate::codegen::generators::structs::field_references_opaque_type(&field.ty, &opaque)
        })
}

#[derive(Clone, Copy)]
struct Completion<'a> {
    type_defs: &'a [TypeDef],
    enums: &'a [EnumDef],
    stand_in: bool,
}

impl Completion<'_> {
    fn run(self, type_name: &str, value: &Value) -> Result<Value, Vec<String>> {
        let mut completed = value.clone();
        let mut unknown = Vec::new();
        self.complete_struct(type_name, &mut completed, &mut unknown);
        if unknown.is_empty() {
            Ok(completed)
        } else {
            Err(unknown)
        }
    }

    fn complete_struct(self, type_name: &str, value: &mut Value, unknown: &mut Vec<String>) {
        let Some(typ) = self.type_defs.iter().find(|t| t.name == type_name) else {
            return;
        };
        let Some(object) = value.as_object_mut() else {
            return;
        };
        if reads_derived_core_shape(typ, self.type_defs) {
            self.complete_object(typ, object, unknown);
        }
    }

    fn complete_object(self, typ: &TypeDef, object: &mut Map<String, Value>, unknown: &mut Vec<String>) {
        let type_defs = self.type_defs;
        for field in typ
            .fields
            .iter()
            .filter(|field| !field.serde_skip && field.cfg.is_none())
        {
            if field.serde_flatten {
                // A flattened struct reads its keys from this object. ~keep
                if let TypeRef::Named(name) = &field.ty
                    && let Some(inner) = type_defs.iter().find(|t| &t.name == name)
                {
                    self.complete_object(inner, object, unknown);
                }
                continue;
            }
            if let Some(key) = present_key(typ, field, object) {
                if let Some(inner) = object.get_mut(&key) {
                    self.complete_nested(&field.ty, inner, unknown);
                }
                continue;
            }
            let custom = typ
                .serde_deserialization
                .custom_deserialize_fields
                .contains(&field.name);
            // serde reads an absent `Option` as `None` unless the field has its own reader. ~keep
            if typ.serde_container_default || field.default.is_some() || (field.optional && !custom) {
                continue;
            }
            let default = if field.optional {
                Some(Value::Null)
            } else if custom {
                // Its reader decides the wire shape, which the IR does not record. ~keep
                None
            } else {
                let core = typ.has_default.then(|| self.default_value(field)).flatten();
                core.or_else(|| self.stand_in.then(|| self.empty_value(&field.ty)).flatten())
            };
            match default {
                Some(default) => {
                    object.insert(field.name.clone(), default);
                }
                None => unknown.push(format!("`{}.{}`", typ.name, field.name)),
            }
        }
    }

    fn complete_nested(self, ty: &TypeRef, value: &mut Value, unknown: &mut Vec<String>) {
        match ty {
            TypeRef::Named(name) => self.complete_struct(name, value, unknown),
            TypeRef::Optional(inner) => self.complete_nested(inner, value, unknown),
            TypeRef::Vec(inner) => {
                for item in value.as_array_mut().into_iter().flatten() {
                    self.complete_nested(inner, item, unknown);
                }
            }
            TypeRef::Map(_, inner) => {
                for item in value.as_object_mut().into_iter().flat_map(Map::values_mut) {
                    self.complete_nested(inner, item, unknown);
                }
            }
            _ => {}
        }
    }

    /// The value the core `Default` gives `field`, where alef knows it.
    fn default_value(self, field: &FieldDef) -> Option<Value> {
        match field.typed_default.as_ref()? {
            DefaultValue::EnumVariant(path) => {
                let TypeRef::Named(name) = &field.ty else { return None };
                let definition = self.enums.iter().find(|e| &e.name == name)?;
                let variant_name = path.rsplit("::").next()?;
                let variant = definition.variants.iter().find(|v| v.name == variant_name)?;
                self.variant_value(definition, variant)
            }
            DefaultValue::Empty => self.empty_value(&field.ty),
            // The unit of a `Duration` literal is not recorded. ~keep
            _ if field.ty == TypeRef::Duration => None,
            literal => literal_value(literal),
        }
    }

    /// The wire form of the type's own zero.
    fn empty_value(self, ty: &TypeRef) -> Option<Value> {
        match ty {
            TypeRef::Primitive(PrimitiveType::Bool) => Some(Value::from(false)),
            TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => Some(Value::from(0.0)),
            TypeRef::Primitive(_) | TypeRef::Duration => Some(Value::from(0)),
            TypeRef::String | TypeRef::Path => Some(Value::from("")),
            TypeRef::Vec(_) | TypeRef::Bytes => Some(Value::Array(Vec::new())),
            TypeRef::Map(_, _) => Some(Value::Object(Map::new())),
            TypeRef::Json | TypeRef::Optional(_) => Some(Value::Null),
            TypeRef::Named(name) if self.enums.iter().any(|e| &e.name == name) => {
                let definition = self.enums.iter().find(|e| &e.name == name)?;
                let marked = definition.variants.iter().find(|v| v.is_default);
                // A test double may answer with any variant; a unit one needs nothing further. ~keep
                let any = || {
                    let unit = definition.variants.iter().find(|v| v.fields.is_empty());
                    unit.or_else(|| definition.variants.first())
                };
                let variant = marked.or_else(|| self.stand_in.then(any).flatten())?;
                self.variant_value(definition, variant)
            }
            TypeRef::Named(name)
                if self
                    .type_defs
                    .iter()
                    .any(|t| &t.name == name && (self.stand_in || t.has_default)) =>
            {
                self.run(name, &Value::Object(Map::new())).ok()
            }
            _ => None,
        }
    }

    /// The wire form of one variant. A variant with data is only built for a test double.
    fn variant_value(self, definition: &EnumDef, variant: &EnumVariant) -> Option<Value> {
        if !definition.has_serde || variant.originally_had_data_fields {
            return None;
        }
        let name = crate::codegen::naming::wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            definition.serde_rename_all.as_deref(),
        );
        let payload = match variant.fields.as_slice() {
            [] => None,
            _ if !self.stand_in => return None,
            [field] if variant.is_tuple => Some(self.empty_value(&field.ty)?),
            fields if variant.is_tuple => {
                let items: Option<Vec<Value>> = fields.iter().map(|f| self.empty_value(&f.ty)).collect();
                Some(Value::Array(items?))
            }
            fields => {
                let entries: Option<Map<String, Value>> = fields
                    .iter()
                    .map(|f| {
                        let key = crate::codegen::naming::wire_field_name(
                            &f.name,
                            f.serde_rename.as_deref(),
                            definition.rename_all_fields.as_deref(),
                        );
                        Some((key, self.empty_value(&f.ty)?))
                    })
                    .collect();
                Some(Value::Object(entries?))
            }
        };
        let single = |key: &str, value: Value| Value::Object(Map::from_iter([(key.to_string(), value)]));
        if definition.serde_untagged {
            return Some(payload.unwrap_or(Value::Null));
        }
        match (&definition.serde_tag, &definition.serde_content, payload) {
            (None, _, None) => Some(Value::from(name)),
            (None, _, Some(payload)) => Some(single(&name, payload)),
            (Some(tag), _, None) => Some(single(tag, Value::from(name))),
            (Some(tag), Some(content), Some(payload)) => Some(Value::Object(Map::from_iter([
                (tag.clone(), Value::from(name)),
                (content.clone(), payload),
            ]))),
            // An internally tagged payload carries the tag among its own keys. ~keep
            (Some(tag), None, Some(Value::Object(mut entries))) => {
                entries.insert(tag.clone(), Value::from(name));
                Some(Value::Object(entries))
            }
            (Some(_), None, Some(_)) => None,
        }
    }
}

/// The key under which the document already gives `field`.
fn present_key(typ: &TypeDef, field: &FieldDef, object: &Map<String, Value>) -> Option<String> {
    let wire = crate::codegen::naming::wire_field_name(
        &field.name,
        field.serde_rename.as_deref(),
        typ.serde_rename_all.as_deref(),
    );
    let aliases = typ.serde_deserialization.field_aliases.get(&field.name);
    [field.name.clone(), field.name.to_lower_camel_case(), wire]
        .into_iter()
        .chain(field.serde_rename.clone())
        .chain(aliases.into_iter().flatten().cloned())
        .find(|key| object.contains_key(key))
}

fn literal_value(literal: &DefaultValue) -> Option<Value> {
    match literal {
        DefaultValue::BoolLiteral(value) => Some(Value::from(*value)),
        DefaultValue::IntLiteral(value) => Some(Value::from(*value)),
        DefaultValue::FloatLiteral(value) => Some(Value::from(*value)),
        DefaultValue::StringLiteral(value) => Some(Value::from(value.as_str())),
        DefaultValue::ListLiteral(items) => items
            .iter()
            .map(literal_value)
            .collect::<Option<Vec<_>>>()
            .map(Value::from),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Completion, complete};
    use crate::core::ir::{DefaultValue, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef};
    use serde_json::json;

    fn field(name: &str, ty: TypeRef, typed_default: Option<DefaultValue>) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            typed_default,
            ..Default::default()
        }
    }

    fn limits(has_default: bool) -> TypeDef {
        let number = TypeRef::Primitive(PrimitiveType::U32);
        TypeDef {
            name: "Limits".to_string(),
            has_serde: true,
            has_default,
            fields: vec![
                field("max_depth", number.clone(), Some(DefaultValue::IntLiteral(5))),
                field("label", TypeRef::String, Some(DefaultValue::Empty)),
                FieldDef {
                    optional: true,
                    ..field("page_size", number, None)
                },
            ],
            ..Default::default()
        }
    }

    #[test]
    fn required_keys_take_the_value_of_the_core_default() {
        let types = [limits(true)];

        assert_eq!(
            complete("Limits", &json!({}), &types, &[]),
            Ok(json!({ "max_depth": 5, "label": "" }))
        );
        assert_eq!(
            complete("Limits", &json!({ "maxDepth": 1 }), &types, &[]),
            Ok(json!({ "maxDepth": 1, "label": "" }))
        );
    }

    #[test]
    fn a_required_key_without_a_known_default_is_reported() {
        assert_eq!(
            complete("Limits", &json!({ "label": "x" }), &[limits(false)], &[]),
            Err(vec!["`Limits.max_depth`".to_string()])
        );
    }

    #[test]
    fn a_container_default_needs_no_keys() {
        let typ = TypeDef {
            serde_container_default: true,
            ..limits(true)
        };

        assert_eq!(complete("Limits", &json!({}), &[typ], &[]), Ok(json!({})));
    }

    fn mode() -> EnumDef {
        let variant = |name: &str, is_default| EnumVariant {
            name: name.to_string(),
            is_default,
            ..Default::default()
        };
        EnumDef {
            name: "Mode".to_string(),
            has_serde: true,
            has_default: true,
            serde_rename_all: Some("snake_case".to_string()),
            variants: vec![variant("VeryFast", false), variant("VerySafe", true)],
            ..Default::default()
        }
    }

    fn runner(fields: Vec<FieldDef>) -> TypeDef {
        TypeDef {
            name: "Runner".to_string(),
            has_serde: true,
            has_default: true,
            fields,
            ..Default::default()
        }
    }

    #[test]
    fn a_required_enum_key_takes_the_wire_name_of_its_default_variant() {
        let mode_ref = TypeRef::Named("Mode".to_string());
        let named = DefaultValue::EnumVariant("Mode::VeryFast".to_string());
        let types = [runner(vec![
            field("derived", mode_ref.clone(), Some(DefaultValue::Empty)),
            field("named", mode_ref, Some(named)),
        ])];

        assert_eq!(
            complete("Runner", &json!({}), &types, &[mode()]),
            Ok(json!({ "derived": "very_safe", "named": "very_fast" }))
        );
        let tagged = EnumDef {
            serde_tag: Some("kind".to_string()),
            ..mode()
        };
        assert_eq!(
            complete("Runner", &json!({}), &types, &[tagged]),
            Ok(json!({ "derived": { "kind": "very_safe" }, "named": { "kind": "very_fast" } }))
        );
    }

    #[test]
    fn a_test_double_fills_an_enum_without_a_default_with_one_of_its_variants() {
        let types = [TypeDef {
            has_default: false,
            ..runner(vec![field("mode", TypeRef::Named("Mode".to_string()), None)])
        }];
        let sized = EnumDef {
            has_default: false,
            variants: vec![EnumVariant {
                name: "Sized".to_string(),
                fields: vec![field("width", TypeRef::Primitive(PrimitiveType::U32), None)],
                ..Default::default()
            }],
            ..mode()
        };
        let stand_in = |enums: &[EnumDef]| {
            Completion {
                type_defs: &types,
                enums,
                stand_in: true,
            }
            .run("Runner", &json!({}))
        };

        assert_eq!(stand_in(&[mode()]), Ok(json!({ "mode": "very_safe" })));
        assert_eq!(stand_in(&[sized]), Ok(json!({ "mode": { "sized": { "width": 0 } } })));
    }

    #[test]
    fn a_required_key_with_its_own_reader_is_not_guessed() {
        let mut typ = runner(vec![field("delay", TypeRef::Duration, Some(DefaultValue::Empty))]);
        typ.serde_deserialization
            .custom_deserialize_fields
            .insert("delay".to_string());

        assert_eq!(
            complete("Runner", &json!({}), &[typ], &[]),
            Err(vec!["`Runner.delay`".to_string()])
        );
    }
}
