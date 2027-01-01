//! Maps keyed or valued by a unit enum that the binding holds as its wire string.

use super::ConversionConfig;
use crate::core::ir::TypeRef;
use ahash::AHashSet;

/// One side of a map entry: `Some(true)` is an enum held as a string, `Some(false)` another named type.
fn named_side(ty: &TypeRef, enum_names: &AHashSet<String>) -> Option<bool> {
    match ty {
        TypeRef::Named(name) => Some(enum_names.contains(name)),
        _ => None,
    }
}

/// The key and value of a map, optional or not, with a unit enum on either side.
fn enum_map<'a>(ty: &'a TypeRef, enum_names: &AHashSet<String>) -> Option<(&'a TypeRef, &'a TypeRef)> {
    let map = match ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    let TypeRef::Map(key, value) = map else {
        return None;
    };
    let has_enum = [key, value]
        .iter()
        .any(|side| named_side(side, enum_names) == Some(true));
    has_enum.then_some((key.as_ref(), value.as_ref()))
}

pub(super) fn from_core(
    name: &str,
    ty: &TypeRef,
    optional: bool,
    sanitized: bool,
    config: &ConversionConfig,
) -> Option<String> {
    let enum_names = config.enum_string_names.filter(|_| !sanitized)?;
    let (key, value) = enum_map(ty, enum_names)?;
    let side = |ty: &TypeRef, var: &str| match named_side(ty, enum_names) {
        Some(true) => {
            format!("serde_json::to_value({var}).ok().and_then(|s| s.as_str().map(String::from)).unwrap_or_default()")
        }
        Some(false) => format!("{var}.into()"),
        None => var.to_string(),
    };
    let entries = format!(
        "into_iter().map(|(k, v)| ({}, {})).collect()",
        side(key, "k"),
        side(value, "v")
    );
    Some(if optional || matches!(ty, TypeRef::Optional(_)) {
        format!("{name}: val.{name}.map(|m| m.{entries})")
    } else {
        format!("{name}: val.{name}.{entries}")
    })
}

/// An entry naming no variant raises in PHP and is left out, as a scalar enum field raises.
pub(super) fn to_core(name: &str, ty: &TypeRef, optional: bool, enum_names: &AHashSet<String>) -> Option<String> {
    let (key, value) = enum_map(ty, enum_names)?;
    let side = |ty: &TypeRef, var: &str| match ty {
        TypeRef::Named(type_name) if enum_names.contains(type_name) => {
            let redact = crate::codegen::secret_errors::redact_value(type_name);
            format!(
                "serde_json::from_value(serde_json::Value::String({var})){redact}.map_err(|e| format!(\"invalid {type_name}: {{e}}\"))"
            )
        }
        TypeRef::Named(_) => format!("Ok::<_, String>({var}.into())"),
        _ => format!("Ok::<_, String>({var})"),
    };
    let entries = format!(
        "into_iter().filter_map(|(k, v)| match ({}, {}) {{ (Ok(k), Ok(v)) => Some((k, v)), (Err(e), _) | (_, Err(e)) => {{ ext_php_rs::exception::PhpException::from_message(e).throw(); None }} }}).collect()",
        side(key, "k"),
        side(value, "v")
    );
    Some(if optional || matches!(ty, TypeRef::Optional(_)) {
        format!("{name}: val.{name}.map(|m| m.{entries})")
    } else {
        format!("{name}: val.{name}.{entries}")
    })
}
