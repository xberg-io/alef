//! `Vec<f32>` values at the positions the napi binding declares as `Float32Array`.

use crate::core::ir::{PrimitiveType, TypeDef, TypeRef};

/// The expression for a `Vec<f32>` value, directly or through `Option`. `None` leaves every other
/// value to the ordinary writer.
pub(in crate::e2e::codegen::typescript::test_file) fn node_float32_literal(
    value: &serde_json::Value,
    ty: &TypeRef,
) -> Option<String> {
    let ty = unwrap_optional(ty);
    let items = value.as_array().filter(|_| is_f32_vec(ty))?;
    let items: Vec<String> = items.iter().map(super::json_to_js).collect();
    Some(format!("Float32Array.from([{}])", items.join(", ")))
}

/// [`node_float32_literal`] for a struct field, which also promotes each row of a `Vec<Vec<f32>>`.
/// A parameter of that type stays a nested plain array.
pub(super) fn node_float32_field_literal(value: &serde_json::Value, ty: &TypeRef) -> Option<String> {
    match unwrap_optional(ty) {
        TypeRef::Vec(row) if is_f32_vec(row) => {
            let rows: Vec<String> = value
                .as_array()?
                .iter()
                .map(|value| node_float32_literal(value, row).unwrap_or_else(|| super::json_to_js(value)))
                .collect();
            Some(format!("[{}]", rows.join(", ")))
        }
        ty => node_float32_literal(value, ty),
    }
}

/// `type_defs` as the binding declares them once `flattened`'s fields move onto a tagged enum's
/// object: enum variant fields keep `Array<number>`, so its own `f32` vectors are widened.
pub(super) fn without_float32_fields(type_defs: &[TypeDef], flattened: &str) -> Vec<TypeDef> {
    let mut type_defs = type_defs.to_vec();
    let fields = type_defs
        .iter_mut()
        .filter(|definition| definition.name == flattened)
        .flat_map(|definition| &mut definition.fields);
    for field in fields {
        widen_f32(&mut field.ty);
    }
    type_defs
}

fn widen_f32(ty: &mut TypeRef) {
    match ty {
        TypeRef::Primitive(primitive @ PrimitiveType::F32) => *primitive = PrimitiveType::F64,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => widen_f32(inner),
        _ => {}
    }
}

/// The shape `backends::napi::type_map::is_f32_vec` promotes to `Float32Array`.
fn is_f32_vec(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Primitive(PrimitiveType::F32)))
}

fn unwrap_optional(ty: &TypeRef) -> &TypeRef {
    match ty {
        TypeRef::Optional(inner) => inner,
        other => other,
    }
}
