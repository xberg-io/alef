//! Smart-pointer (`Arc<T>` / `Arc<Mutex<T>>`) conversions shared by the per-backend field
//! generators that build their own expressions (tagged-enum variants, flat enum field inits)
//! instead of going through the generic struct-field machinery.

use crate::core::ir::CoreWrapper;

/// Wraps an already-converted core value in the field's smart-pointer wrapper.
///
/// Returns `None` for every other [`CoreWrapper`], including wrappers whose conversion is not a
/// smart-pointer construction (`Cow`, `Bytes`, `Box` and similar).
pub(crate) fn wrap_smart_pointer(expr: &str, wrapper: &CoreWrapper) -> Option<String> {
    match wrapper {
        CoreWrapper::Arc => Some(format!("std::sync::Arc::new({expr})")),
        CoreWrapper::ArcMutex => Some(format!("std::sync::Arc::new(std::sync::Mutex::new({expr}))")),
        _ => None,
    }
}

/// Wraps an optional core value: `expr.map(|value| <wrapped>)`.
pub(crate) fn wrap_smart_pointer_in_option(expr: &str, wrapper: &CoreWrapper) -> Option<String> {
    match wrapper {
        // A bare function reference instead of `|value| std::sync::Arc::new(value)`: the closure
        // body is exactly a single by-value call matching its own parameter, which is what
        // `clippy::redundant_closure` flags in the generated crate. ~keep
        CoreWrapper::Arc => Some(format!("({expr}).map(std::sync::Arc::new)")),
        CoreWrapper::ArcMutex => Some(format!(
            "({expr}).map(|value| std::sync::Arc::new(std::sync::Mutex::new(value)))"
        )),
        _ => None,
    }
}

/// Unwraps a smart-pointer expression to an owned clone of the value it points at.
///
/// Returns `None` for every other [`CoreWrapper`].
pub(crate) fn unwrap_smart_pointer(expr: &str, wrapper: &CoreWrapper) -> Option<String> {
    match wrapper {
        CoreWrapper::Arc => Some(format!("(*{expr}).clone()")),
        CoreWrapper::ArcMutex => Some(format!(
            "({expr}).lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()"
        )),
        _ => None,
    }
}

/// Unwraps an optional smart-pointer value: `expr.map(|value| <unwrapped>)`.
pub(crate) fn unwrap_smart_pointer_in_option(expr: &str, wrapper: &CoreWrapper) -> Option<String> {
    unwrap_smart_pointer("value", wrapper).map(|unwrapped| format!("({expr}).map(|value| {unwrapped})"))
}

#[cfg(test)]
mod tests {
    use super::{
        unwrap_smart_pointer, unwrap_smart_pointer_in_option, wrap_smart_pointer, wrap_smart_pointer_in_option,
    };
    use crate::core::ir::CoreWrapper;

    #[test]
    fn wrap_arc_moves_the_converted_value_into_a_new_arc() {
        assert_eq!(
            wrap_smart_pointer("value.into()", &CoreWrapper::Arc).as_deref(),
            Some("std::sync::Arc::new(value.into())")
        );
        assert_eq!(
            wrap_smart_pointer_in_option("val.result.map(|v| v.into())", &CoreWrapper::Arc).as_deref(),
            Some("(val.result.map(|v| v.into())).map(std::sync::Arc::new)")
        );
    }

    #[test]
    fn wrap_arc_mutex_builds_both_shared_and_mutable_layers() {
        assert_eq!(
            wrap_smart_pointer("value", &CoreWrapper::ArcMutex).as_deref(),
            Some("std::sync::Arc::new(std::sync::Mutex::new(value))")
        );
    }

    #[test]
    fn unwrap_arc_deref_clones_the_shared_value() {
        assert_eq!(
            unwrap_smart_pointer("result", &CoreWrapper::Arc).as_deref(),
            Some("(*result).clone()")
        );
        assert_eq!(
            unwrap_smart_pointer_in_option("result", &CoreWrapper::Arc).as_deref(),
            Some("(result).map(|value| (*value).clone())")
        );
    }

    #[test]
    fn unwrap_arc_mutex_locks_before_cloning() {
        assert_eq!(
            unwrap_smart_pointer("result", &CoreWrapper::ArcMutex).as_deref(),
            Some("(result).lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()")
        );
    }

    #[test]
    fn non_pointer_wrappers_are_left_to_the_callers_own_conversion() {
        for wrapper in [
            CoreWrapper::None,
            CoreWrapper::Cow,
            CoreWrapper::Bytes,
            CoreWrapper::Box,
            CoreWrapper::StaticStr,
        ] {
            assert_eq!(wrap_smart_pointer("value", &wrapper), None);
            assert_eq!(wrap_smart_pointer_in_option("value", &wrapper), None);
            assert_eq!(unwrap_smart_pointer("value", &wrapper), None);
            assert_eq!(unwrap_smart_pointer_in_option("value", &wrapper), None);
        }
    }
}
