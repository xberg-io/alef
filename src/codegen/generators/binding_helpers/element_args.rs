//! Arguments whose elements the binding holds in another type than the core takes: characters and
//! JSON values as strings, paths and durations inside a list or map, and numbers a host widens.

use crate::codegen::checked_int::checked_r_number_expr;
use crate::codegen::conversions::helpers::{map_holds_named, needs_f64_cast, needs_i32_cast};
use crate::codegen::element_errors::{AT, NOT_JSON, NOT_ONE_CHARACTER};
use crate::core::ir::{CoreWrapper, ParamDef, TypeRef};

#[derive(Clone, Copy, Default)]
pub(crate) struct HostNumbers {
    pub uints_to_i32: bool,
    pub large_ints_to_f64: bool,
}

impl HostNumbers {
    pub(super) fn new(uints_to_i32: bool, large_ints_to_f64: bool) -> Self {
        Self {
            uints_to_i32,
            large_ints_to_f64,
        }
    }

    fn recasts(self, primitive: &crate::core::ir::PrimitiveType) -> bool {
        (self.uints_to_i32 && needs_i32_cast(primitive)) || (self.large_ints_to_f64 && needs_f64_cast(primitive))
    }
}

/// The argument for `p` when its value has to be converted element by element, or a character from
/// the string the binding holds. `None` when the call argument builders already pass it right.
///
/// `promoted` is whether the signature made a required parameter optional. A value the core type
/// cannot hold panics with the name of the parameter, which the binding reports as a host error.
pub(crate) fn element_argument(p: &ParamDef, promoted: bool, numbers: HostNumbers) -> Option<String> {
    if p.sanitized
        || p.newtype_wrapper.is_some()
        || p.is_mut
        || p.vec_inner_is_ref
        || p.map_is_ahash
        || p.map_key_is_cow
        || p.core_wrapper != CoreWrapper::None
    {
        return None;
    }
    let (ty, wrapped) = match &p.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    let optional = (p.optional || wrapped) && !promoted;
    let source = if promoted {
        format!("{0}.expect(\"'{0}' is required\")", p.name)
    } else {
        p.name.clone()
    };
    // The binding holds the value in an `Option`, which a check of its texts has to enter. ~keep
    let at = if optional || promoted { "i" } else { "" };
    let convert = |value: &str| match ty {
        TypeRef::Char => element(ty, value, &p.name, numbers, at),
        TypeRef::Duration if numbers.large_ints_to_f64 => element(ty, value, &p.name, numbers, at),
        // A list of structs or enums and a map of them are bound and converted elsewhere. ~keep
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)) => None,
        TypeRef::Map(_, _) if map_holds_named(ty) => None,
        TypeRef::Vec(_) | TypeRef::Map(_, _) => element(ty, value, &p.name, numbers, at),
        _ => None,
    };
    let converted = if optional {
        format!("{source}.map(|value| {})", convert("value")?)
    } else {
        convert(&source)?
    };
    Some(match (p.is_ref, optional) {
        (false, _) => converted,
        (true, false) => format!("&{converted}"),
        (true, true) if matches!(ty, TypeRef::Vec(_)) => format!("{converted}.as_deref()"),
        (true, true) => format!("{converted}.as_ref()"),
    })
}

/// `value`, of the binding's type for `ty`, converted to the core's. `None` when they are the same.
///
/// `at` is the way from the parameter to `value`, as [`crate::codegen::element_errors`] reads it.
fn element(ty: &TypeRef, value: &str, name: &str, numbers: HostNumbers, at: &str) -> Option<String> {
    match ty {
        TypeRef::Char => Some(format!(
            "{{ let text = {value}; let mut chars = text.chars(); match (chars.next(), chars.next()) \
             {{ (Some(c), None) => c, _ => panic!({AT}{at}*/ \"`{name}` {NOT_ONE_CHARACTER}\") }} }}"
        )),
        TypeRef::Path => Some(format!("std::path::PathBuf::from({value})")),
        TypeRef::Duration if numbers.large_ints_to_f64 => Some(format!(
            "std::time::Duration::from_millis({})",
            checked_r_number_expr(value, &crate::core::ir::PrimitiveType::U64, name)
        )),
        TypeRef::Duration => Some(format!("std::time::Duration::from_millis({value})")),
        TypeRef::Json => Some(format!(
            "serde_json::from_str::<serde_json::Value>(&{value}).unwrap_or_else(|error| panic!({AT}{at}*/ \"`{name}` {NOT_JSON}: {{error}}\"))"
        )),
        TypeRef::Primitive(primitive) if numbers.recasts(primitive) => {
            Some(checked_r_number_expr(value, primitive, name))
        }
        TypeRef::Named(_) => None,
        TypeRef::Vec(inner) => {
            let item = element_or_into(inner, "item", name, numbers, &format!("{at}i"))?;
            Some(format!("{value}.into_iter().map(|item| {item}).collect::<Vec<_>>()"))
        }
        TypeRef::Optional(inner) => {
            let item = element_or_into(inner, "item", name, numbers, &format!("{at}i"))?;
            Some(format!("{value}.map(|item| {item})"))
        }
        TypeRef::Map(key, item) => {
            // A binding map keeps the core's number as its key. ~keep
            let converted_key = match key.as_ref() {
                TypeRef::Primitive(_) => None,
                other => element(other, "key", name, numbers, &format!("{at}k")),
            };
            let converted_item = element(item, "item", name, numbers, &format!("{at}v"));
            if converted_key.is_none() && converted_item.is_none() {
                return None;
            }
            Some(format!(
                "{value}.into_iter().map(|(key, item)| ({}, {})).collect()",
                converted_key.as_deref().unwrap_or("key"),
                converted_item.as_deref().unwrap_or("item")
            ))
        }
        _ => None,
    }
}

/// [`element`], converting a struct or enum nested in a list through its `From` impl.
fn element_or_into(ty: &TypeRef, value: &str, name: &str, numbers: HostNumbers, at: &str) -> Option<String> {
    match ty {
        TypeRef::Named(_) => Some(format!("{value}.into()")),
        other => element(other, value, name, numbers, at),
    }
}

/// The argument for the optional opaque handle `name`, which the binding holds as `inner: Arc<T>`.
///
/// A callee borrowing the value takes `Option<&T>`, and no deref coercion reaches inside an
/// `Option`, so the `Arc` is reborrowed. A callee borrowing the `Arc` itself, which `original_type`
/// records, takes `inner` as it is.
pub(crate) fn opaque_optional_arg(name: &str, p: &ParamDef) -> String {
    let borrows_value = p.is_ref && !p.original_type.as_deref().is_some_and(|ty| ty.contains("Arc<"));
    let inner = if borrows_value { "&*v.inner" } else { "&v.inner" };
    format!("{name}.as_ref().map(|v| {inner})")
}

/// A JSON value parsed from the string the binding holds, borrowed where the core borrows it.
pub(super) fn json_argument(p: &ParamDef, unwrap_suffix: &str, promoted: bool) -> String {
    let name = &p.name;
    // A borrowed value is decoded here and nowhere else, so invalid JSON must not become null. ~keep
    let at = if p.optional || promoted { "i" } else { "" };
    let decoded = |text: &str| {
        format!(
            "serde_json::from_str::<serde_json::Value>({text}).unwrap_or_else(|error| panic!({AT}{at}*/ \"`{name}` {NOT_JSON}: {{error}}\"))"
        )
    };
    if p.optional && p.is_ref {
        format!("{name}.as_ref().map(|s| {}).as_ref()", decoded("s"))
    } else if p.optional {
        format!("{name}.as_ref().and_then(|s| serde_json::from_str(s).ok())")
    } else {
        let source = if promoted {
            format!("{name}{unwrap_suffix}")
        } else {
            name.clone()
        };
        if p.is_ref {
            format!("&{}", decoded(&format!("&{source}")))
        } else {
            format!("serde_json::from_str(&{source}).unwrap_or_default()")
        }
    }
}

pub(super) fn holds_json(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Json => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_json(inner),
        TypeRef::Map(key, value) => holds_json(key) || holds_json(value),
        _ => false,
    }
}
