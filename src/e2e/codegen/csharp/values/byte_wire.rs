//! Fixture JSON as `System.Text.Json` can read it into the binding's records.
//!
//! A fixture writes `Vec<u8>` as an array of integers, as serde does. A `byte[]` property reads a
//! Base64 string: always for a field Rust encodes that way, and also under the binding's integer
//! array converter, so Base64 is the one form every byte property accepts.

use crate::core::ir::{EnumDef, TypeDef, TypeRef};
use base64::Engine;
use heck::ToSnakeCase;
use serde_json::Value;

/// The IR types a fixture value is walked against.
#[derive(Clone, Copy)]
pub(crate) struct ByteWire<'a> {
    pub type_defs: &'a [TypeDef],
    pub enums: &'a [EnumDef],
}

impl ByteWire<'_> {
    /// `value` with every byte field of the IR type `type_name` written as Base64. A list is
    /// read as a list of that type. Anything that is not a byte array is returned unchanged, so
    /// a deliberately invalid input still reaches the binding.
    pub(crate) fn named(self, value: &Value, type_name: &str) -> Value {
        let mut encoded = value.clone();
        self.visit_named(&mut encoded, type_name);
        encoded
    }

    fn visit(self, value: &mut Value, ty: &TypeRef) {
        match ty {
            TypeRef::Bytes => {
                if let Some(bytes) = byte_array(value) {
                    *value = Value::String(base64::engine::general_purpose::STANDARD.encode(bytes));
                }
            }
            TypeRef::Optional(inner) => self.visit(value, inner),
            TypeRef::Vec(inner) => {
                for item in value.as_array_mut().into_iter().flatten() {
                    self.visit(item, inner);
                }
            }
            TypeRef::Map(_, inner) => {
                for item in value.as_object_mut().into_iter().flat_map(|object| object.values_mut()) {
                    self.visit(item, inner);
                }
            }
            TypeRef::Named(name) => self.visit_named(value, name),
            _ => {}
        }
    }

    fn visit_named(self, value: &mut Value, type_name: &str) {
        if let Value::Array(items) = value {
            for item in items {
                self.visit_named(item, type_name);
            }
            return;
        }
        if let Some(type_def) = self.type_defs.iter().find(|type_def| type_def.name == type_name) {
            self.visit_fields(value, &type_def.fields);
        } else if let Some(enum_def) = self.enums.iter().find(|enum_def| enum_def.name == type_name) {
            // Which variant the value is does not matter: a field is re-encoded only where a
            // variant declares bytes under that name and the value is a byte array.
            for variant in &enum_def.variants {
                let payload = match enum_def.serde_content.as_deref() {
                    Some(content) => value.get_mut(content),
                    None if enum_def.serde_tag.is_some() || enum_def.serde_untagged => Some(&mut *value),
                    None => value.as_object_mut().and_then(|object| {
                        object
                            .iter_mut()
                            .find(|(key, _)| key.to_snake_case() == variant.name.to_snake_case())
                            .map(|(_, payload)| payload)
                    }),
                };
                let Some(payload) = payload else { continue };
                match variant.fields.as_slice() {
                    [newtype] if variant.is_tuple => self.visit(payload, &newtype.ty),
                    fields => self.visit_fields(payload, fields),
                }
            }
        }
    }

    fn visit_fields(self, value: &mut Value, fields: &[crate::core::ir::FieldDef]) {
        let Some(object) = value.as_object_mut() else { return };
        for (key, item) in object {
            let field = fields
                .iter()
                .find(|field| field.serde_rename.as_deref() == Some(key.as_str()) || field.name == key.to_snake_case());
            if let Some(field) = field {
                self.visit(item, &field.ty);
            }
        }
    }
}

/// The bytes of a JSON array of integers in `0..=255`, including the empty array.
pub(crate) fn byte_array(value: &Value) -> Option<Vec<u8>> {
    value
        .as_array()?
        .iter()
        .map(|item| item.as_u64().and_then(|n| u8::try_from(n).ok()))
        .collect()
}
