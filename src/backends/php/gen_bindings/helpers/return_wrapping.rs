use crate::codegen::conversions::containers::{Ints, converts_elements, mapped, rekeyed};
use crate::core::ir::TypeRef;

use super::primitives::needs_i64_cast;

fn php_expr_is_already_arc(expr: &str) -> bool {
    let trimmed = expr.trim();
    trimmed == "self.inner"
        || trimmed == "self.inner.clone()"
        || trimmed.starts_with("self.inner.as_ref()")
        || trimmed.starts_with("self.inner.clone()")
}

/// A returned list or map whose elements PHP holds as another type.
fn container_return(
    expr: &str,
    ty: &TypeRef,
    returns_ref: bool,
    returns_cow: bool,
    enum_names: &ahash::AHashSet<String>,
) -> Option<String> {
    let ints = Ints::FromCore("map entry", Some(enum_names));
    let (container, optional) = match ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    if !matches!(container, TypeRef::Vec(_) | TypeRef::Map(_, _)) {
        return None;
    }
    let owned = match (returns_cow, returns_ref, optional) {
        (true, _, false) => format!("{expr}.into_owned()"),
        (true, _, true) => format!("{expr}.map(|v| v.into_owned())"),
        (false, true, false) => format!("{expr}.to_owned()"),
        (false, true, true) => format!("{expr}.map(ToOwned::to_owned)"),
        _ => expr.to_string(),
    };
    if let TypeRef::Map(key, value) = container
        && matches!(value.as_ref(), TypeRef::Json)
    {
        let entries = format!("into_iter().map(|(k, v)| ({}, v.to_string())).collect()", ints.key(key));
        return Some(if optional {
            format!("{owned}.map(|m| m.{entries})")
        } else {
            format!("{owned}.{entries}")
        });
    }
    rekeyed(&owned, ty, ints)
        .or_else(|| converts_elements(ty, ints).then(|| mapped(&owned, ty, "v.as_millis() as i64", ints)))
}

#[allow(clippy::too_many_arguments)]
/// PHP-specific return wrapping that handles i64 casts for u64/usize/isize primitives.
/// Extends the shared `wrap_return` with type conversions for primitives that are i64 in PHP.
///
/// For enum returns:
/// - json_string_enum_names: externally-tagged data enums (have data variants); need serde_json::to_string()
/// - string_enum_names: pure unit enums; call `AlefVariantName::alef_wire_name` (see `variant_names`)
pub(crate) fn php_wrap_return(
    expr: &str,
    return_type: &TypeRef,
    type_name: &str,
    opaque_types: &ahash::AHashSet<String>,
    self_is_opaque: bool,
    returns_ref: bool,
    returns_cow: bool,
    mutex_types: &ahash::AHashSet<String>,
    json_string_enum_names: &ahash::AHashSet<String>,
    string_enum_names: &ahash::AHashSet<String>,
) -> String {
    // A slice is copied first, so that the conversions below take its numbers by value. ~keep
    let mut owned = returns_ref
        .then(|| crate::codegen::generators::binding_helpers::owned_lent_list(expr, return_type))
        .flatten();
    // No conversion below reaches the numbers of an optional list. ~keep
    if let TypeRef::Optional(inner) = return_type
        && let TypeRef::Vec(element) = inner.as_ref()
        && let TypeRef::Primitive(primitive) = element.as_ref()
        && needs_i64_cast(primitive)
    {
        let mut numbers = owned.take().unwrap_or_else(|| expr.to_string());
        numbers.push_str(".map(|v| v.into_iter().map(|n| n as i64).collect::<Vec<_>>())");
        return numbers;
    }
    let (expr, returns_ref) = match &owned {
        Some(owned) => (owned.as_str(), false),
        None => (expr, returns_ref),
    };
    if let Some(converted) = container_return(expr, return_type, returns_ref, returns_cow, string_enum_names) {
        return converted;
    }
    match return_type {
        TypeRef::Char => format!("{expr}.to_string()"),
        TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Char) => {
            format!("{expr}.map(|c| c.to_string())")
        }
        TypeRef::Json => format!("{expr}.to_string()"),
        TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Json) => {
            format!("{expr}.map(|v| v.to_string())")
        }
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Json) => {
            format!("{expr}.into_iter().map(|v| v.to_string()).collect()")
        }
        TypeRef::Bytes => {
            // A `Bytes` return is a byte payload, not text: `Binary<u8>` writes one zend string
            // and preserves every byte. The previous `from_utf8_lossy` path silently replaced
            // invalid sequences, corrupting binary output. ~keep
            if returns_ref {
                format!("ext_php_rs::binary::Binary::new({expr}.to_vec())")
            } else {
                format!("ext_php_rs::binary::Binary::new({expr})")
            }
        }
        TypeRef::Primitive(p) if needs_i64_cast(p) => {
            format!("{expr} as i64")
        }
        TypeRef::Duration => format!("{expr}.as_millis() as i64"),
        TypeRef::Named(n) if n == type_name && self_is_opaque => {
            if php_expr_is_already_arc(expr) {
                return format!("Self {{ inner: {expr} }}");
            }
            let wrapper = if mutex_types.contains(type_name) {
                |v: String| format!("Arc::new(std::sync::Mutex::new({v}))")
            } else {
                |v: String| format!("Arc::new({v})")
            };
            if returns_cow {
                format!("Self {{ inner: {} }}", wrapper(format!("{expr}.into_owned()")))
            } else if returns_ref {
                format!("Self {{ inner: {} }}", wrapper(format!("{expr}.clone()")))
            } else {
                format!("Self {{ inner: {} }}", wrapper(expr.to_string()))
            }
        }
        TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
            if php_expr_is_already_arc(expr) {
                return format!("{n} {{ inner: {expr} }}");
            }
            let wrapper = if mutex_types.contains(n) {
                |v: String| format!("Arc::new(std::sync::Mutex::new({v}))")
            } else {
                |v: String| format!("Arc::new({v})")
            };
            if returns_cow {
                format!("{n} {{ inner: {} }}", wrapper(format!("{expr}.into_owned()")))
            } else if returns_ref {
                format!("{n} {{ inner: {} }}", wrapper(format!("{expr}.clone()")))
            } else {
                format!("{n} {{ inner: {} }}", wrapper(expr.to_string()))
            }
        }
        TypeRef::Named(n) => {
            if json_string_enum_names.contains(n.as_str()) {
                if returns_cow {
                    format!("serde_json::to_string(&{expr}.into_owned()).unwrap_or_default()")
                } else if returns_ref {
                    format!("serde_json::to_string(&{expr}.clone()).unwrap_or_default()")
                } else {
                    format!("serde_json::to_string(&{expr}).unwrap_or_default()")
                }
            } else if string_enum_names.contains(n.as_str()) {
                if returns_cow {
                    format!("{expr}.into_owned().alef_wire_name()")
                } else if returns_ref {
                    format!("{expr}.clone().alef_wire_name()")
                } else {
                    format!("{expr}.alef_wire_name()")
                }
            } else {
                if returns_cow {
                    format!("{expr}.into_owned().into()")
                } else if returns_ref {
                    format!("{expr}.clone().into()")
                } else {
                    format!("{expr}.into()")
                }
            }
        }
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Bytes => {
                if returns_cow {
                    format!("{expr}.map(|v| ext_php_rs::binary::Binary::new(v.into_owned()))")
                } else if returns_ref {
                    format!("{expr}.map(|v| ext_php_rs::binary::Binary::new(v.to_vec()))")
                } else {
                    format!("{expr}.map(ext_php_rs::binary::Binary::new)")
                }
            }
            TypeRef::Primitive(p) if needs_i64_cast(p) => {
                if returns_cow {
                    format!("{expr}.map(|v| v.into_owned() as i64)")
                } else {
                    format!("{expr}.map(|v| v as i64)")
                }
            }
            TypeRef::Duration => format!("{expr}.map(|d| d.as_millis() as i64)"),
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                if mutex_types.contains(n) {
                    if returns_cow {
                        format!("{expr}.map(|v| {n} {{ inner: Arc::new(std::sync::Mutex::new(v.into_owned())) }})")
                    } else if returns_ref {
                        format!("{expr}.map(|v| {n} {{ inner: Arc::new(std::sync::Mutex::new(v.clone())) }})")
                    } else {
                        format!("{expr}.map(|v| {n} {{ inner: Arc::new(std::sync::Mutex::new(v)) }})")
                    }
                } else {
                    if returns_cow {
                        format!("{expr}.map(|v| {n} {{ inner: Arc::new(v.into_owned()) }})")
                    } else if returns_ref {
                        format!("{expr}.map(|v| {n} {{ inner: Arc::new(v.clone()) }})")
                    } else {
                        format!("{expr}.map(|v| {n} {{ inner: Arc::new(v) }})")
                    }
                }
            }
            TypeRef::Named(n) => {
                if json_string_enum_names.contains(n.as_str()) {
                    if returns_cow {
                        format!("{expr}.map(|v| serde_json::to_string(&v.into_owned()).unwrap_or_default())")
                    } else if returns_ref {
                        format!("{expr}.map(|v| serde_json::to_string(&v.clone()).unwrap_or_default())")
                    } else {
                        format!("{expr}.map(|v| serde_json::to_string(&v).unwrap_or_default())")
                    }
                } else if string_enum_names.contains(n.as_str()) {
                    if returns_cow {
                        format!("{expr}.map(|v| v.into_owned().alef_wire_name())")
                    } else if returns_ref {
                        format!("{expr}.map(|v| v.clone().alef_wire_name())")
                    } else {
                        format!("{expr}.map(|v| v.alef_wire_name())")
                    }
                } else {
                    if returns_cow {
                        format!("{expr}.map(|v| v.into_owned().into())")
                    } else if returns_ref {
                        format!("{expr}.map(|v| v.clone().into())")
                    } else {
                        format!("{expr}.map(Into::into)")
                    }
                }
            }
            _ => {
                use crate::codegen::generators;
                generators::wrap_return(
                    expr,
                    return_type,
                    type_name,
                    opaque_types,
                    self_is_opaque,
                    returns_ref,
                    returns_cow,
                )
            }
        },
        TypeRef::Map(_, _) => {
            if returns_ref {
                format!(
                    "{expr}.iter().map(|(k, v)| (k.clone(), v.clone())).collect::<std::collections::HashMap<_, _>>()"
                )
            } else {
                format!("{expr}.into_iter().collect::<std::collections::HashMap<_, _>>()")
            }
        }
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Primitive(p) if needs_i64_cast(p) => {
                format!("{expr}.into_iter().map(|v| v as i64).collect()")
            }
            TypeRef::Vec(inner2) => {
                if let TypeRef::Primitive(p) = inner2.as_ref()
                    && needs_i64_cast(p)
                {
                    return format!(
                        "{expr}.into_iter().map(|row| row.into_iter().map(|x| x as i64).collect::<Vec<_>>()).collect::<Vec<_>>()"
                    );
                }
                use crate::codegen::generators;
                generators::wrap_return(
                    expr,
                    return_type,
                    type_name,
                    opaque_types,
                    self_is_opaque,
                    returns_ref,
                    returns_cow,
                )
            }
            // clippy::into_iter_on_ref — `.into_iter()` on a slice reference is equivalent to
            TypeRef::Named(n) if !opaque_types.contains(n.as_str()) => {
                if json_string_enum_names.contains(n.as_str()) {
                    if returns_ref {
                        format!("{expr}.iter().map(|v| serde_json::to_string(v).unwrap_or_default()).collect()")
                    } else {
                        format!("{expr}.into_iter().map(|v| serde_json::to_string(&v).unwrap_or_default()).collect()")
                    }
                } else if string_enum_names.contains(n.as_str()) {
                    if returns_ref {
                        format!("{expr}.iter().map(|v| v.alef_wire_name()).collect()")
                    } else {
                        format!("{expr}.into_iter().map(|v| v.alef_wire_name()).collect()")
                    }
                } else {
                    if returns_ref {
                        format!("{expr}.iter().cloned().map(Into::into).collect()")
                    } else {
                        format!("{expr}.into_iter().map(Into::into).collect()")
                    }
                }
            }
            _ => {
                use crate::codegen::generators;
                generators::wrap_return(
                    expr,
                    return_type,
                    type_name,
                    opaque_types,
                    self_is_opaque,
                    returns_ref,
                    returns_cow,
                )
            }
        },
        _ => {
            use crate::codegen::generators;
            generators::wrap_return(
                expr,
                return_type,
                type_name,
                opaque_types,
                self_is_opaque,
                returns_ref,
                returns_cow,
            )
        }
    }
}
