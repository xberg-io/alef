//! What an `ArgMapping::element_type` hint names when it names a scalar rather than a DTO.
//!
//! The hint is written in Rust spelling (`u32`), sometimes in a host's (`float`, `Integer`).
//! Every backend that treats an unrecognized hint as a DTO name must ask here first: there is no
//! `u32` class to import or deserialize into.

use crate::core::ir::PrimitiveType;

/// A scalar element of a `json_object` array argument.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ScalarElement {
    String,
    Bool,
    I8,
    U8,
    I16,
    U16,
    I32,
    U32,
    I64,
    U64,
    F32,
    F64,
}

pub(crate) fn scalar_element(hint: &str) -> Option<ScalarElement> {
    Some(match hint.trim() {
        "String" | "string" | "str" | "&str" => ScalarElement::String,
        "bool" | "boolean" | "Boolean" => ScalarElement::Bool,
        "i8" | "Byte" => ScalarElement::I8,
        "u8" => ScalarElement::U8,
        "i16" | "Short" => ScalarElement::I16,
        "u16" => ScalarElement::U16,
        "i32" | "int" | "Integer" => ScalarElement::I32,
        "u32" => ScalarElement::U32,
        "i64" | "isize" | "Long" => ScalarElement::I64,
        "u64" | "usize" => ScalarElement::U64,
        "f32" | "float" | "Float" => ScalarElement::F32,
        "f64" | "double" | "Double" => ScalarElement::F64,
        _ => return None,
    })
}

impl ScalarElement {
    /// The IR primitive this element is, so a backend can ask its own type mapping. `None` for a
    /// string. A host-spelled hint resolves to the signed width it names.
    pub(crate) fn primitive(self) -> Option<PrimitiveType> {
        Some(match self {
            Self::String => return None,
            Self::Bool => PrimitiveType::Bool,
            Self::I8 => PrimitiveType::I8,
            Self::U8 => PrimitiveType::U8,
            Self::I16 => PrimitiveType::I16,
            Self::U16 => PrimitiveType::U16,
            Self::I32 => PrimitiveType::I32,
            Self::U32 => PrimitiveType::U32,
            Self::I64 => PrimitiveType::I64,
            Self::U64 => PrimitiveType::U64,
            Self::F32 => PrimitiveType::F32,
            Self::F64 => PrimitiveType::F64,
        })
    }
}
