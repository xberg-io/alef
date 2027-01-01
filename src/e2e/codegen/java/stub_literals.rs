//! The body of a Java stub method: the value a fixture authors, or a default Java can build.

use std::collections::HashSet;

use serde_json::Value;

use super::values::java_string_literal;
use crate::core::ir::{EnumDef, MethodDef, PrimitiveType, TypeRef};
use crate::e2e::codegen::stub_returns;

/// What a stub's values are spelled against.
pub(super) struct StubTypes<'a> {
    pub(super) binding_pkg: &'a str,
    pub(super) excluded_types: &'a HashSet<&'a str>,
    pub(super) opaque_types: &'a HashSet<String>,
    pub(super) enums: &'a [EnumDef],
}

impl StubTypes<'_> {
    fn qualified(&self, name: &str) -> String {
        if self.binding_pkg.is_empty() {
            name.to_string()
        } else {
            format!("{}.{name}", self.binding_pkg)
        }
    }

    fn json_call(&self, value: &Value, class: &str) -> String {
        let json_util = self.qualified("JsonUtil");
        format!(
            "{json_util}.fromJson({}, {class}.class)",
            java_string_literal(&value.to_string())
        )
    }

    /// The expression for a method without an authored value, or why the fixture must author one.
    /// `scalar_default` answers for every type that is not a struct or enum of the binding.
    pub(super) fn default(
        &self,
        method: &MethodDef,
        fixture_id: &str,
        scalar_default: impl FnOnce() -> String,
    ) -> Result<String, String> {
        match &method.return_type {
            TypeRef::Named(name) if !self.excluded_types.contains(name.as_str()) => {
                match stub_returns::default_variant(self.enums, name) {
                    Some(variant) => Ok(self.json_call(&Value::String(variant), &self.qualified(name))),
                    None => Err(stub_returns::must_author("java", fixture_id, &method.name)),
                }
            }
            _ => Ok(scalar_default()),
        }
    }

    /// `value` as an expression of the Java type the interface declares for `ty`.
    pub(super) fn literal(&self, value: &Value, ty: &TypeRef) -> Option<String> {
        Some(match ty {
            TypeRef::Optional(_) if value.is_null() => "null".to_string(),
            TypeRef::Optional(inner) => self.literal(value, inner)?,
            // The interface takes an excluded type as its JSON text.
            TypeRef::Named(name) if self.excluded_types.contains(name.as_str()) => {
                java_string_literal(&value.to_string())
            }
            TypeRef::Named(name) if self.opaque_types.contains(name) || value.is_null() => return None,
            TypeRef::Named(name) => self.json_call(value, &self.qualified(name)),
            TypeRef::Json => self.json_call(value, "Object"),
            TypeRef::String | TypeRef::Char => java_string_literal(value.as_str()?),
            TypeRef::Path => format!("java.nio.file.Path.of({})", java_string_literal(value.as_str()?)),
            TypeRef::Duration => format!("{}L", value.as_u64()?),
            TypeRef::Primitive(primitive) => primitive_literal(value, primitive)?,
            TypeRef::Bytes => match value.as_str() {
                Some(text) => format!(
                    "{}.getBytes(java.nio.charset.StandardCharsets.UTF_8)",
                    java_string_literal(text)
                ),
                None => {
                    let bytes: Option<Vec<String>> = value
                        .as_array()?
                        .iter()
                        .map(|byte| Some(format!("(byte) {}", byte.as_u64()?)))
                        .collect();
                    format!("new byte[] {{{}}}", bytes?.join(", "))
                }
            },
            TypeRef::Vec(inner) => {
                let items: Option<Vec<String>> =
                    value.as_array()?.iter().map(|item| self.literal(item, inner)).collect();
                format!("java.util.List.of({})", items?.join(", "))
            }
            TypeRef::Map(key, item) => {
                if **key != TypeRef::String {
                    return None;
                }
                let entries: Option<Vec<String>> = value
                    .as_object()?
                    .iter()
                    .map(|(name, entry)| {
                        let entry = self.literal(entry, item)?;
                        Some(format!("java.util.Map.entry({}, {entry})", java_string_literal(name)))
                    })
                    .collect();
                format!("java.util.Map.ofEntries({})", entries?.join(", "))
            }
            TypeRef::Unit => return None,
        })
    }
}

fn primitive_literal(value: &Value, primitive: &PrimitiveType) -> Option<String> {
    use PrimitiveType as P;
    let integer = || {
        value
            .as_i64()
            .map(|number| number.to_string())
            .or_else(|| value.as_u64().map(|number| number.to_string()))
    };
    Some(match primitive {
        P::Bool => value.as_bool()?.to_string(),
        P::U8 | P::I8 => format!("(byte) {}", integer()?),
        P::U16 | P::I16 => format!("(short) {}", integer()?),
        P::U32 | P::I32 => integer()?,
        P::U64 | P::I64 | P::Usize | P::Isize => format!("{}L", integer()?),
        P::F32 => format!("{}f", value.as_f64()?),
        P::F64 => format!("{}d", value.as_f64()?),
    })
}

/// Indent the blocks of the `try`/`finally` that runs a test's teardown also when an assertion
/// before it throws. The template writes both markers at eight spaces, and a body may close a
/// stub class at that depth too.
pub(super) fn indent_guarded_blocks(rendered: &str) -> String {
    let (mut in_try, mut in_finally) = (false, false);
    let mut out = String::with_capacity(rendered.len());
    let lines: Vec<&str> = rendered.split_inclusive('\n').collect();
    let last_close = lines.iter().rposition(|line| line.trim_end() == "        }");
    for (index, line) in lines.iter().enumerate() {
        let text = line.trim_end();
        if text == "        } finally {" {
            (in_try, in_finally) = (false, true);
        } else if in_finally && Some(index) == last_close {
            in_finally = false;
        } else if (in_try || in_finally) && !text.is_empty() {
            out.push_str("    ");
        }
        out.push_str(line);
        in_try |= text == "        try {";
    }
    out
}
