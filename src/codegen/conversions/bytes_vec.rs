//! Field conversions for a list of byte payloads (`Vec<Vec<u8>>`, `Vec<bytes::Bytes>` and
//! `Vec<Arc<bytes::Bytes>>`). The IR does not tell the element types apart, so one expression has to
//! fit all of them: every element goes through `Vec<u8>` and the target type is left to inference.

use crate::core::ir::{CoreWrapper, FieldDef, TypeRef};

/// Whether the field is a (possibly optional) list of byte payloads that converts element by element.
pub(crate) fn is_bytes_list(field: &FieldDef) -> bool {
    let list = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    matches!(list, TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Bytes))
        && !field.sanitized
        && field.newtype_wrapper.is_none()
        && field.core_wrapper == CoreWrapper::None
}

/// Binding-to-core expression for `source`, a list of binding byte payloads.
pub(crate) fn bytes_list_to_core(source: &str, field: &FieldDef) -> String {
    let element = if field.vec_inner_core_wrapper == CoreWrapper::Arc {
        "|v| std::sync::Arc::new(Vec::<u8>::from(v).into())"
    } else {
        "|v| Vec::<u8>::from(v).into()"
    };
    map_list(source, element, field)
}

/// Core-to-binding expression for `source`, a list of core byte payloads. `to_vec` reaches the
/// bytes through an `Arc` as well.
pub(crate) fn bytes_list_from_core(source: &str, field: &FieldDef) -> String {
    map_list(source, "|v| v.to_vec().into()", field)
}

fn map_list(source: &str, element: &str, field: &FieldDef) -> String {
    let mapped = format!("into_iter().map({element}).collect()");
    if field.optional || matches!(field.ty, TypeRef::Optional(_)) {
        format!("{source}.map(|list| list.{mapped})")
    } else {
        format!("{source}.{mapped}")
    }
}

/// `wasm-bindgen` has no nested-vector ABI, so the wasm binding holds the list in a `JsValue`.
pub(crate) fn jsvalue_bytes_list_to_core(name: &str, field: &FieldDef) -> String {
    // A value the host sends that does not decode is an error to report, not an empty or absent list.
    let decode = "serde_wasm_bindgen::from_value::<Vec<Vec<u8>>>";
    let throw = "unwrap_or_else(|error| wasm_bindgen::throw_val(wasm_bindgen::JsValue::from_str(&error.to_string())))";
    let decoded = if field.optional || matches!(field.ty, TypeRef::Optional(_)) {
        format!(
            "val.{name}.as_ref().filter(|v| !v.is_null() && !v.is_undefined()).map(|v| {decode}(v.clone()).{throw})"
        )
    } else {
        format!("{decode}(val.{name}.clone()).{throw}")
    };
    bytes_list_to_core(&decoded, field)
}

/// The list as an array of `Uint8Array`, for a wasm binding's `JsValue` field.
///
/// `flattened` is true for a field of `Option<Option<..>>`, whose two `None`s both read as `None`.
pub(crate) fn jsvalue_bytes_list_from_core(name: &str, field: &FieldDef, flattened: bool) -> String {
    let array = |source: &str| {
        format!("js_sys::Array::from_iter({source}.iter().map(|v| js_sys::Uint8Array::from(&v[..]))).into()")
    };
    if flattened {
        format!(
            "val.{name}.as_ref().and_then(|list| list.as_ref()).map(|list| {})",
            array("list")
        )
    } else if field.optional || matches!(field.ty, TypeRef::Optional(_)) {
        format!("val.{name}.as_ref().map(|list| {})", array("list"))
    } else {
        array(&format!("val.{name}"))
    }
}
