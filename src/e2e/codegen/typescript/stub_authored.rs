//! The literals a TypeScript stub returns, in the shape each bridge decodes.
//!
//! NAPI decodes JS values, naming the fields of a native DTO in camel case. The WASM bridge takes a
//! string, bool or number as it is, a bare string for an enum, and JSON text for everything else. ~keep

use serde_json::Value;

use crate::codegen::generators::trait_bridge::is_native_marshalled_type;
use crate::codegen::naming::{to_node_name, wire_field_name, wire_variant_value};
use crate::core::ir::{EnumDef, PrimitiveType, TypeDef, TypeRef};
use crate::e2e::escape::escape_js;

/// How deep a default struct fills in the required fields of the structs inside it.
const MAX_DEPTH: usize = 8;

/// The named type a return type is made of, which the test file has to import.
pub(super) fn named_leaf(return_type: &TypeRef) -> Option<&str> {
    match return_type {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => named_leaf(inner),
        _ => None,
    }
}

/// What one stub's literals are shaped by.
pub(super) struct Bridge<'a> {
    pub(super) enums: &'a [EnumDef],
    pub(super) types: &'a [TypeDef],
    /// Empty for NAPI.
    pub(super) wasm_type_prefix: &'a str,
}

impl Bridge<'_> {
    /// The authored `value`, or `None` where the method's other rules apply. `declared` is the
    /// method's annotated return type.
    pub(super) fn authored(&self, value: &Value, return_type: &TypeRef, declared: &str) -> Option<String> {
        let wasm = !self.wasm_type_prefix.is_empty();
        if let TypeRef::Named(name) = return_type
            && self.enum_named(name).is_some()
        {
            // The WASM bridge reads only a variant's name from a directly returned enum. ~keep
            if wasm && !value.is_string() {
                tracing::warn!("a WASM stub cannot return `{value}` for the enum {name}; returning the default");
                return None;
            }
            return Some(cast(value.to_string(), declared));
        }
        let inner = match return_type {
            TypeRef::Optional(inner) => inner,
            TypeRef::Vec(_) | TypeRef::Named(_) => return_type,
            TypeRef::Path | TypeRef::Char | TypeRef::Map(..) | TypeRef::Json if wasm => return_type,
            _ => return None,
        };
        let fits = match inner {
            TypeRef::String | TypeRef::Char | TypeRef::Path => value.is_string(),
            TypeRef::Primitive(PrimitiveType::Bool) => value.is_boolean(),
            TypeRef::Primitive(_) => value.is_number(),
            TypeRef::Vec(_) => value.is_array(),
            TypeRef::Map(..) => wasm && value.is_object(),
            TypeRef::Named(_) | TypeRef::Json => !value.is_null(),
            _ => false,
        };
        if !fits {
            return None;
        }
        if wasm {
            return Some(json_text(value, declared));
        }
        match named_leaf(inner) {
            Some(name) if is_native_marshalled_type(name, self.types) => Some(cast(
                super::json::json_to_js_camel_with_types(value, Some(name), self.types),
                declared,
            )),
            Some(_) => Some(cast(value.to_string(), declared)),
            None => Some(value.to_string()),
        }
    }

    /// The value of an unauthored method, where an empty string or array would not decode.
    pub(super) fn default(&self, return_type: &TypeRef, declared: &str) -> Option<String> {
        let wasm = !self.wasm_type_prefix.is_empty();
        match return_type {
            TypeRef::Named(name) if self.enum_named(name).is_some() || self.type_named(name).is_some() => {
                let value = self.zero(return_type, 0);
                Some(if wasm && self.enum_named(name).is_none() {
                    json_text(&value, declared)
                } else if wasm {
                    cast(value.to_string(), declared)
                } else {
                    cast(self.node_literal(&value, name), declared)
                })
            }
            TypeRef::Vec(_) if wasm => Some(json_text(&Value::Array(Vec::new()), declared)),
            TypeRef::Optional(_) | TypeRef::Json if wasm => Some(json_text(&Value::Null, declared)),
            TypeRef::Map(..) if wasm => Some(json_text(&Value::Object(Default::default()), declared)),
            TypeRef::Path | TypeRef::Char if wasm => Some(json_text(&Value::String(String::new()), declared)),
            _ => None,
        }
    }

    fn node_literal(&self, value: &Value, name: &str) -> String {
        if is_native_marshalled_type(name, self.types) {
            super::json::json_to_js_camel_with_types(value, Some(name), self.types)
        } else {
            value.to_string()
        }
    }

    fn enum_named(&self, name: &str) -> Option<&EnumDef> {
        self.enums.iter().find(|definition| definition.name == name)
    }

    fn type_named(&self, name: &str) -> Option<&TypeDef> {
        self.types.iter().find(|definition| definition.name == name)
    }

    /// The smallest wire value that decodes as `ty`: every field a caller must give, and no more.
    fn zero(&self, ty: &TypeRef, depth: usize) -> Value {
        match ty {
            TypeRef::String | TypeRef::Char | TypeRef::Path => Value::String(String::new()),
            TypeRef::Primitive(PrimitiveType::Bool) => Value::Bool(false),
            TypeRef::Primitive(_) | TypeRef::Duration => Value::from(0),
            TypeRef::Vec(_) | TypeRef::Bytes => Value::Array(Vec::new()),
            TypeRef::Map(..) => Value::Object(Default::default()),
            TypeRef::Named(name) => {
                if let Some(definition) = self.enum_named(name) {
                    let variants = &definition.variants;
                    let variant = variants
                        .iter()
                        .find(|v| v.fields.is_empty())
                        .or_else(|| variants.first());
                    return variant.map_or(Value::Null, |variant| {
                        Value::String(wire_variant_value(
                            &variant.name,
                            variant.serde_rename.as_deref(),
                            definition.serde_rename_all.as_deref(),
                        ))
                    });
                }
                let Some(definition) = self.type_named(name).filter(|_| depth < MAX_DEPTH) else {
                    return Value::Object(Default::default());
                };
                let native = self.wasm_type_prefix.is_empty() && is_native_marshalled_type(name, self.types);
                let fields = definition
                    .fields
                    .iter()
                    .filter(|field| !field.binding_excluded && !field.optional)
                    .filter(|field| !matches!(field.ty, TypeRef::Optional(_)))
                    .map(|field| {
                        let wire = wire_field_name(
                            &field.name,
                            field.serde_rename.as_deref(),
                            definition.serde_rename_all.as_deref(),
                        );
                        // `json_to_js_camel_with_types` finds a field by either of its names. ~keep
                        let key = if native { to_node_name(&field.name) } else { wire };
                        (key, self.zero(&field.ty, depth + 1))
                    });
                Value::Object(fields.collect())
            }
            _ => Value::Null,
        }
    }
}

fn cast(literal: String, declared: &str) -> String {
    format!("{literal} as unknown as {declared}")
}

fn json_text(value: &Value, declared: &str) -> String {
    let literal = format!("\"{}\"", escape_js(&value.to_string()));
    if declared == "string" {
        literal
    } else {
        cast(literal, declared)
    }
}
