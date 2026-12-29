//! Getters for a field whose core type differs from the type that crosses the bridge: a tuple
//! newtype, or a scalar or list behind a pointer or held in a set.

use crate::backends::swift::gen_rust_crate::type_bridge::field_needs_json_bridge;
use crate::codegen::conversions::helpers::is_legacy_scalar_newtype;
use crate::core::ir::{CoreWrapper, FieldDef, NewtypeWrapper, TypeDef, TypeRef};

/// The expression that reads `field` of `ty` into its bridge type, or `None` when the field's
/// ordinary getter already does.
pub(super) fn shaped_getter_expr(ty: &TypeDef, field: &FieldDef, name: &str) -> Option<String> {
    // Serialized whole, whatever holds the value.
    if field_needs_json_bridge(&field.ty, field.optional) {
        return None;
    }
    let newtype = field
        .newtype_wrapper
        .as_deref()
        .and_then(|wrapper| NewtypeWrapper::decode(wrapper).ok())
        .is_some_and(|decoded| decoded.tuple_path().is_some() && decoded.explicit_paths().is_empty());
    let (leaf, is_list) = match &field.ty {
        TypeRef::Vec(element) => (element.as_ref(), true),
        other => (other, false),
    };
    let shared_element = !matches!(field.vec_inner_core_wrapper, CoreWrapper::None);
    let indirect = shared_element
        || field.is_boxed
        || field.is_set
        || matches!(field.core_wrapper, CoreWrapper::Arc | CoreWrapper::Box)
        || ty.serde_deserialization.unassignable_fields.contains(&field.name);
    let scalar_newtype = field
        .newtype_wrapper
        .as_deref()
        .is_some_and(|wrapper| is_legacy_scalar_newtype(wrapper, &field.ty));
    let boxed_string = ty.has_serde
        && field.is_boxed
        && matches!(field.ty, TypeRef::String)
        && matches!(field.core_wrapper, CoreWrapper::None);
    let shaped = newtype && (!scalar_newtype || indirect)
        || indirect && matches!(leaf, TypeRef::Primitive(_) | TypeRef::Duration)
        || boxed_string;
    if !shaped {
        return None;
    }

    let inner = if newtype { ".0" } else { "" };
    // `value` is a place for a required scalar, and a reference in a closure.
    let convert = |value: &str, by_reference: bool| -> Option<String> {
        Some(match leaf {
            TypeRef::Primitive(_) if newtype => format!("{value}.0"),
            TypeRef::Primitive(_) => {
                let derefs = usize::from(by_reference)
                    + usize::from(!is_list && indirect)
                    + usize::from(is_list && shared_element);
                format!("{}{value}", "*".repeat(derefs))
            }
            TypeRef::String | TypeRef::Char | TypeRef::Json => format!("{value}{inner}.to_string()"),
            TypeRef::Path => format!("{value}{inner}.to_string_lossy().into_owned()"),
            TypeRef::Duration => format!("{value}{inner}.as_millis() as u64"),
            TypeRef::Bytes => format!("{value}{inner}.to_vec()"),
            _ => return None,
        })
    };
    let place = format!("self.0.{name}");
    if is_list {
        let element = convert("value", true)?;
        Some(if element == "*value" {
            format!("{place}.iter().copied().collect()")
        } else {
            format!("{place}.iter().map(|value| {element}).collect()")
        })
    } else if field.optional {
        Some(format!("{place}.as_ref().map(|value| {})", convert("value", true)?))
    } else {
        convert(&place, false)
    }
}
