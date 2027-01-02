use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::TypeRef;
use ahash::AHashSet;

/// Return the numeric cast suffix (e.g. `" as f64"`) needed when a method's primitive return type
/// is represented by a different binding-level type.
///
/// Backends that remap numeric types (extendr maps `u8/u16/u32/i8/i16 → i32` and
/// `u64/i64/usize/isize/f32 → f64`) must cast the core return value to the binding type. Returns an
/// empty string when no remap applies (the common case for backends that preserve numeric widths).
/// A list element the host number cannot hold panics instead of being truncated.
pub fn primitive_return_cast_suffix(
    return_type: &TypeRef,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
) -> &'static str {
    use crate::codegen::conversions::helpers::{needs_f64_cast, needs_i32_cast};
    let target = |ty: &TypeRef| match ty {
        TypeRef::Primitive(p) if cast_uints_to_i32 && needs_i32_cast(p) => Some("i32"),
        TypeRef::Primitive(p) if cast_large_ints_to_f64 && needs_f64_cast(p) => Some("f64"),
        // The wrapper already counts the milliseconds as a `u64`. ~keep
        TypeRef::Duration if cast_large_ints_to_f64 => Some("f64"),
        _ => None,
    };
    match return_type {
        TypeRef::Optional(inner) => match target(inner) {
            Some("i32") => ".map(|v| v as i32)",
            Some(_) => ".map(|v| v as f64)",
            None => "",
        },
        TypeRef::Vec(inner) => match (target(inner), inner.as_ref()) {
            (Some(target), TypeRef::Primitive(p)) => host_list_suffix(p, target),
            (Some(_), _) => ".into_iter().map(|v| v as f64).collect::<Vec<_>>()",
            (None, _) => "",
        },
        other => match target(other) {
            Some("i32") => " as i32",
            Some(_) => " as f64",
            None => "",
        },
    }
}

/// The conversion of a list of `primitive` into the host's `target` numbers. It reads through
/// `iter` so that it applies to an owned list and a slice alike.
pub fn host_list_suffix(primitive: &crate::core::ir::PrimitiveType, target: &str) -> &'static str {
    use crate::core::ir::PrimitiveType;
    match primitive {
        PrimitiveType::U32 if target == "i32" => {
            ".iter().map(|&v| i32::try_from(v).expect(\"value does not fit an R integer\")).collect::<Vec<i32>>()"
        }
        PrimitiveType::U64 | PrimitiveType::I64 | PrimitiveType::Usize | PrimitiveType::Isize => {
            ".iter().map(|&v| { assert!((v as i128).unsigned_abs() <= 1 << f64::MANTISSA_DIGITS, \"value does not fit an R double exactly\"); v as f64 }).collect::<Vec<f64>>()"
        }
        _ if target == "i32" => ".iter().map(|&v| v as i32).collect::<Vec<i32>>()",
        _ => ".iter().map(|&v| v as f64).collect::<Vec<f64>>()",
    }
}

/// The owned copy of a returned slice of numbers, as every binding declares the return as a vector.
pub fn owned_number_slice(expr: &str, return_type: &TypeRef) -> Option<String> {
    let numbers =
        |ty: &TypeRef| matches!(ty, TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Primitive(_)));
    match return_type {
        TypeRef::Optional(inner) if numbers(inner) => Some(format!("{expr}.map(|v| v.to_vec())")),
        _ if numbers(return_type) => Some(format!("{expr}.to_vec()")),
        _ => None,
    }
}

/// `expr`, copied when it is a slice of numbers that the core lends.
pub fn copy_lent_numbers<'a>(expr: &'a str, return_type: &TypeRef, returns_ref: bool) -> std::borrow::Cow<'a, str> {
    returns_ref
        .then(|| owned_number_slice(expr, return_type))
        .flatten()
        .map_or(expr.into(), Into::into)
}

/// Helper: wrap an opaque inner value in the correct smart pointer expression.
///
/// - Plain opaque types use `Arc::new(val)`.
/// - Mutex-wrapped opaque types use `Arc::new(std::sync::Mutex::new(val))`.
fn arc_wrap(val: &str, name: &str, mutex_types: &AHashSet<String>) -> String {
    let needs_mutex = mutex_types.contains(name);
    crate::codegen::template_env::render(
        "binding_helpers/arc_wrap.jinja",
        crate::alef_context! {
            val => val,
            needs_mutex => needs_mutex,
        },
    )
    .trim_end_matches('\n')
    .to_string()
}

/// Detect whether the core-call expression already evaluates to `Arc<T>` (or the
/// equivalent mutex-wrapped variant) for the binding's `inner` field.
///
/// When the method body forwards `self.inner` (e.g. `Node::clone` whose core impl
/// calls `Arc::clone(&self.tree)` internally), the expression is already an
/// `Arc<Node>` and must not be wrapped in another `Arc::new(...)`.
fn expr_is_already_arc(expr: &str) -> bool {
    let trimmed = expr.trim();
    trimmed == "self.inner" || trimmed == "self.inner.clone()" || trimmed == "self.inner.as_ref().clone()"
}

/// Wrap a core-call result for opaque delegation methods.
///
/// - `TypeRef::Named(n)` where `n == type_name` → re-wrap in `Self { inner: Arc::new(...) }`
/// - `TypeRef::Named(n)` where `n` is another opaque type → wrap in `{n} { inner: Arc::new(...) }`
/// - `TypeRef::Named(n)` where `n` is a non-opaque type → `.into()` conversion
/// - Everything else (primitives, String, Vec, etc.) → pass through unchanged
/// - `TypeRef::Unit` → pass through unchanged
///
/// When `returns_cow` is true the core method returns `Cow<'_, T>`. `.into_owned()` is emitted
/// before any further type conversion to obtain an owned `T`.
///
/// `mutex_types` identifies opaque types that use `Arc<Mutex<T>>` instead of `Arc<T>`, so
/// constructor expressions use `Arc::new(Mutex::new(...))` where needed.
#[allow(clippy::too_many_arguments)]
pub fn wrap_return_with_mutex(
    expr: &str,
    return_type: &TypeRef,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    self_is_opaque: bool,
    returns_ref: bool,
    returns_cow: bool,
) -> String {
    wrap_core_return(
        expr,
        return_type,
        type_name,
        opaque_types,
        mutex_types,
        self_is_opaque,
        returns_ref,
        returns_cow,
        None,
    )
}

/// The binding's `HashMap` collected from the core value `expr` of the map type `ty`, or of an
/// optional map. The core may declare another kind of map, such as a `BTreeMap`, which the return
/// type alone does not tell. `None` for any other type, and for a map of opaque handles.
///
/// `json_as_text` says the binding holds a JSON value as its text rather than as the value itself.
pub(crate) fn map_return(
    expr: &str,
    ty: &TypeRef,
    opaque_types: &AHashSet<String>,
    returns_ref: bool,
    returns_cow: bool,
    json_as_text: bool,
) -> Option<String> {
    match ty {
        TypeRef::Map(_, value) => {
            let owned = if returns_cow {
                format!("{expr}.into_owned()")
            } else if returns_ref {
                format!("{expr}.to_owned()")
            } else {
                expr.to_string()
            };
            let item = match value.as_ref() {
                TypeRef::Named(name) if opaque_types.contains(name.as_str()) => return None,
                TypeRef::Named(_) => Some("v.into()".to_string()),
                TypeRef::Json => json_as_text.then(|| "v.to_string()".to_string()),
                TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Named(_)) => {
                    Some("v.into_iter().map(Into::into).collect::<Vec<_>>()".to_string())
                }
                other => map_return("v", other, opaque_types, false, false, json_as_text),
            };
            let convert = item.map_or_else(String::new, |item| format!(".map(|(k, v)| (k, {item}))"));
            Some(format!(
                "{owned}.into_iter(){convert}.collect::<std::collections::HashMap<_, _>>()"
            ))
        }
        TypeRef::Optional(inner) => {
            let map = map_return("map", inner, opaque_types, returns_ref, returns_cow, json_as_text)?;
            Some(format!("{expr}.map(|map| {map})"))
        }
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub fn wrap_return_with_mutex_mapped(
    expr: &str,
    return_type: &TypeRef,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    self_is_opaque: bool,
    returns_ref: bool,
    returns_cow: bool,
    mapper: &dyn TypeMapper,
) -> String {
    wrap_core_return(
        expr,
        return_type,
        type_name,
        opaque_types,
        mutex_types,
        self_is_opaque,
        returns_ref,
        returns_cow,
        Some(mapper),
    )
}

/// `mapper` is the binding's, when it declares a returned map as a `HashMap`. Without one a map is
/// returned as the core holds it, for the caller to convert. ~keep
#[allow(clippy::too_many_arguments)]
fn wrap_core_return(
    expr: &str,
    return_type: &TypeRef,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    self_is_opaque: bool,
    returns_ref: bool,
    returns_cow: bool,
    mapper: Option<&dyn TypeMapper>,
) -> String {
    if returns_ref && let Some(owned) = owned_number_slice(expr, return_type) {
        return owned;
    }
    if let Some(mapper) = mapper
        && let Some(collected) = map_return(
            expr,
            return_type,
            opaque_types,
            returns_ref,
            returns_cow,
            mapper.json() == "String",
        )
    {
        return collected;
    }
    let mapper = mapper.unwrap_or(&crate::codegen::type_mapper::IdentityMapper);
    match return_type {
        TypeRef::Named(n) if n == type_name && self_is_opaque => {
            if expr_is_already_arc(expr) {
                return format!("Self {{ inner: {expr} }}");
            }
            let inner = if returns_cow {
                format!("{expr}.into_owned()")
            } else if returns_ref {
                format!("{expr}.clone()")
            } else {
                expr.to_string()
            };
            format!("Self {{ inner: {} }}", arc_wrap(&inner, type_name, mutex_types))
        }
        TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
            let mapped_n = mapper.named(n);
            if expr_is_already_arc(expr) {
                return format!("{mapped_n} {{ inner: {expr} }}");
            }
            let inner = if returns_cow {
                format!("{expr}.into_owned()")
            } else if returns_ref {
                format!("{expr}.clone()")
            } else {
                expr.to_string()
            };
            format!("{mapped_n} {{ inner: {} }}", arc_wrap(&inner, n, mutex_types))
        }
        TypeRef::Named(_) => {
            // NOTE: If this type was sanitized to String in the binding, From won't exist.
            if returns_cow {
                format!("{expr}.into_owned().into()")
            } else if returns_ref {
                format!("{expr}.clone().into()")
            } else {
                format!("{expr}.into()")
            }
        }
        TypeRef::String => {
            if returns_cow {
                format!("{expr}.into_owned()")
            } else if returns_ref {
                format!("{expr}.into()")
            } else {
                expr.to_string()
            }
        }
        TypeRef::Bytes => format!("{expr}.to_vec()"),
        TypeRef::Char => format!("{expr}.to_string()"),
        TypeRef::Path => format!("{expr}.to_string_lossy().to_string()"),
        TypeRef::Duration => format!("{expr}.as_millis() as u64"),
        TypeRef::Json => format!("{expr}.to_string()"),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                let mapped_n = mapper.named(n);
                if returns_cow {
                    let wrap = arc_wrap("v.into_owned()", n, mutex_types);
                    format!("{expr}.map(|v| {mapped_n} {{ inner: {wrap} }})")
                } else if returns_ref {
                    let wrap = arc_wrap("v.clone()", n, mutex_types);
                    format!("{expr}.map(|v| {mapped_n} {{ inner: {wrap} }})")
                } else {
                    let wrap = arc_wrap("v", n, mutex_types);
                    format!("{expr}.map(|v| {mapped_n} {{ inner: {wrap} }})")
                }
            }
            TypeRef::Named(_) => {
                if returns_cow {
                    format!("{expr}.map(|v| v.into_owned().into())")
                } else if returns_ref {
                    format!("{expr}.map(|v| v.clone().into())")
                } else {
                    format!("{expr}.map(Into::into)")
                }
            }
            TypeRef::Path => {
                format!("{expr}.map(Into::into)")
            }
            TypeRef::String | TypeRef::Bytes => {
                if returns_cow {
                    format!("{expr}.map(|v| v.into_owned())")
                } else if returns_ref {
                    format!("{expr}.map(Into::into)")
                } else {
                    expr.to_string()
                }
            }
            TypeRef::Char => format!("{expr}.map(|c| c.to_string())"),
            TypeRef::Duration => format!("{expr}.map(|d| d.as_millis() as u64)"),
            TypeRef::Json => format!("{expr}.map(ToString::to_string)"),
            TypeRef::Vec(vec_inner) => match vec_inner.as_ref() {
                TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                    let mapped_n = mapper.named(n);
                    if returns_ref {
                        let wrap = arc_wrap("x.clone()", n, mutex_types);
                        format!("{expr}.map(|v| v.into_iter().map(|x| {mapped_n} {{ inner: {wrap} }}).collect())")
                    } else {
                        let wrap = arc_wrap("x", n, mutex_types);
                        format!("{expr}.map(|v| v.into_iter().map(|x| {mapped_n} {{ inner: {wrap} }}).collect())")
                    }
                }
                TypeRef::Named(_) => {
                    if returns_ref {
                        format!("{expr}.map(|v| v.into_iter().map(|x| x.clone().into()).collect())")
                    } else {
                        format!("{expr}.map(|v| v.into_iter().map(Into::into).collect())")
                    }
                }
                _ => expr.to_string(),
            },
            _ => expr.to_string(),
        },
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                let mapped_n = mapper.named(n);
                if returns_ref {
                    let wrap = arc_wrap("v.clone()", n, mutex_types);
                    format!("{expr}.into_iter().map(|v| {mapped_n} {{ inner: {wrap} }}).collect()")
                } else {
                    let wrap = arc_wrap("v", n, mutex_types);
                    format!("{expr}.into_iter().map(|v| {mapped_n} {{ inner: {wrap} }}).collect()")
                }
            }
            TypeRef::Named(_) => {
                if returns_ref {
                    // avoid clippy::into_iter_on_ref under -D warnings.
                    format!("{expr}.iter().map(|v| v.clone().into()).collect()")
                } else {
                    format!("{expr}.into_iter().map(Into::into).collect()")
                }
            }
            TypeRef::Path => {
                format!("{expr}.into_iter().map(Into::into).collect()")
            }
            TypeRef::String => {
                if returns_ref {
                    format!("{expr}.iter().map(|s| s.to_string()).collect()")
                } else {
                    expr.to_string()
                }
            }
            TypeRef::Bytes => {
                if returns_ref {
                    format!("{expr}.iter().map(|b| b.to_vec()).collect()")
                } else {
                    expr.to_string()
                }
            }
            _ => expr.to_string(),
        },
        _ => expr.to_string(),
    }
}

/// Wrap a core-call result for opaque delegation methods.
///
/// This is the backward-compatible wrapper that passes an empty `mutex_types` set.
/// Use `wrap_return_with_mutex` when the type set contains mutex-wrapped opaque types.
pub fn wrap_return(
    expr: &str,
    return_type: &TypeRef,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    self_is_opaque: bool,
    returns_ref: bool,
    returns_cow: bool,
) -> String {
    wrap_return_with_mutex(
        expr,
        return_type,
        type_name,
        opaque_types,
        &AHashSet::new(),
        self_is_opaque,
        returns_ref,
        returns_cow,
    )
}

/// Apply the recorded core-to-binding operation to a resolved newtype return value. ~keep
pub fn apply_return_newtype_unwrap(expr: &str, return_newtype_wrapper: &Option<String>) -> String {
    match return_newtype_wrapper {
        Some(wrapper) => crate::codegen::conversions::helpers::apply_newtype_from_core(expr, wrapper),
        None => expr.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::wrap_return;
    use crate::core::ir::TypeRef;
    use ahash::AHashSet;

    fn wrap(return_type: &TypeRef, opaque: &[&str], returns_ref: bool, returns_cow: bool) -> String {
        let opaque_types: AHashSet<String> = opaque.iter().map(|name| (*name).to_string()).collect();
        wrap_return(
            "expr",
            return_type,
            "Owner",
            &opaque_types,
            false,
            returns_ref,
            returns_cow,
        )
    }

    #[test]
    fn optional_cow_string_is_owned_after_the_option() {
        assert_eq!(
            wrap(&TypeRef::Optional(Box::new(TypeRef::String)), &[], false, true),
            "expr.map(|v| v.into_owned())"
        );
        assert_eq!(
            wrap(&TypeRef::Optional(Box::new(TypeRef::Bytes)), &[], false, true),
            "expr.map(|v| v.into_owned())"
        );
    }

    #[test]
    fn optional_cow_named_is_owned_before_conversion() {
        assert_eq!(
            wrap(
                &TypeRef::Optional(Box::new(TypeRef::Named("Widget".into()))),
                &[],
                false,
                true
            ),
            "expr.map(|v| v.into_owned().into())"
        );
    }

    #[test]
    fn optional_cow_opaque_is_owned_inside_the_arc() {
        assert_eq!(
            wrap(
                &TypeRef::Optional(Box::new(TypeRef::Named("Widget".into()))),
                &["Widget"],
                false,
                true
            ),
            "expr.map(|v| Widget { inner: Arc::new(v.into_owned()) })"
        );
    }

    /// Negative control: without `returns_cow`, an optional owned value passes through unchanged,
    /// and an optional borrowed value keeps its `Into` conversion.
    #[test]
    fn optional_non_cow_returns_keep_the_existing_conversions() {
        let optional_string = TypeRef::Optional(Box::new(TypeRef::String));
        assert_eq!(wrap(&optional_string, &[], false, false), "expr");
        assert_eq!(wrap(&optional_string, &[], true, false), "expr.map(Into::into)");
    }

    /// The optional arm must agree with the required `Cow` arm already emitted for `String`.
    #[test]
    fn required_and_optional_cow_string_agree_on_into_owned() {
        assert_eq!(wrap(&TypeRef::String, &[], false, true), "expr.into_owned()");
        assert_eq!(
            wrap(&TypeRef::Optional(Box::new(TypeRef::String)), &[], false, true),
            "expr.map(|v| v.into_owned())"
        );
    }
}
