//! The expression converting a core call's result into the binding's return type.

use super::*;
use crate::codegen::generators::map_return;

/// Wrap a return expression for Rustler (opaque types get ResourceArc wrapping).
pub(in crate::backends::rustler::gen_bindings) fn gen_rustler_wrap_return(
    expr: &str,
    return_type: &TypeRef,
    _type_name: &str,
    opaque_types: &AHashSet<String>,
    returns_ref: bool,
    returns_cow: bool,
) -> String {
    // A slice is copied first, as every binding declares the return as a vector. ~keep
    let owned = returns_ref
        .then(|| crate::codegen::generators::binding_helpers::owned_number_slice(expr, return_type))
        .flatten();
    let (expr, returns_ref) = match &owned {
        Some(owned) => (owned.as_str(), false),
        None => (expr, returns_ref),
    };
    let bytes_map = matches!(return_type, TypeRef::Map(_, value) if matches!(value.as_ref(), TypeRef::Bytes));
    if !bytes_map && let Some(map) = map_return(expr, return_type, opaque_types, returns_ref, returns_cow, true) {
        return map;
    }
    match return_type {
        TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
            if returns_ref {
                format!("ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new({expr}.clone())) }})")
            } else if returns_cow {
                format!("ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new({expr}.into_owned())) }})")
            } else {
                format!("ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new({expr})) }})")
            }
        }
        TypeRef::Named(_) => {
            if returns_cow {
                format!("{expr}.into_owned().into()")
            } else if returns_ref {
                format!("{expr}.clone().into()")
            } else {
                format!("{expr}.into()")
            }
        }
        TypeRef::String | TypeRef::Char => {
            if returns_cow {
                format!("{expr}.into_owned()")
            } else if returns_ref {
                format!("{expr}.into()")
            } else {
                expr.to_string()
            }
        }
        TypeRef::Bytes if returns_cow => format!("{expr}.into_owned().into()"),
        TypeRef::Bytes => format!("{expr}.to_vec().into()"),
        TypeRef::Path => format!("{expr}.to_string_lossy().to_string()"),
        TypeRef::Duration => format!("{expr}.as_millis() as u64"),
        TypeRef::Json => format!("{expr}.to_string()"),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Bytes) => {
            if returns_ref {
                format!("{expr}.iter().map(|v| v.to_vec().into()).collect()")
            } else {
                format!("{expr}.into_iter().map(|v| v.into()).collect()")
            }
        }
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                if returns_ref {
                    format!(
                        "{expr}.iter().cloned().map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v)) }})).collect()"
                    )
                } else {
                    format!(
                        "{expr}.into_iter().map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v)) }})).collect()"
                    )
                }
            }
            TypeRef::Named(_) if returns_ref => {
                format!("{expr}.iter().cloned().map(Into::into).collect()")
            }
            TypeRef::Named(_) => {
                format!("{expr}.into_iter().map(Into::into).collect()")
            }
            TypeRef::String | TypeRef::Char if returns_ref => {
                format!("{expr}.iter().map(|s| s.to_string()).collect()")
            }
            _ => expr.to_string(),
        },
        TypeRef::Map(_, value) if matches!(value.as_ref(), TypeRef::Bytes) => {
            if returns_ref {
                format!("{expr}.iter().map(|(k, v)| (k.clone(), v.to_vec().into())).collect()")
            } else {
                format!("{expr}.into_iter().map(|(k, v)| (k, v.into())).collect()")
            }
        }
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Bytes if returns_cow => format!("{expr}.map(|v| v.into_owned().into())"),
            TypeRef::Bytes => format!("{expr}.map(|v| v.to_vec().into())"),
            TypeRef::String | TypeRef::Char if returns_cow => format!("{expr}.map(|v| v.into_owned())"),
            TypeRef::String | TypeRef::Char if returns_ref => format!("{expr}.map(|v| v.into())"),
            TypeRef::Vec(vector_inner) if matches!(vector_inner.as_ref(), TypeRef::Bytes) => {
                if returns_ref {
                    format!("{expr}.map(|v| v.iter().map(|item| item.to_vec().into()).collect())")
                } else {
                    format!("{expr}.map(|v| v.into_iter().map(|item| item.into()).collect())")
                }
            }
            TypeRef::Path => format!("{expr}.map(|v| v.to_string_lossy().to_string())"),
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                if returns_ref {
                    format!(
                        "{expr}.map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v.clone())) }}))"
                    )
                } else if returns_cow {
                    format!(
                        "{expr}.map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v.into_owned())) }}))"
                    )
                } else {
                    format!("{expr}.map(|v| ResourceArc::new({n} {{ inner: Arc::new(std::sync::RwLock::new(v)) }}))")
                }
            }
            TypeRef::Named(_) => {
                if returns_cow {
                    format!("{expr}.map(|v| v.into_owned().into())")
                } else if returns_ref {
                    format!("{expr}.map(|v| v.clone().into())")
                } else {
                    format!("{expr}.map(|v| v.into())")
                }
            }
            _ => expr.to_string(),
        },
        _ => expr.to_string(),
    }
}
