//! Range-checked integer conversions for hosts that hand unsigned values over as signed ones.
//!
//! PHP and Dart carry `u64`, `usize` and durations as `i64`. An `as` cast would turn `-1` into the
//! largest unsigned value, so the generated conversions go through `try_from` instead. They sit in
//! infallible `From` impls, so a value the target cannot hold panics with the name of the value:
//! flutter_rust_bridge throws a panic in Dart, and the PHP methods catch it and throw.

use crate::codegen::conversions::helpers::{core_prim_str, needs_f64_cast};
use crate::core::ir::PrimitiveType;

/// A Rust expression converting the integer `value` into `target`, naming `name` when it does not
/// fit.
pub(crate) fn checked_int_expr(value: &str, target: &str, name: &str) -> String {
    format!("{target}::try_from({value}).unwrap_or_else(|_| panic!(\"`{name}` is outside the valid {target} range\"))")
}

/// [`checked_int_expr`] for a `Duration` carried as a signed number of milliseconds.
pub(crate) fn checked_millis_expr(value: &str, name: &str) -> String {
    format!(
        "std::time::Duration::from_millis({})",
        checked_int_expr(value, "u64", name)
    )
}

/// Whether a host that carries `primitive` as an R integer or double (extendr) can hand over a
/// value `primitive` cannot hold.
pub(crate) fn needs_host_check(primitive: &PrimitiveType) -> bool {
    !matches!(
        primitive,
        PrimitiveType::Bool | PrimitiveType::I32 | PrimitiveType::F32 | PrimitiveType::F64
    )
}

/// `value`, an R integer or double, converted to `primitive`.
///
/// A value the type cannot hold, or a double with a fraction, panics with `name`.
pub(crate) fn checked_r_number_expr(value: &str, primitive: &PrimitiveType, name: &str) -> String {
    let target = core_prim_str(primitive);
    if !needs_host_check(primitive) {
        format!("{value} as {target}")
    } else if needs_f64_cast(primitive) {
        format!(
            "{{ let number: f64 = {value}; if number.fract() != 0.0 || number < {target}::MIN as f64 \
             || number >= {target}::MAX as f64 + 1.0 {{ panic!(\"`{name}` is outside the valid {target} range\") }} \
             number as {target} }}"
        )
    } else {
        checked_int_expr(value, target, name)
    }
}

/// A 64-bit integer `value` converted to an R double, panicking with `name` when the double cannot
/// hold it exactly.
pub(crate) fn exact_r_double_expr(value: &str, name: &str) -> String {
    format!(
        "{{ let integer = {value}; assert!((integer as i128).unsigned_abs() <= 1 << f64::MANTISSA_DIGITS, \
         \"`{name}` does not fit an R double exactly\"); integer as f64 }}"
    )
}
