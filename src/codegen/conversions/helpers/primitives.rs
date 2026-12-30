use crate::core::ir::{PrimitiveType, TypeRef};

/// True for a direct `Vec<f32>` (not `Option<Vec<f32>>` or a nested vector).
pub(crate) fn is_f32_vec(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Primitive(PrimitiveType::F32)))
}

/// The conversion of the field `name` for a map with `f32` leaves in its values, casting each leaf to
/// `target`, for a binding that widens `f32` to `f64`. `None` for any other type.
pub(crate) fn f32_map_conversion(name: &str, ty: &TypeRef, optional: bool, target: &str) -> Option<String> {
    let (map, optional) = match ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, optional),
    };
    let TypeRef::Map(_, value) = map else {
        return None;
    };
    if !value.contains_f32() {
        return None;
    }
    Some(if optional {
        format!("{name}: val.{name}.map(|m| {})", cast_f32_leaves(map, "m", target))
    } else {
        format!("{name}: {}", cast_f32_leaves(map, &format!("val.{name}"), target))
    })
}

/// `expr`, of type `ty`, with every `f32` leaf cast to `target`.
pub(crate) fn cast_f32_leaves(ty: &TypeRef, expr: &str, target: &str) -> String {
    match ty {
        TypeRef::Primitive(PrimitiveType::F32) => format!("{expr} as {target}"),
        TypeRef::Optional(inner) => format!("{expr}.map(|o| {})", cast_f32_leaves(inner, "o", target)),
        TypeRef::Vec(inner) => format!(
            "{expr}.into_iter().map(|x| {}).collect()",
            cast_f32_leaves(inner, "x", target)
        ),
        TypeRef::Map(_, value) => format!(
            "{expr}.into_iter().map(|(k, v)| (k.into(), {})).collect()",
            cast_f32_leaves(value, "v", target)
        ),
        _ => expr.to_owned(),
    }
}

/// Returns true if a primitive type needs i64 casting (NAPI/PHP — JS/PHP lack native u64).
pub(crate) fn needs_i64_cast(p: &PrimitiveType) -> bool {
    matches!(p, PrimitiveType::U64 | PrimitiveType::Usize | PrimitiveType::Isize)
}

/// Returns true if a primitive type needs i32 casting (extendr — R maps small ints to i32).
pub(crate) fn needs_i32_cast(p: &PrimitiveType) -> bool {
    matches!(
        p,
        PrimitiveType::U8 | PrimitiveType::U16 | PrimitiveType::U32 | PrimitiveType::I8 | PrimitiveType::I16
    )
}

/// Returns true if a primitive type needs f64 casting (extendr — R maps large ints and f32 to f64).
///
/// Includes `I64` because the extendr `TypeMapper` maps `PrimitiveType::I64` to `"f64"` (R has
/// no native i64), so binding structs store `i64` fields as `f64`. Cast conversions must mirror
/// this mapping in both binding→core and core→binding From impls.
pub(crate) fn needs_f64_cast(p: &PrimitiveType) -> bool {
    matches!(
        p,
        PrimitiveType::U64 | PrimitiveType::I64 | PrimitiveType::Usize | PrimitiveType::Isize | PrimitiveType::F32
    )
}

/// Returns the core primitive type string for cast primitives.
pub(crate) fn core_prim_str(p: &PrimitiveType) -> &'static str {
    match p {
        PrimitiveType::U64 => "u64",
        PrimitiveType::Usize => "usize",
        PrimitiveType::Isize => "isize",
        PrimitiveType::F32 => "f32",
        PrimitiveType::Bool => "bool",
        PrimitiveType::U8 => "u8",
        PrimitiveType::U16 => "u16",
        PrimitiveType::U32 => "u32",
        PrimitiveType::I8 => "i8",
        PrimitiveType::I16 => "i16",
        PrimitiveType::I32 => "i32",
        PrimitiveType::I64 => "i64",
        PrimitiveType::F64 => "f64",
    }
}

/// Returns the binding primitive type string for cast primitives (core→binding direction).
pub(crate) fn binding_prim_str(p: &PrimitiveType) -> &'static str {
    match p {
        PrimitiveType::U64 | PrimitiveType::Usize | PrimitiveType::Isize => "i64",
        PrimitiveType::F32 => "f64",
        PrimitiveType::Bool => "bool",
        PrimitiveType::U8 | PrimitiveType::U16 | PrimitiveType::U32 => "i32",
        PrimitiveType::I8 | PrimitiveType::I16 | PrimitiveType::I32 => "i32",
        PrimitiveType::I64 => "i64",
        PrimitiveType::F64 => "f64",
    }
}
