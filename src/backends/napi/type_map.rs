use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{PrimitiveType, TypeRef};
use ahash::AHashSet;
use std::borrow::Cow;

/// The napi typed array a `Vec<f32>` crosses as. A `Vec<f64>`/`Array<number>` would widen every
/// element to a JS double; `Float32Array` keeps the four-byte width and copies through one typed
/// array rather than one `napi_set_element` per element.
pub const FLOAT32_ARRAY: &str = "napi::bindgen_prelude::Float32Array";

/// True for the `Vec<f32>` shape that crosses as a [`FLOAT32_ARRAY`].
pub fn is_f32_vec(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Primitive(PrimitiveType::F32)))
}

/// Map an IR type to the NAPI boundary type, promoting a direct (or optional direct) `Vec<f32>` to
/// a [`FLOAT32_ARRAY`]. Every other shape keeps the backend mapper's mapping.
pub fn boundary_type(mapper: &NapiMapper, ty: &TypeRef) -> String {
    if is_f32_vec(ty) {
        FLOAT32_ARRAY.to_string()
    } else if let TypeRef::Optional(inner) = ty {
        format!("Option<{}>", boundary_type(mapper, inner))
    } else {
        mapper.map_type(ty)
    }
}

/// Binding-side wrappers for 64-bit integers.
///
/// `NAPI-RS` decodes a JS number into `i64` with `napi_get_value_int64`, which truncates a
/// fractional value and saturates a value beyond the range before the binding runs. These
/// wrappers validate the exact JS value at the napi boundary instead, refuse to return an
/// unsigned value a number cannot hold, and are reserved identifiers: the mapper must never apply the `Js` prefix to them.
pub const ALEF_NAPI_INT64: &str = "AlefNapiInt64";
pub const ALEF_NAPI_UINT64: &str = "AlefNapiUint64";
pub const ALEF_NAPI_USIZE: &str = "AlefNapiUsize";

/// The validating wrapper a 64-bit integer input is declared with, if it needs one.
pub fn validated_integer_wrapper(primitive: &PrimitiveType) -> Option<&'static str> {
    match primitive {
        PrimitiveType::I64 => Some(ALEF_NAPI_INT64),
        PrimitiveType::U64 => Some(ALEF_NAPI_UINT64),
        PrimitiveType::Usize => Some(ALEF_NAPI_USIZE),
        _ => None,
    }
}

pub fn is_validated_integer_wrapper(name: &str) -> bool {
    name == ALEF_NAPI_INT64 || name == ALEF_NAPI_UINT64 || name == ALEF_NAPI_USIZE
}

/// TypeMapper for NAPI bindings.
/// `u64` and `usize` map to checking wrappers; `isize` maps to `i64`.
/// Named types get a configurable prefix (defaults to "Js").
/// Trait types are mapped to JsVisitorRef (a Clone-able wrapper around Object<'static>).
pub struct NapiMapper {
    pub prefix: String,
    /// Names of types in the IR that are trait definitions (TypeDef::is_trait == true).
    pub trait_type_names: AHashSet<String>,
    /// Names of capsule types configured under `[crates.node.capsule_types]`.
    /// These reference an external ecosystem-library type — no `Js` prefix.
    pub capsule_type_names: AHashSet<String>,
}

impl NapiMapper {
    pub fn new(prefix: String) -> Self {
        Self {
            prefix,
            trait_type_names: AHashSet::new(),
            capsule_type_names: AHashSet::new(),
        }
    }

    pub fn with_traits_and_capsules(
        prefix: String,
        trait_type_names: AHashSet<String>,
        capsule_type_names: AHashSet<String>,
    ) -> Self {
        Self {
            prefix,
            trait_type_names,
            capsule_type_names,
        }
    }
}

impl TypeMapper for NapiMapper {
    fn primitive(&self, prim: &PrimitiveType) -> Cow<'static, str> {
        Cow::Borrowed(match prim {
            PrimitiveType::Bool => "bool",
            PrimitiveType::U8 => "u8",
            PrimitiveType::U16 => "u16",
            PrimitiveType::U32 => "u32",
            PrimitiveType::U64 => ALEF_NAPI_UINT64,
            PrimitiveType::I8 => "i8",
            PrimitiveType::I16 => "i16",
            PrimitiveType::I32 => "i32",
            PrimitiveType::I64 => "i64",
            PrimitiveType::F32 => "f64",
            PrimitiveType::F64 => "f64",
            PrimitiveType::Usize => ALEF_NAPI_USIZE,
            PrimitiveType::Isize => "i64",
        })
    }

    fn named<'a>(&self, name: &'a str) -> Cow<'a, str> {
        if is_validated_integer_wrapper(name) {
            Cow::Borrowed(name)
        } else if self.trait_type_names.contains(name) {
            Cow::Borrowed("JsVisitorRef")
        } else if self.capsule_type_names.contains(name) {
            Cow::Borrowed(name)
        } else if name == "Value" {
            Cow::Borrowed("serde_json::Value")
        } else {
            Cow::Owned(format!("{}{name}", self.prefix))
        }
    }

    /// A JS object's keys are strings, and NAPI converts no map keyed by a number or boolean.
    fn map(&self, key: &str, value: &str) -> String {
        let is_number =
            is_validated_integer_wrapper(key) || ["bool", "u8", "u16", "u32", "i8", "i16", "i32", "i64"].contains(&key);
        let key = if is_number { "String" } else { key };
        format!("HashMap<{key}, {value}>")
    }

    /// NAPI uses i64 for Duration (JS numbers are 53-bit safe).
    fn duration(&self) -> Cow<'static, str> {
        Cow::Borrowed("i64")
    }

    /// NAPI v3's `serde-json` feature provides FromNapiValue/ToNapiValue for
    /// `serde_json::Value`, so JS callers can pass arbitrary objects/values
    /// directly without first stringifying them.
    fn json(&self) -> Cow<'static, str> {
        Cow::Borrowed("serde_json::Value")
    }

    /// NAPI v3 keeps `Buffer` under `napi::bindgen_prelude::Buffer`. Using `Vec<u8>`
    /// would cause napi to treat the field as a JS `Array` and call
    /// `napi_get_array_length` on it — which fails with "Failed to get Array length"
    /// when JS passes a `Buffer`/`Uint8Array` (which is what test fixtures emit).
    /// `Buffer` accepts both `Buffer` and `Uint8Array` from JS and gives Rust
    /// borrowed access to the bytes without copying.
    fn bytes(&self) -> Cow<'static, str> {
        Cow::Borrowed("napi::bindgen_prelude::Buffer")
    }

    fn error_wrapper(&self) -> &str {
        "Result"
    }
}
