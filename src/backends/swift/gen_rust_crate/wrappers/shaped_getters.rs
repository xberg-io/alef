//! Getters that read the core value by coercion: a tuple newtype, a value behind a pointer or held
//! in a set, and text on a type without serde.

use crate::backends::swift::gen_rust_crate::type_bridge::{field_needs_json_bridge, rust_primitive_str};
use crate::codegen::conversions::helpers::is_legacy_scalar_newtype;
use crate::core::ir::{CoreWrapper, FieldDef, NewtypeWrapper, TypeDef, TypeRef};

/// The expression that reads `field` of `ty` into its bridge type, or `None` when the field's
/// ordinary getter already does.
///
/// Every conversion goes through auto-deref, because the IR does not say whether a pointer wraps an
/// `Option` or the `Option` wraps the pointer.
pub(super) fn shaped_getter_expr(ty: &TypeDef, field: &FieldDef, name: &str) -> Option<String> {
    // Serialized whole, sanitized to an unknown type, or behind a lock or a `Result` nothing derefs through.
    if field_needs_json_bridge(&field.ty, field.optional)
        || field.sanitized
        || matches!(field.core_wrapper, CoreWrapper::ArcMutex)
        || ty.serde_deserialization.opaque_fields.contains(&field.name)
    {
        return None;
    }
    let wrapper = field.newtype_wrapper.as_deref();
    let decoded = wrapper.and_then(|wrapper| NewtypeWrapper::decode(wrapper).ok());
    if decoded
        .as_ref()
        .is_some_and(|decoded| !decoded.explicit_paths().is_empty())
    {
        return None;
    }
    let newtype = decoded.is_some_and(|decoded| decoded.tuple_path().is_some());
    let (leaf, is_list) = match &field.ty {
        TypeRef::Vec(element) => (element.as_ref(), true),
        other => (other, false),
    };
    let indirect = field.is_boxed
        || field.is_set
        || matches!(field.core_wrapper, CoreWrapper::Arc | CoreWrapper::Box)
        || !matches!(field.vec_inner_core_wrapper, CoreWrapper::None)
        || ty.serde_deserialization.unassignable_fields.contains(&field.name);
    let scalar_newtype = wrapper.is_some_and(|wrapper| is_legacy_scalar_newtype(wrapper, &field.ty));
    // Without serde the ordinary getter returns the `Debug` form.
    let debug_text = !ty.has_serde && matches!(field.ty, TypeRef::String | TypeRef::Json);
    if !(indirect || debug_text || newtype && !scalar_newtype) {
        return None;
    }

    let inner = if newtype { ".0" } else { "" };
    // `value` is the field itself or a reference to it, through any number of pointers.
    let convert = |value: &str, is_reference: bool| -> Option<String> {
        Some(match leaf {
            TypeRef::Primitive(_) if newtype => format!("{value}.0"),
            TypeRef::Primitive(primitive) => {
                let borrow = if is_reference { "" } else { "&" };
                format!("{}::clone({borrow}{value})", rust_primitive_str(primitive))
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
        Some(format!(
            "{place}.iter().map(|value| {}).collect()",
            convert("value", true)?
        ))
    } else if field.optional {
        // `iter` reaches an `Option` on either side of the pointer.
        let option = if indirect { "iter().next()" } else { "as_ref()" };
        Some(format!("{place}.{option}.map(|value| {})", convert("value", true)?))
    } else {
        convert(&place, false)
    }
}
