//! The `_to_rust_*` expression of a dataclass field that holds a map.

use crate::core::ir::TypeRef;
use ahash::{AHashMap, AHashSet};
use heck::ToSnakeCase;

/// Whether `ty` is a map or a container of one.
pub(in crate::backends::pyo3::gen_bindings) fn holds_map(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Map(..) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_map(inner),
        _ => false,
    }
}

/// The names whose values differ between the public package and the native module.
pub(super) struct NativeNames<'a> {
    pub(super) dataclasses: &'a AHashMap<String, &'a crate::core::ir::TypeDef>,
    pub(super) enums: &'a AHashSet<&'a str>,
    pub(super) data_enums: &'a AHashSet<&'a str>,
}

impl NativeNames<'_> {
    /// The expression that converts `source`, or `None` when the value crosses as it is.
    pub(super) fn convert(&self, ty: &TypeRef, source: &str, depth: usize) -> Option<String> {
        match ty {
            TypeRef::Named(name) if self.dataclasses.contains_key(name) => {
                Some(format!("_to_rust_{}({source})", name.to_snake_case()))
            }
            TypeRef::Named(name) if self.data_enums.contains(name.as_str()) => Some(format!(
                "{source} if isinstance({source}, _rust.{name}) else _rust.{name}({source})"
            )),
            TypeRef::Named(name) if self.enums.contains(name.as_str()) => {
                Some(format!("_coerce_enum(_rust.{name}, {source})"))
            }
            TypeRef::Optional(inner) => {
                let converted = self.convert(inner, source, depth)?;
                Some(format!("None if {source} is None else ({converted})"))
            }
            TypeRef::Vec(inner) => {
                let item = format!("__v{depth}");
                let converted = self.convert(inner, &item, depth + 1)?;
                Some(format!("[{converted} for {item} in {source}]"))
            }
            TypeRef::Map(key, value) => {
                let (key_name, value_name) = (format!("__k{depth}"), format!("__v{depth}"));
                let converted_key = self.convert(key, &key_name, depth + 1);
                let converted_value = self.convert(value, &value_name, depth + 1);
                if converted_key.is_none() && converted_value.is_none() {
                    return None;
                }
                let key_expr = converted_key.unwrap_or_else(|| key_name.clone());
                let value_expr = converted_value.unwrap_or_else(|| value_name.clone());
                Some(format!(
                    "{{{key_expr}: {value_expr} for {key_name}, {value_name} in {source}.items()}}"
                ))
            }
            _ => None,
        }
    }
}
