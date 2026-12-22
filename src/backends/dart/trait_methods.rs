//! Shared classification of Dart trait-method shapes.
//!
//! The Dart-facing abstract class and the Rust-side callback bridge must agree on
//! which trait methods are surfaced, which are optional callbacks, and which are
//! left to the trait's Rust default body. Keeping the predicates here prevents the
//! two emitters from drifting: a method omitted from Dart must also be omitted from
//! the factory and the bridge impl, and a method emitted as optional must have an
//! optional callback and a default delegate.

use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeRef};

/// Methods without a receiver (or explicitly marked static) cannot be dispatched
/// through the per-instance callback struct the Dart bridge stores in `Arc<dyn Trait>`.
pub(crate) fn is_static_trait_method(method: &MethodDef) -> bool {
    method.is_static || method.receiver.is_none()
}

/// Whether a default delegate can forward the method as `Trait::method(self.0, ...)`. Other
/// receivers only share access to the callback struct, so they repeat the callback dispatch.
pub(crate) fn has_shared_receiver(method: &MethodDef) -> bool {
    !is_static_trait_method(method) && matches!(method.receiver, Some(ReceiverKind::Ref))
}

/// A Rust-defaulted method that can be exposed as an optional Dart callback.
///
/// The receiver kind is irrelevant: a callback is read through shared access to the callback
/// struct, and the omitted-callback fallback runs the default body on a delegate value the
/// generated method owns, which satisfies `&self`, `&mut self` and `self` alike. Borrowed
/// returns cannot outlive that delegate, so they stay unbridged (see [`unbridged_reason`]).
pub(crate) fn is_optional_callback_method(method: &MethodDef) -> bool {
    method.has_default_impl && !is_static_trait_method(method) && !method.returns_ref
}

/// The trait named by a `Box<dyn Trait>` parameter, or `None` for any other parameter. The Rust
/// bridge function and the Dart facade must both take the trait bridge handle for it. ~keep
pub(crate) fn boxed_trait_param_name(p: &ParamDef) -> Option<&str> {
    let TypeRef::Named(name) = &p.ty else {
        return None;
    };
    let original = p.original_type.as_deref()?.trim();
    let boxed = original
        .strip_prefix("Option<")
        .and_then(|rest| rest.strip_suffix('>'))
        .unwrap_or(original);
    boxed
        .strip_prefix("Box<dyn ")
        .is_some_and(|rest| rest.starts_with(name.as_str()))
        .then_some(name.as_str())
}

/// The bridge handle type the Dart caller passes in place of the trait object.
pub(crate) fn boxed_trait_handle_type(trait_name: &str, optional: bool) -> String {
    let handle = format!("{trait_name}DartImpl");
    if optional { format!("Option<{handle}>") } else { handle }
}

/// Why a method gets no Dart callback, or `None` when it is bridged. Generation reports every
/// such method: a host has no way to implement it.
pub(crate) fn unbridged_reason(method: &MethodDef) -> Option<&'static str> {
    if is_static_trait_method(method) {
        Some("a static trait function has no instance to carry a callback")
    } else if method.has_default_impl && method.returns_ref {
        Some("a defaulted method returning a borrow cannot fall back to the Rust default; the default always runs")
    } else {
        None
    }
}

/// Whether a trait method participates in the Dart callback bridge at all.
///
/// Required instance methods must be bridged. Defaulted methods participate only when they are
/// optional-callback-capable; otherwise Rust's default body runs. Static methods are excluded.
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
    fn defaulted_instance_methods_are_optional_callbacks_for_every_receiver() {
        for receiver in [ReceiverKind::Ref, ReceiverKind::RefMut, ReceiverKind::Owned] {
            let defaulted = method(Some(receiver), true);
            assert!(is_optional_callback_method(&defaulted));
            assert!(is_bridged_method(&defaulted));
            assert_eq!(unbridged_reason(&defaulted), None);
        }
    }

    #[test]
    fn static_and_borrow_returning_defaults_are_unbridged_with_a_reason() {
        let mut returns_ref = method(Some(ReceiverKind::Ref), true);
        returns_ref.returns_ref = true;
        let explicit_static = MethodDef {
            is_static: true,
            ..method(Some(ReceiverKind::Ref), true)
        };
        for method in [method(None, true), explicit_static, returns_ref] {
            assert!(!is_optional_callback_method(&method));
            assert!(!is_bridged_method(&method));
            assert!(unbridged_reason(&method).is_some());
        }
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
