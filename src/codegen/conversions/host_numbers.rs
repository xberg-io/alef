//! Maps whose values a host holds as other numbers. R has only `i32` and `f64`, so a map field's
//! values are converted one by one, as a scalar field's is.

use super::ConversionConfig;
use super::helpers::{needs_f64_cast, needs_i32_cast};
use crate::codegen::checked_int::checked_r_number_expr;
use crate::core::ir::{PrimitiveType, TypeRef};

#[derive(Clone, Copy)]
enum Direction {
    ToCore,
    FromCore,
}

/// The initializer of a core field from the binding's, when `ty` is a map holding numbers the host
/// holds as another type.
pub(crate) fn to_core(name: &str, ty: &TypeRef, optional: bool, config: &ConversionConfig) -> Option<String> {
    field(name, ty, optional, config, Direction::ToCore)
}

/// The inverse of [`to_core`].
pub(crate) fn from_core(name: &str, ty: &TypeRef, optional: bool, config: &ConversionConfig) -> Option<String> {
    field(name, ty, optional, config, Direction::FromCore)
}

fn field(name: &str, ty: &TypeRef, optional: bool, config: &ConversionConfig, direction: Direction) -> Option<String> {
    let value = format!("val.{name}");
    expression(&value, name, ty, optional, config, direction).map(|expr| format!("{name}: {expr}"))
}

/// [`to_core`] as the expression alone, reading `value`.
pub(crate) fn value_to_core(
    value: &str,
    name: &str,
    ty: &TypeRef,
    optional: bool,
    config: &ConversionConfig,
) -> Option<String> {
    expression(value, name, ty, optional, config, Direction::ToCore)
}

fn expression(
    value: &str,
    name: &str,
    ty: &TypeRef,
    optional: bool,
    config: &ConversionConfig,
    direction: Direction,
) -> Option<String> {
    if !holds_cast_map(ty, config) {
        return None;
    }
    Some(if optional {
        format!("{value}.map(|v| {})", converted("v", ty, name, config, direction))
    } else {
        converted(value, ty, name, config, direction)
    })
}

/// Whether `ty` is a map holding numbers the host holds as another type.
pub(crate) fn holds_cast_map(ty: &TypeRef, config: &ConversionConfig) -> bool {
    match ty {
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_cast_map(inner, config),
        TypeRef::Map(_, value) => holds_cast_number(value, config),
        _ => false,
    }
}

fn holds_cast_number(ty: &TypeRef, config: &ConversionConfig) -> bool {
    match ty {
        TypeRef::Primitive(primitive) => {
            (config.cast_uints_to_i32 && needs_i32_cast(primitive))
                || (config.cast_large_ints_to_f64
                    && (needs_f64_cast(primitive) || matches!(primitive, PrimitiveType::F32)))
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) | TypeRef::Map(_, inner) => holds_cast_number(inner, config),
        _ => false,
    }
}

/// `value`, holding `ty`, converted towards `direction`. `name` is the field a range check names.
fn converted(value: &str, ty: &TypeRef, name: &str, config: &ConversionConfig, direction: Direction) -> String {
    if !holds_cast_number(ty, config) {
        return value.to_string();
    }
    let inner = |var: &str, ty: &TypeRef| converted(var, ty, name, config, direction);
    match ty {
        TypeRef::Primitive(primitive) => match (direction, primitive) {
            (Direction::ToCore, PrimitiveType::F32) => format!("{value} as f32"),
            (Direction::ToCore, _) => checked_r_number_expr(value, primitive, name),
            (Direction::FromCore, _) if needs_i32_cast(primitive) => format!("{value} as i32"),
            (Direction::FromCore, _) => format!("{value} as f64"),
        },
        TypeRef::Optional(element) => format!("{value}.map(|v| {})", inner("v", element)),
        TypeRef::Vec(element) => format!("{value}.into_iter().map(|v| {}).collect()", inner("v", element)),
        TypeRef::Map(_, element) => format!(
            "{value}.into_iter().map(|(k, v)| (k.into(), {})).collect()",
            inner("v", element)
        ),
        _ => value.to_string(),
    }
}
