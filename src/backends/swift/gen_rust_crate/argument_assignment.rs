//! How a constructor argument reaches its field.
//!
//! The extern gate and both constructor bodies read this, so no initializer can accept an argument
//! that its body drops or cannot assign.

use crate::backends::swift::gen_rust_crate::default_construction::{EnumKinds, is_native_string};
use crate::backends::swift::gen_rust_crate::type_bridge::field_needs_json_bridge;
use crate::codegen::conversions::helpers::{is_explicit_newtype, is_legacy_scalar_newtype};
use crate::core::ir::{CoreWrapper, FieldDef, NewtypeWrapper, TypeDef, TypeRef};

/// How the constructor of a type fills one field from its argument.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Assignment {
    /// The constructor body's own statement for this kind of field.
    Templated,
    /// This expression, built from the argument.
    Direct(String),
    /// Nothing that can be shown to compile, so there is no initializer.
    Impossible,
}

/// The pointer the core field keeps its value behind.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pointer {
    None,
    Boxed,
    Shared,
    Cow,
}

fn pointer(field: &FieldDef) -> Option<Pointer> {
    Some(match field.core_wrapper {
        CoreWrapper::Arc => Pointer::Shared,
        CoreWrapper::Cow => Pointer::Cow,
        CoreWrapper::Box => Pointer::Boxed,
        CoreWrapper::ArcMutex | CoreWrapper::StaticStr => return None,
        CoreWrapper::None | CoreWrapper::Bytes if field.is_boxed => Pointer::Boxed,
        CoreWrapper::None | CoreWrapper::Bytes => Pointer::None,
    })
}

/// Whether the constructor body fills `field` through a serde round trip, which decodes into any
/// owned shape.
fn serde_round_trips(ty: &TypeDef, field: &FieldDef) -> bool {
    ty.has_serde
        && match &field.ty {
            TypeRef::Vec(element) => match element.as_ref() {
                // A `Duration` crosses as milliseconds, which its own serde form does not read.
                TypeRef::Named(_) | TypeRef::Duration => false,
                TypeRef::Primitive(_) | TypeRef::Bytes => true,
                _ => !field.sanitized,
            },
            TypeRef::String | TypeRef::Path | TypeRef::Json => !is_native_string(field),
            _ => false,
        }
}

/// The assignment of a newtype field that its kind of newtype decides, `None` for any other field.
fn newtype_assignment(ty: &TypeDef, field: &FieldDef, param: &str) -> Option<Assignment> {
    let wrapper = field.newtype_wrapper.as_deref()?;
    let unassignable = ty.serde_deserialization.unassignable_fields.contains(&field.name);
    let wrapped = ty.serde_deserialization.wrapped_value_fields.contains(&field.name);
    let json_bridged = field_needs_json_bridge(&field.ty, field.optional);
    // A newtype is re-wrapped through `Option` and `Vec` only, so nothing else may hold the value.
    let bare =
        pointer(field) == Some(Pointer::None) && matches!(field.vec_inner_core_wrapper, CoreWrapper::None) && !wrapped;
    if is_explicit_newtype(wrapper) {
        return Some(if bare && (json_bridged || !unassignable) {
            Assignment::Templated
        } else {
            Assignment::Impossible
        });
    }
    if bare || !is_legacy_scalar_newtype(wrapper, &field.ty) {
        return None;
    }
    Some(match pointer(field) {
        Some(pointer) if !json_bridged && !(unassignable && wrapped) => converted(ty, field, param, pointer),
        _ => Assignment::Impossible,
    })
}

/// Decide how the argument `param` fills `field` of `ty`.
pub(super) fn assignment(ty: &TypeDef, field: &FieldDef, param: &str, enum_kinds: EnumKinds<'_, '_>) -> Assignment {
    if let Some(assigned) = newtype_assignment(ty, field, param) {
        return assigned;
    }
    let unassignable = ty.serde_deserialization.unassignable_fields.contains(&field.name);
    let json_bridged = field_needs_json_bridge(&field.ty, field.optional);
    let templated_if = |condition: bool| {
        if condition {
            Assignment::Templated
        } else {
            Assignment::Impossible
        }
    };
    // Decoded from a JSON string into whatever the field declares.
    if json_bridged {
        return Assignment::Templated;
    }
    let Some(pointer) = pointer(field) else {
        return Assignment::Impossible;
    };
    let round_trips = serde_round_trips(ty, field);
    if unassignable {
        return templated_if(round_trips && !ty.has_lifetime_params);
    }
    match &field.ty {
        TypeRef::Named(name) if enum_kinds.contains(name) => templated_if(pointer == Pointer::None),
        TypeRef::Named(_) => templated_if(pointer != Pointer::Cow),
        TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Named(_)) => {
            let shared_enum = matches!(element.as_ref(), TypeRef::Named(name) if enum_kinds.contains(name))
                && !matches!(field.vec_inner_core_wrapper, CoreWrapper::None);
            templated_if(pointer == Pointer::None && !shared_enum)
        }
        _ if round_trips => Assignment::Templated,
        _ => converted(ty, field, param, pointer),
    }
}

/// The assignment of a field that is neither a named type nor decoded by serde.
fn converted(ty: &TypeDef, field: &FieldDef, param: &str, pointer: Pointer) -> Assignment {
    if field.sanitized {
        return Assignment::Impossible;
    }
    let newtype = field
        .newtype_wrapper
        .as_deref()
        .and_then(|wrapper| NewtypeWrapper::decode(wrapper).ok())
        .and_then(|decoded| decoded.tuple_path().map(str::to_string));
    let (element, is_list) = match &field.ty {
        TypeRef::Vec(element) => (element.as_ref(), true),
        other => (other, false),
    };
    let shared_element = !matches!(field.vec_inner_core_wrapper, CoreWrapper::None);
    let owned = pointer == Pointer::None && !field.is_set && !shared_element && newtype.is_none();
    let string_like = matches!(
        field.ty,
        TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json
    ) || is_list && !matches!(element, TypeRef::Primitive(_) | TypeRef::Bytes);
    let scalar_newtype = field
        .newtype_wrapper
        .as_deref()
        .is_some_and(|wrapper| is_legacy_scalar_newtype(wrapper, &field.ty));
    let durations = is_list && matches!(element, TypeRef::Duration);
    if owned && !durations && (ty.has_serde || !string_like)
        || scalar_newtype && pointer == Pointer::None && !shared_element
        || matches!(field.ty, TypeRef::Bytes) && newtype.is_none()
    {
        return Assignment::Templated;
    }
    // `String` and `PathBuf` convert into the unsized pointee too, as in `Arc<str>`.
    let text = newtype.is_none() && matches!(element, TypeRef::String | TypeRef::Path);
    if pointer == Pointer::Cow && !(text && !is_list) {
        return Assignment::Impossible;
    }
    let convert = |value: &str| -> Option<String> {
        let name = &field.name;
        let plain = match element {
            TypeRef::Primitive(_) | TypeRef::String => value.to_string(),
            TypeRef::Path => format!("std::path::PathBuf::from({value})"),
            TypeRef::Char => format!("{value}.parse().expect(\"one character for {name}\")"),
            TypeRef::Json => format!("::serde_json::from_str(&{value}).expect(\"valid JSON for {name}\")"),
            TypeRef::Duration => format!("std::time::Duration::from_millis({value})"),
            TypeRef::Bytes => format!("{value}.into()"),
            _ => return None,
        };
        let wrapped = match &newtype {
            Some(path) => format!("{path}({plain})"),
            None => plain,
        };
        Some(match (shared_element, text) {
            (false, _) => wrapped,
            (true, true) => format!("{wrapped}.into()"),
            (true, false) => format!("std::sync::Arc::new({wrapped})"),
        })
    };
    let behind_pointer = |value: String| match pointer {
        Pointer::None => value,
        _ if text && !is_list => format!("{value}.into()"),
        Pointer::Shared => format!("std::sync::Arc::new({value})"),
        Pointer::Boxed | Pointer::Cow => format!("Box::new({value})"),
    };
    let Some(one) = convert("value") else {
        return Assignment::Impossible;
    };
    if is_list {
        let items = if one != "value" {
            format!("{param}.into_iter().map(|value| {one}).collect()")
        // A set behind a pointer is not marked `is_set`, so the pointer also means "collect".
        } else if field.is_set || pointer != Pointer::None {
            format!("{param}.into_iter().collect()")
        } else {
            param.to_string()
        };
        Assignment::Direct(behind_pointer(items))
    } else if field.optional {
        let each = behind_pointer(one);
        Assignment::Direct(if each == "value" {
            param.to_string()
        } else {
            format!("{param}.map(|value| {each})")
        })
    } else {
        convert(param).map_or(Assignment::Impossible, |value| {
            Assignment::Direct(behind_pointer(value))
        })
    }
}
