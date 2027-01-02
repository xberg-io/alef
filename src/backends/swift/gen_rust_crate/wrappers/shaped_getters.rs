//! Getters that read the core value by coercion: a tuple newtype, a value behind a pointer or held
//! in a set, and text on a type without serde.

use crate::backends::swift::gen_rust_crate::type_bridge::{field_needs_json_bridge, rust_primitive_str};
use crate::codegen::conversions::helpers::is_legacy_scalar_newtype;
use crate::core::ir::{CoreWrapper, FieldDef, NewtypeContainer, NewtypeWrapper, TypeDef, TypeRef};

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
    // A serde round trip cannot read a `Duration` or a JSON value as the bridge's element.
    let converted_elements = is_list && matches!(leaf, TypeRef::Duration | TypeRef::Json);
    if !(indirect || debug_text || converted_elements || newtype && !scalar_newtype) {
        return None;
    }

    let inner = if newtype { ".0" } else { "" };
    // `value` is the field itself or a reference to it, through any number of pointers.
    let convert = |value: &str, is_reference: bool| converted_leaf(leaf, value, is_reference, inner, is_list);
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

/// `value`, the field or one of its elements, in its bridge type. `inner` unwraps a newtype.
fn converted_leaf(leaf: &TypeRef, value: &str, is_reference: bool, inner: &str, is_list: bool) -> Option<String> {
    Some(match leaf {
        TypeRef::Primitive(_) if !inner.is_empty() => format!("{value}{inner}"),
        TypeRef::Primitive(primitive) => {
            let borrow = if is_reference { "" } else { "&" };
            format!("{}::clone({borrow}{value})", rust_primitive_str(primitive))
        }
        // Text stays itself, as the initializer takes it; any other value is its JSON.
        TypeRef::Json if is_list => {
            let json = format!("{value}{inner}");
            let borrow = if inner.is_empty() { "" } else { "&" };
            format!("::serde_json::Value::as_str({borrow}{json}).map_or_else(|| {json}.to_string(), str::to_owned)")
        }
        TypeRef::String | TypeRef::Char | TypeRef::Json => format!("{value}{inner}.to_string()"),
        TypeRef::Path => format!("{value}{inner}.to_string_lossy().into_owned()"),
        TypeRef::Duration => format!("{value}{inner}.as_millis() as u64"),
        TypeRef::Bytes => format!("{value}{inner}.to_vec()"),
        _ => return None,
    })
}

/// An owned copy of the newtypes of a field that keeps them behind a shared pointer, where cloning
/// the field would only clone the pointer and the conversion would move out of it.
pub(super) fn shared_newtype_clone(ty: &TypeDef, field: &FieldDef, wrapper: &str, name: &str) -> Option<String> {
    let shared = matches!(field.core_wrapper, CoreWrapper::Arc)
        || !matches!(field.vec_inner_core_wrapper, CoreWrapper::None)
        || ty.serde_deserialization.wrapped_value_fields.contains(&field.name);
    let decoded = NewtypeWrapper::decode(wrapper).ok()?;
    let [metadata] = decoded.explicit_paths() else {
        return None;
    };
    let in_map = metadata
        .containers
        .iter()
        .any(|container| matches!(container, NewtypeContainer::MapKey | NewtypeContainer::MapValue));
    if in_map && matches!(field.core_wrapper, CoreWrapper::Arc) {
        // The conversion consumes the map, so it takes a copy of it rather than of the `Arc`. ~keep
        return Some(if field.optional {
            format!("self.0.{name}.as_deref().cloned()")
        } else {
            format!("(*self.0.{name}).clone()")
        });
    }
    if !shared || in_map {
        return None;
    }
    // Naming the type makes `value` deref through any number of pointers.
    let clone = format!("<{} as Clone>::clone", metadata.rust_path);
    let list = |values: &str| format!("{values}.iter().map(|value| {clone}(value)).collect::<Vec<_>>()");
    let place = format!("self.0.{name}");
    Some(match (&field.ty, field.optional) {
        (TypeRef::Vec(_), false) => list(&place),
        (TypeRef::Vec(_), true) => format!("{place}.iter().next().map(|values| {})", list("values")),
        (_, false) => format!("{clone}(&{place})"),
        // `iter` reaches an `Option` on either side of the pointer.
        (_, true) => format!("{place}.iter().next().map(|value| {clone}(value))"),
    })
}
