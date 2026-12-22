use super::*;
use tracing_test::traced_test;

/// `Self(true)` is a tuple-struct constructor call; its arguments are the positional field
/// defaults, so it folds instead of falling to the unresolved warning.
#[test]
#[traced_test]
fn a_tuple_struct_constructor_tail_folds_to_positional_field_defaults() {
    let resolved = defaults_for(
        r#"
            pub struct Policy(pub bool);

            impl Default for Policy {
                fn default() -> Self {
                    Self(true)
                }
            }
        "#,
        "Policy",
        &["_0"],
    );

    assert_eq!(resolved, vec![("_0".to_string(), DefaultValue::BoolLiteral(true))]);
    assert!(!logs_contain("unresolved"), "a foldable constructor must not warn");
}

#[test]
fn a_named_tuple_constructor_tail_folds_every_positional_field() {
    let resolved = defaults_for(
        r#"
            pub struct Pair(pub u32, pub String);

            impl Default for Pair {
                fn default() -> Self {
                    Pair(7, "x".to_string())
                }
            }
        "#,
        "Pair",
        &["_0", "_1"],
    );

    assert_eq!(resolved[0], ("_0".to_string(), DefaultValue::IntLiteral(7)));
    assert_eq!(resolved[1].0, "_1");
    assert_ne!(resolved[1].1, DefaultValue::Empty);
}

/// A private inner field leaves the type opaque with zero extracted fields, so there is no
/// default to resolve and nothing actionable to warn about.
#[test]
#[traced_test]
fn an_opaque_newtype_with_an_unfoldable_body_does_not_warn() {
    let resolved = defaults_for(
        r#"
            pub struct Opaque(u32);

            impl Default for Opaque {
                fn default() -> Self {
                    Self(compute())
                }
            }
        "#,
        "Opaque",
        &[],
    );

    assert!(resolved.is_empty());
    assert!(!logs_contain("unresolved"), "no fields means nothing is unresolved");
}

/// Negative control: arguments that cannot be matched to the extracted fields still warn.
#[test]
#[traced_test]
fn a_tuple_constructor_that_does_not_match_the_fields_still_warns() {
    let resolved = defaults_for(
        r#"
            pub struct Weight(pub u32);

            impl Default for Weight {
                fn default() -> Self {
                    Self(1, 2)
                }
            }
        "#,
        "Weight",
        &["_0"],
    );

    assert!(matches!(resolved[0].1, DefaultValue::Unresolved(_)));
    assert!(logs_contain("unresolved"));
}

/// `Self::ONE` on a newtype whose inner field is private (no extracted fields) is silent too.
#[test]
#[traced_test]
fn an_opaque_newtype_with_an_associated_const_tail_does_not_warn() {
    let resolved = defaults_for(
        r#"
            pub struct Weight(u32);

            impl Weight {
                pub const ONE: Weight = Weight(1);
            }

            impl Default for Weight {
                fn default() -> Self {
                    Self::ONE
                }
            }
        "#,
        "Weight",
        &[],
    );

    assert!(resolved.is_empty());
    assert!(!logs_contain("unresolved"));
}

/// An earlier `return` decides the default on a path the final expression never takes, so the
/// body is not a plain constructor call and must stay unresolved.
#[test]
fn an_earlier_return_keeps_the_tuple_constructor_unresolved() {
    let resolved = defaults_for(
        r#"
            pub struct Policy(pub bool);

            impl Default for Policy {
                fn default() -> Self {
                    if configured() {
                        return Self(true);
                    }
                    Self(false)
                }
            }
        "#,
        "Policy",
        &["_0"],
    );

    assert!(matches!(resolved[0].1, DefaultValue::Unresolved(_)), "{resolved:?}");
}

/// A local `const` shadows the module-level one, which the evaluator does not model.
#[test]
fn a_local_const_shadowing_a_module_const_keeps_the_tuple_constructor_unresolved() {
    let resolved = defaults_for(
        r#"
            const ENABLED: bool = false;

            pub struct Policy(pub bool);

            impl Default for Policy {
                fn default() -> Self {
                    const ENABLED: bool = true;
                    Self(ENABLED)
                }
            }
        "#,
        "Policy",
        &["_0"],
    );

    assert!(matches!(resolved[0].1, DefaultValue::Unresolved(_)), "{resolved:?}");
}
