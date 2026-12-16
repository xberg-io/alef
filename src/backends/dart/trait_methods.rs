//! Shared classification of Dart trait-method shapes.
//!
//! The Dart-facing abstract class and the Rust-side callback bridge must agree on
//! which trait methods are surfaced, which are optional callbacks, and which are
//! left to the trait's Rust default body. Keeping the predicates here prevents the
//! two emitters from drifting: a method omitted from Dart must also be omitted from
//! the factory and the bridge impl, and a method emitted as optional must have an
//! optional callback and a default delegate.

use crate::core::ir::{MethodDef, ReceiverKind};

/// Methods without a receiver (or explicitly marked static) cannot be dispatched
/// through the per-instance callback struct the Dart bridge stores in `Arc<dyn Trait>`.
pub(crate) fn is_static_trait_method(method: &MethodDef) -> bool {
    method.is_static || method.receiver.is_none()
}

/// Whether the method can be forwarded through a shared `&self` bridge delegate.
pub(crate) fn has_shared_receiver(method: &MethodDef) -> bool {
    !is_static_trait_method(method) && matches!(method.receiver, Some(ReceiverKind::Ref))
}

/// A Rust-defaulted method that can be exposed as an optional Dart callback.
///
/// Async methods, fallible methods (`error_type`), Plugin super-traits and
/// `type_alias` bridges are supported by the guard/delegate machinery. Borrowed
/// returns and non-`&self` receivers are not: they stay out of the bridged surface
/// so callers inherit the trait's Rust default implementation.
pub(crate) fn is_optional_callback_method(method: &MethodDef) -> bool {
    method.has_default_impl && has_shared_receiver(method) && !method.returns_ref
}

/// Whether a trait method participates in the Dart callback bridge at all.
///
/// Required instance methods must be bridged. Defaulted methods participate only
/// when they are optional-callback-capable; every other defaulted shape is omitted
/// so Rust's default body runs, and static methods are excluded because a static
/// trait function has no `self` to reach a per-instance callback field.
pub(crate) fn is_bridged_method(method: &MethodDef) -> bool {
    !is_static_trait_method(method) && (!method.has_default_impl || is_optional_callback_method(method))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn method(receiver: Option<ReceiverKind>, defaulted: bool) -> MethodDef {
        MethodDef {
            name: "sample".to_string(),
            receiver,
            has_default_impl: defaulted,
            ..Default::default()
        }
    }

    #[test]
    fn defaulted_shared_reference_methods_are_optional_callbacks() {
        assert!(is_optional_callback_method(&method(Some(ReceiverKind::Ref), true)));
        assert!(is_bridged_method(&method(Some(ReceiverKind::Ref), true)));
    }

    #[test]
    fn non_forwardable_defaulted_shapes_stay_out_of_the_bridge() {
        for method in [
            method(Some(ReceiverKind::RefMut), true),
            method(Some(ReceiverKind::Owned), true),
            method(None, true),
            MethodDef {
                is_static: true,
                ..method(Some(ReceiverKind::Ref), true)
            },
        ] {
            assert!(!is_optional_callback_method(&method));
            assert!(!is_bridged_method(&method));
        }
        let mut returns_ref = method(Some(ReceiverKind::Ref), true);
        returns_ref.returns_ref = true;
        assert!(!is_optional_callback_method(&returns_ref));
        assert!(!is_bridged_method(&returns_ref));
    }

    #[test]
    fn required_instance_methods_stay_required_but_static_ones_do_not_bridge() {
        for receiver in [ReceiverKind::Ref, ReceiverKind::RefMut, ReceiverKind::Owned] {
            let required = method(Some(receiver), false);
            assert!(!is_optional_callback_method(&required));
            assert!(is_bridged_method(&required));
        }
        assert!(!is_bridged_method(&method(None, false)));
    }
}
