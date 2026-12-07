//! Direct JS walk for a `HashMap<String, Vec<u8>>` field.
//!
//! The wasm binding stores such a field as one `JsValue` (wasm-bindgen has no map ABI), and
//! `serde_wasm_bindgen` decodes a byte sequence one JS number at a time. Reading a plain object
//! or `Map` and taking each value as a `Uint8Array` avoids that per-byte path; the serde branch is
//! reached only for a shape that is neither. ~keep

use crate::codegen::builder::RustFileBuilder;
use crate::core::ir::{ApiSurface, TypeRef};

/// Emitted only for an API with a `HashMap<String, Vec<u8>>`-shaped field.
pub(super) const JS_BYTES_MAP_HELPER: &str = r#"
/// Read a JS object or `Map` whose values are `Uint8Array`s into a Rust byte map.
fn __alef_js_bytes_map(value: &wasm_bindgen::JsValue) -> std::collections::HashMap<String, Vec<u8>> {
    fn bytes(value: wasm_bindgen::JsValue) -> Vec<u8> {
        match value.dyn_ref::<js_sys::Uint8Array>() {
            Some(bytes) => bytes.to_vec(),
            None => js_sys::Uint8Array::new(&value).to_vec(),
        }
    }
    let mut map = std::collections::HashMap::new();
    if value.is_instance_of::<js_sys::Map>() {
        let source: &js_sys::Map = value.unchecked_ref();
        let entries = source.entries();
        loop {
            let next = match entries.next() {
                Ok(next) => next,
                Err(_) => break,
            };
            if next.done() {
                break;
            }
            let pair = js_sys::Array::from(&next.value());
            if pair.length() >= 2 {
                let key = pair.get(0).as_string().unwrap_or_default();
                map.insert(key, bytes(pair.get(1)));
            }
        }
        map
    } else if value.is_object() {
        let source: &js_sys::Object = value.unchecked_ref();
        for key in js_sys::Object::keys(source).iter() {
            let key = key.as_string().unwrap_or_default();
            let item = js_sys::Reflect::get(source, &wasm_bindgen::JsValue::from_str(&key))
                .unwrap_or(wasm_bindgen::JsValue::UNDEFINED);
            map.insert(key, bytes(item));
        }
        map
    } else {
        serde_wasm_bindgen::from_value(value.clone()).unwrap_or_default()
    }
}
"#;

/// Whether `ty` is (or contains) the string-keyed map of bytes handled by [`JS_BYTES_MAP_HELPER`].
fn type_has_js_bytes_map(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Map(key, value) => {
            (matches!(key.as_ref(), TypeRef::String) && matches!(value.as_ref(), TypeRef::Bytes))
                || type_has_js_bytes_map(key)
                || type_has_js_bytes_map(value)
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => type_has_js_bytes_map(inner),
        _ => false,
    }
}

/// Add [`JS_BYTES_MAP_HELPER`] to the generated crate when this API uses it.
pub(super) fn add_helper_if_needed(builder: &mut RustFileBuilder, api: &ApiSurface) {
    if api_has_js_bytes_map(api) {
        builder.add_item(JS_BYTES_MAP_HELPER);
    }
}

/// Whether the generated wasm crate uses [`JS_BYTES_MAP_HELPER`].
fn api_has_js_bytes_map(api: &ApiSurface) -> bool {
    api.types.iter().any(|typ| {
        typ.fields.iter().any(|field| type_has_js_bytes_map(&field.ty))
            || typ.methods.iter().any(|method| {
                type_has_js_bytes_map(&method.return_type)
                    || method.params.iter().any(|param| type_has_js_bytes_map(&param.ty))
            })
    }) || api.functions.iter().any(|func| {
        type_has_js_bytes_map(&func.return_type) || func.params.iter().any(|param| type_has_js_bytes_map(&param.ty))
    }) || api.enums.iter().any(|enum_def| {
        enum_def
            .variants
            .iter()
            .any(|variant| variant.fields.iter().any(|field| type_has_js_bytes_map(&field.ty)))
    })
}
