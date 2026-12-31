//! Conversions between the facade's Dart types and the ones flutter_rust_bridge declares.
//!
//! The bridge crate carries `u64` and `usize` as `u64`, widens every other integer to `i64`, and
//! carries a `Duration` as `i64` milliseconds. flutter_rust_bridge declares the `i64` values as
//! `PlatformInt64`: an `int` natively, a `BigInt` on web. The facade shows those as `int` and
//! `Duration` on every platform.

use crate::backends::dart::type_map::dart_primitive_is_bigint;
use crate::core::ir::{PrimitiveType, TypeRef};

/// Whether the bridge declares `ty` as `PlatformInt64`.
pub(super) fn is_platform_int64(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Duration => true,
        TypeRef::Primitive(primitive) => {
            !dart_primitive_is_bigint(primitive)
                && !matches!(primitive, PrimitiveType::Bool | PrimitiveType::F32 | PrimitiveType::F64)
        }
        _ => false,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Direction {
    ToBridge,
    FromBridge,
}

/// The Dart expression converting `value`, a local variable, or `None` when it passes as it is.
pub(super) fn convert(ty: &TypeRef, value: &str, direction: Direction) -> Option<String> {
    convert_at(ty, value, direction, 0)
}

fn convert_at(ty: &TypeRef, value: &str, direction: Direction, depth: usize) -> Option<String> {
    match ty {
        ty if is_platform_int64(ty) => Some(match (direction, ty) {
            (Direction::ToBridge, TypeRef::Duration) => format!("PlatformInt64Util.from({value}.inMilliseconds)"),
            (Direction::ToBridge, _) => format!("PlatformInt64Util.from({value})"),
            (Direction::FromBridge, TypeRef::Duration) => format!("Duration(milliseconds: {value}.toInt())"),
            (Direction::FromBridge, _) => format!("{value}.toInt()"),
        }),
        TypeRef::Optional(inner) => {
            convert_at(inner, value, direction, depth).map(|converted| format!("{value} == null ? null : {converted}"))
        }
        TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Duration) => Some(match direction {
            Direction::ToBridge => format!("Int64List.fromList([for (final d in {value}) d.inMilliseconds])"),
            Direction::FromBridge => {
                format!("[for (final ms in {value}) Duration(milliseconds: ms.toInt())]")
            }
        }),
        // Every other numeric vector is a typed list on both sides.
        TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Primitive(p) if *p != PrimitiveType::Bool) => None,
        TypeRef::Vec(element) => {
            let item = format!("v{depth}");
            convert_at(element, &item, direction, depth + 1)
                .map(|converted| format!("[for (final {item} in {value}) {converted}]"))
        }
        TypeRef::Map(key_ty, value_ty) => {
            let (key, item) = (format!("k{depth}"), format!("v{depth}"));
            let converted_key = convert_at(key_ty, &key, direction, depth + 1);
            let converted_item = convert_at(value_ty, &item, direction, depth + 1);
            if converted_key.is_none() && converted_item.is_none() {
                return None;
            }
            let converted_key = converted_key.unwrap_or_else(|| key.clone());
            let converted_item = converted_item.unwrap_or_else(|| item.clone());
            Some(format!(
                "{{for (final MapEntry(key: {key}, value: {item}) in {value}.entries) {converted_key}: {converted_item}}}"
            ))
        }
        _ => None,
    }
}
