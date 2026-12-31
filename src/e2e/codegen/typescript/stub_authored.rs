//! The literals a TypeScript stub returns, in the shape each bridge decodes.
//!
//! NAPI decodes JS values, naming the fields of a native DTO in camel case. The WASM bridge takes a
//! string, bool or number as it is, a bare string for an enum, and JSON text for everything else. ~keep

use serde_json::Value;

use crate::backends::napi::{is_tagged_data_enum, napi_field_is_optional};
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
            TypeRef::Vec(_) | TypeRef::Named(_) | TypeRef::Char | TypeRef::Duration => return_type,
            TypeRef::Path | TypeRef::Map(..) | TypeRef::Json if wasm => return_type,
            _ => return None,
        };
        let durations = match inner {
            TypeRef::Duration => Some(serde_duration(value)?),
            TypeRef::Vec(item) if **item == TypeRef::Duration => Some(Value::Array(
                value.as_array()?.iter().map(serde_duration).collect::<Option<_>>()?,
            )),
            _ => None,
        };
        let value = durations.as_ref().unwrap_or(value);
        let fits = match inner {
            TypeRef::String | TypeRef::Char | TypeRef::Path => value.is_string(),
            TypeRef::Primitive(PrimitiveType::Bool) => value.is_boolean(),
            TypeRef::Primitive(_) => value.is_number(),
            TypeRef::Vec(_) => value.is_array(),
            TypeRef::Map(..) => wasm && value.is_object(),
            TypeRef::Named(_) | TypeRef::Json | TypeRef::Duration => !value.is_null(),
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
            // The annotation counts milliseconds, the value is what serde reads. ~keep
            None if durations.is_some() => Some(cast(value.to_string(), declared)),
            None => Some(value.to_string()),
        }
    }

    /// The value of an unauthored method, where the plain default would not decode, or why none
    /// can be written and the fixture has to author it.
    pub(super) fn default(&self, return_type: &TypeRef, declared: &str) -> Option<Result<String, String>> {
        let wasm = !self.wasm_type_prefix.is_empty();
        let value = match return_type {
            TypeRef::Named(name) if self.enum_named(name).is_some() || self.type_named(name).is_some() => {
                return Some(self.zero(return_type, false, 0).map(|value| {
                    if wasm && self.enum_named(name).is_none() {
                        json_text(&value, declared)
                    } else if wasm {
                        cast(value.to_string(), declared)
                    } else {
                        cast(self.node_literal(&value, name), declared)
                    }
                }));
            }
            // NAPI reads these through serde too, so the annotation and the value differ. ~keep
            TypeRef::Duration if !wasm => {
                return Some(
                    self.zero(return_type, false, 0)
                        .map(|value| cast(value.to_string(), declared)),
                );
            }
            TypeRef::Char if !wasm => return Some(Ok("\"a\"".to_string())),
            TypeRef::Optional(_) if !wasm => return Some(Ok(cast("null".to_string(), declared))),
            _ if !wasm => return None,
            TypeRef::Vec(_) => Value::Array(Vec::new()),
            TypeRef::Optional(_) | TypeRef::Json => Value::Null,
            TypeRef::Map(..) => Value::Object(Default::default()),
            TypeRef::Path | TypeRef::Char | TypeRef::Duration => match self.zero(return_type, false, 0) {
                Ok(value) => value,
                Err(reason) => return Some(Err(reason)),
            },
            _ => return None,
        };
        Some(Ok(json_text(&value, declared)))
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
    /// `native` is whether a NAPI DTO holds it, which declares a duration as a number. Serde's
    /// tagged, data-carrying and flattened shapes are not reproduced here. ~keep
    fn zero(&self, ty: &TypeRef, native: bool, depth: usize) -> Result<Value, String> {
        Ok(match ty {
            TypeRef::String | TypeRef::Path => Value::String(String::new()),
            TypeRef::Char => Value::String("a".to_string()),
            TypeRef::Primitive(PrimitiveType::Bool) => Value::Bool(false),
            TypeRef::Primitive(_) => Value::from(0),
            TypeRef::Duration if native => Value::from(0),
            TypeRef::Duration => serde_json::json!({ "secs": 0, "nanos": 0 }),
            TypeRef::Vec(_) | TypeRef::Bytes => Value::Array(Vec::new()),
            TypeRef::Map(..) => Value::Object(Default::default()),
            TypeRef::Named(name) => match self.enum_named(name) {
                Some(definition) => self.fieldless_variant(definition, native)?,
                None => self.zero_struct(name, depth)?,
            },
            _ => Value::Null,
        })
    }

    /// The wire name of the variant serde reads from a bare string: the first one without fields of
    /// an externally tagged enum. A NAPI DTO holds a data enum as an object, not a string. ~keep
    fn fieldless_variant(&self, definition: &EnumDef, native: bool) -> Result<Value, String> {
        let bare = definition.serde_tag.is_none()
            && !definition.serde_untagged
            && !(native && is_tagged_data_enum(definition, self.types));
        let Some(variant) = definition.variants.iter().find(|v| bare && v.fields.is_empty()) else {
            return Err(format!("the enum {} is tagged or carries data", definition.name));
        };
        Ok(Value::String(wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            definition.serde_rename_all.as_deref(),
        )))
    }

    fn zero_struct(&self, name: &str, depth: usize) -> Result<Value, String> {
        let Some(definition) = self.type_named(name).filter(|_| depth < MAX_DEPTH) else {
            return Err(format!("the fields of {name} are not known"));
        };
        let native = self.wasm_type_prefix.is_empty() && is_native_marshalled_type(name, self.types);
        let fields = definition
            .fields
            .iter()
            .filter(|field| !field.binding_excluded && !field.optional)
            .filter(|field| !matches!(field.ty, TypeRef::Optional(_)))
            // The NAPI DTO says what a JS object must give; otherwise serde does. ~keep
            .filter(|field| {
                if native {
                    !napi_field_is_optional(field, definition, self.enums)
                } else {
                    !definition.serde_container_default && field.default.is_none() && !field.serde_skip
                }
            })
            .map(|field| {
                if field.serde_flatten {
                    return Err(format!("{name}.{} is flattened", field.name));
                }
                let wire = wire_field_name(
                    &field.name,
                    field.serde_rename.as_deref(),
                    definition.serde_rename_all.as_deref(),
                );
                // `json_to_js_camel_with_types` finds a field by either of its names. ~keep
                let key = if native { to_node_name(&field.name) } else { wire };
                Ok((key, self.zero(&field.ty, native, depth + 1)?))
            });
        Ok(Value::Object(fields.collect::<Result<_, String>>()?))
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

/// An authored duration, milliseconds or serde's `{secs, nanos}`, in the form serde reads.
fn serde_duration(value: &Value) -> Option<Value> {
    let (secs, nanos) = match value.as_u64() {
        Some(millis) => (millis / 1_000, millis % 1_000 * 1_000_000),
        None => (value.get("secs")?.as_u64()?, value.get("nanos")?.as_u64()?),
    };
    Some(serde_json::json!({ "secs": secs, "nanos": nanos }))
}

#[cfg(test)]
mod tests {
    use super::super::emit_test_backend;
    use crate::core::config::TraitBridgeConfig;
    use crate::core::ir::{EnumDef, EnumVariant, FieldDef, MethodDef, TypeDef, TypeRef};
    use crate::e2e::fixture::Fixture;

    fn field(name: &str, ty: TypeRef) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            ..FieldDef::default()
        }
    }

    fn document(name: &str, fields: Vec<FieldDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            has_serde: true,
            fields,
            ..TypeDef::default()
        }
    }

    fn named(name: &str) -> TypeRef {
        TypeRef::Named(name.to_string())
    }

    /// The stub for one `probe` method returning `return_type`.
    fn stub(return_type: TypeRef, authored: &str, prefix: &str) -> String {
        let variant = |name: &str, fields: Vec<FieldDef>| EnumVariant {
            name: name.to_string(),
            fields,
            ..EnumVariant::default()
        };
        let enums = [
            EnumDef {
                name: "Tagged".to_string(),
                serde_tag: Some("kind".to_string()),
                variants: vec![variant("Empty", Vec::new())],
                ..EnumDef::default()
            },
            EnumDef {
                name: "Data".to_string(),
                variants: vec![
                    variant("Empty", Vec::new()),
                    variant("Text", vec![field("0", TypeRef::String)]),
                ],
                ..EnumDef::default()
            },
            EnumDef {
                name: "Payload".to_string(),
                variants: vec![variant("Text", vec![field("0", TypeRef::String)])],
                ..EnumDef::default()
            },
        ];
        let flattened = FieldDef {
            serde_flatten: true,
            ..field("inner", named("Simple"))
        };
        let types = [
            document(
                "Simple",
                vec![field("grade", TypeRef::Char), field("timeout", TypeRef::Duration)],
            ),
            document("Flat", vec![flattened]),
            document("Holder", vec![field("mode", named("Tagged"))]),
            TypeDef {
                has_default: true,
                serde_container_default: true,
                ..document("Defaulted", vec![field("mode", named("Tagged"))])
            },
            document(
                "Omitted",
                vec![
                    FieldDef {
                        default: Some("/* serde(default) */".to_string()),
                        ..field("mode", named("Tagged"))
                    },
                    FieldDef {
                        serde_skip: true,
                        ..field("cache", named("Tagged"))
                    },
                    field("grade", TypeRef::Char),
                ],
            ),
        ];
        let method = MethodDef {
            name: "probe".to_string(),
            return_type,
            ..MethodDef::default()
        };
        let fixture: Fixture = serde_json::from_str(&format!(
            r#"{{"id":"one","description":"one","input":{{"backend":{{{authored}}}}}}}"#
        ))
        .expect("fixture");
        let bridge = TraitBridgeConfig {
            trait_name: "Backend".to_string(),
            ..TraitBridgeConfig::default()
        };
        emit_test_backend(&bridge, &[&method], &fixture, &enums, &types, prefix).setup_block
    }

    #[test]
    fn a_default_char_and_duration_decode() {
        let node = stub(named("Simple"), "", "");
        assert!(node.contains(r#"grade: "a""#), "{node}");
        assert!(node.contains("timeout: 0"), "{node}");
        let wasm = stub(named("Simple"), "", "Wasm");
        assert!(wasm.contains(r#"\"grade\":\"a\""#), "{wasm}");
        assert!(wasm.contains(r#"\"secs\":0"#), "{wasm}");
        let letter = stub(TypeRef::Char, "", "Wasm");
        assert!(letter.contains(r#"return "\"a\"""#), "{letter}");
    }

    #[test]
    fn a_shape_with_no_certain_default_must_be_authored() {
        for prefix in ["", "Wasm"] {
            for name in ["Tagged", "Payload", "Flat", "Holder"] {
                let source = stub(named(name), "", prefix);
                assert!(
                    source.contains(r#"{ throw new Error("author input.backend.probe"#),
                    "{prefix}{name}: {source}"
                );
            }
            let source = stub(named("Flat"), r#""probe":{"grade":"b"}"#, prefix);
            assert!(!source.contains("throw"), "{prefix}: {source}");
        }
    }

    #[test]
    fn a_field_serde_never_needs_is_left_out() {
        for prefix in ["", "Wasm"] {
            let source = stub(named("Defaulted"), "", prefix);
            assert!(
                !source.contains("throw") && !source.contains("mode"),
                "{prefix}: {source}"
            );
        }
        let source = stub(named("Omitted"), "", "Wasm");
        assert!(source.contains(r#"return "{\"grade\":\"a\"}""#), "{source}");
    }

    #[test]
    fn a_fieldless_variant_of_an_externally_tagged_enum_is_its_default() {
        for prefix in ["", "Wasm"] {
            let source = stub(named("Data"), "", prefix);
            assert!(source.contains(r#"return "Empty" as unknown as"#), "{prefix}: {source}");
        }
    }

    #[test]
    fn a_napi_duration_is_a_number_that_serde_still_reads() {
        let direct = stub(TypeRef::Duration, "", "");
        assert!(
            direct.contains(r#"probe(): number { return {"nanos":0,"secs":0} as unknown as number; }"#),
            "{direct}"
        );
        let optional = stub(TypeRef::Optional(Box::new(TypeRef::Duration)), "", "");
        assert!(
            optional.contains("probe(): number { return null as unknown as number; }"),
            "{optional}"
        );
        let list = stub(TypeRef::Vec(Box::new(TypeRef::Duration)), "", "");
        assert!(list.contains("probe(): Array<number> { return []; }"), "{list}");
        let letter = stub(TypeRef::Char, "", "");
        assert!(letter.contains(r#"probe(): string { return "a"; }"#), "{letter}");
    }

    #[test]
    fn an_authored_char_wins_over_the_default() {
        let node = stub(TypeRef::Char, r#""probe":"z""#, "");
        assert!(node.contains(r#"probe(): string { return "z"; }"#), "{node}");
        let wasm = stub(TypeRef::Char, r#""probe":"z""#, "Wasm");
        assert!(wasm.contains(r#"return "\"z\"""#), "{wasm}");
    }

    /// A number is milliseconds, as the NAPI declarations count a duration.
    #[test]
    fn an_authored_duration_reaches_both_bridges_as_serde_reads_it() {
        let optional = || TypeRef::Optional(Box::new(TypeRef::Duration));
        let list = TypeRef::Vec(Box::new(TypeRef::Duration));
        let read = r#"{"nanos":500000000,"secs":1}"#;
        for authored in [r#""probe":1500"#, r#""probe":{"secs":1,"nanos":500000000}"#] {
            for return_type in [TypeRef::Duration, optional()] {
                let node = stub(return_type.clone(), authored, "");
                assert!(node.contains(&format!("return {read} as unknown as number;")), "{node}");
                let wasm = stub(return_type, authored, "Wasm");
                assert!(wasm.contains(&read.replace('"', "\\\"")), "{wasm}");
            }
        }
        let node = stub(list, r#""probe":[1500]"#, "");
        assert!(
            node.contains(&format!("return [{read}] as unknown as Array<number>;")),
            "{node}"
        );
    }
}
