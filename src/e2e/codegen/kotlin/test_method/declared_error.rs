//! The declared-`error`-value assertion of a Kotlin or Kotlin Android test.

use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ErrorDef;
use crate::e2e::codegen::declared_error_variant::{DeclaredErrorAssertion, classify, skip_line};
use crate::e2e::escape::escape_kotlin;
use crate::e2e::fixture::Fixture;

/// What follows the `assertFailsWith` block of a fixture's declared `error` value.
pub(super) enum DeclaredErrorCheck {
    Undeclared,
    Assert(String),
    Skip(String),
}

impl DeclaredErrorCheck {
    /// The binding that keeps the thrown exception for the assertion.
    pub(super) fn binding(&self) -> &'static str {
        match self {
            Self::Assert(_) => "val thrown = ",
            Self::Undeclared | Self::Skip(_) => "",
        }
    }

    pub(super) fn write(&self, out: &mut String) {
        if let Self::Assert(line) | Self::Skip(line) = self {
            out.push_str(line);
            out.push('\n');
        }
    }
}

/// ~keep A Kotlin JVM binding that wraps the Java one throws the Java exceptions, so a declared
/// variant name is as identifiable as it is in Java. The other bindings throw one class for every
/// variant, so only a message-style value can be asserted there.
pub(super) fn declared_error_check(
    fixture: &Fixture,
    errors: &[ErrorDef],
    kotlin_android_style: bool,
    config: &ResolvedCrateConfig,
) -> DeclaredErrorCheck {
    let (language, verdict_language) = if kotlin_android_style {
        ("kotlin_android", "kotlin_android")
    } else if crate::backends::kotlin::wraps_java_binding(config) {
        ("kotlin", "java")
    } else {
        ("kotlin", "kotlin_android")
    };
    match classify(verdict_language, fixture, errors) {
        DeclaredErrorAssertion::Undeclared => DeclaredErrorCheck::Undeclared,
        DeclaredErrorAssertion::Assert(declared) => {
            let escaped = escape_kotlin(declared);
            DeclaredErrorCheck::Assert(format!(
                "        kotlin.test.assertTrue(thrown.message.orEmpty().contains(\"{escaped}\") || \
                 thrown::class.simpleName.orEmpty().contains(\"{escaped}\"), \"expected error to match: {escaped}\")"
            ))
        }
        DeclaredErrorAssertion::Unsubstantiable(variant) => {
            DeclaredErrorCheck::Skip(skip_line("        ", "//", variant, &fixture.id, language))
        }
    }
}
