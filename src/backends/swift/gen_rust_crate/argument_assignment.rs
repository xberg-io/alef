//! Whether a constructor argument can reach its field, and how for a type without serde derives.
//!
//! The extern gate and the constructor body both read this, so no initializer can accept an
//! argument that its body drops.

use crate::backends::swift::gen_rust_crate::type_bridge::field_needs_json_bridge;
use crate::codegen::conversions::helpers::{is_explicit_newtype, is_legacy_scalar_newtype};
use crate::core::ir::{CoreWrapper, FieldDef, TypeDef, TypeRef};

/// Whether the constructor of `ty` can assign the argument it takes for `field`.
pub(super) fn argument_reaches_field(ty: &TypeDef, field: &FieldDef) -> bool {
    let converted_earlier = field
        .newtype_wrapper
        .as_deref()
        .is_some_and(|wrapper| is_explicit_newtype(wrapper) || is_legacy_scalar_newtype(wrapper, &field.ty));
    if converted_earlier || field_needs_json_bridge(&field.ty, field.optional) {
        return true;
    }
    match &field.ty {
        TypeRef::Vec(inner)
            if !matches!(
                inner.as_ref(),
                TypeRef::Named(_) | TypeRef::Primitive(_) | TypeRef::Bytes
            ) =>
        {
            if ty.has_serde {
                !field.sanitized
            } else {
                unserialized_value(field, "value").is_some()
            }
        }
        TypeRef::Char | TypeRef::String | TypeRef::Path | TypeRef::Json => {
            ty.has_serde || unserialized_value(field, "value").is_some()
        }
        _ => true,
    }
}

/// The expression that turns the argument `param` into the core value of a string-like field or a
/// list, without serde. `None` when the IR does not prove the declared type.
///
/// `core_field_wrapper_modeled` rules out references, `Rc`, boxes and sets, which resolve to the
/// same `TypeRef` as the owned type.
pub(super) fn unserialized_value(field: &FieldDef, param: &str) -> Option<String> {
    if field.sanitized || !matches!(field.vec_inner_core_wrapper, CoreWrapper::None) {
        return None;
    }
    let name = &field.name;
    if let TypeRef::Vec(element) = &field.ty {
        if !field.core_field_wrapper_modeled || !matches!(field.core_wrapper, CoreWrapper::None) {
            return None;
        }
        let convert = element_conversion(element, name)?;
        return Some(if convert == "value" {
            param.to_string()
        } else {
            format!("{param}.into_iter().map(|value| {convert}).collect()")
        });
    }
    let owned = field.core_field_wrapper_modeled && !field.is_boxed && matches!(field.core_wrapper, CoreWrapper::None);
    // `String` converts into each of these smart pointers. ~keep
    let shared_text = matches!(field.ty, TypeRef::String)
        && matches!(
            field.core_wrapper,
            CoreWrapper::Arc | CoreWrapper::Cow | CoreWrapper::Box
        );
    let convert = if owned {
        element_conversion(&field.ty, name)?
    } else if shared_text {
        "value.into()".to_string()
    } else {
        return None;
    };
    Some(if convert == "value" {
        param.to_string()
    } else if field.optional {
        format!("{param}.map(|value| {convert})")
    } else {
        convert.replacen("value", param, 1)
    })
}

/// The conversion of one bridged `value` into the core type.
fn element_conversion(ty: &TypeRef, name: &str) -> Option<String> {
    Some(match ty {
        TypeRef::String => "value".to_string(),
        TypeRef::Path => "value.into()".to_string(),
        TypeRef::Char => format!("value.parse().expect(\"one character for {name}\")"),
        TypeRef::Json => format!("::serde_json::from_str(&value).expect(\"valid JSON for {name}\")"),
        TypeRef::Duration => "std::time::Duration::from_millis(value)".to_string(),
        _ => return None,
    })
}
