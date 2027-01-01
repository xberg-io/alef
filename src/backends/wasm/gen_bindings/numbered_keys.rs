//! Maps with integer or bool keys, read back from JavaScript.
//!
//! The binding hands a map out as a plain object, and callers write one the same way, so its keys
//! arrive as strings. `serde_wasm_bindgen` does not parse them; `serde_json` does. ~keep

use crate::core::ir::{ApiSurface, TypeRef};

const DECODE: &str = "serde_wasm_bindgen::from_value";
const HELPER_NAME: &str = "__alef_from_js";

/// A `Map` with number keys is read directly; only what that refuses goes through `serde_json`,
/// and a value neither accepts keeps the first error. ~keep
const HELPER: &str = r#"
/// `serde_wasm_bindgen::from_value`, also reading the string keys of a plain object as numbers.
fn __alef_from_js<T: serde::de::DeserializeOwned>(value: wasm_bindgen::JsValue) -> Result<T, serde_wasm_bindgen::Error> {
    serde_wasm_bindgen::from_value::<T>(value.clone()).or_else(|error| {
        serde_wasm_bindgen::from_value::<serde_json::Value>(value)
            .ok()
            .and_then(|json| serde_json::from_value::<T>(json).ok())
            .ok_or(error)
    })
}
"#;

/// Route every decode in `content` through the helper when the API has such a map.
pub(super) fn read_numbered_keys(content: String, api: &ApiSurface) -> String {
    if !has_numbered_map(api) || !content.contains(DECODE) {
        return content;
    }
    let mut routed = content.replace(DECODE, HELPER_NAME);
    routed.push_str(HELPER);
    routed
}

fn has_numbered_map(api: &ApiSurface) -> bool {
    let fields = api.types.iter().flat_map(|typ| &typ.fields);
    let variant_fields = api
        .enums
        .iter()
        .flat_map(|en| &en.variants)
        .flat_map(|variant| &variant.fields);
    let methods = api.types.iter().flat_map(|typ| &typ.methods);
    let method_types = methods.flat_map(|method| method.params.iter().map(|p| &p.ty).chain([&method.return_type]));
    let function_types = api
        .functions
        .iter()
        .flat_map(|function| function.params.iter().map(|p| &p.ty).chain([&function.return_type]));
    fields
        .chain(variant_fields)
        .map(|field| &field.ty)
        .chain(method_types)
        .chain(function_types)
        .any(is_numbered)
}

fn is_numbered(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Map(key, value) => matches!(key.as_ref(), TypeRef::Primitive(_)) || is_numbered(value),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => is_numbered(inner),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{HELPER, read_numbered_keys};
    use crate::core::ir::{ApiSurface, FieldDef, PrimitiveType, TypeDef, TypeRef};

    #[test]
    fn decodes_are_rerouted_only_for_an_api_with_a_numbered_map() {
        let surface = |key: TypeRef| ApiSurface {
            types: vec![TypeDef {
                fields: vec![FieldDef {
                    ty: TypeRef::Map(Box::new(key), Box::new(TypeRef::String)),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        let source = "let a = serde_wasm_bindgen::from_value::<A>(v);".to_string();

        let numbered = surface(TypeRef::Primitive(PrimitiveType::U32));
        assert_eq!(
            read_numbered_keys(source.clone(), &numbered),
            format!("let a = __alef_from_js::<A>(v);{HELPER}")
        );
        assert_eq!(read_numbered_keys(source.clone(), &surface(TypeRef::String)), source);
    }
}
