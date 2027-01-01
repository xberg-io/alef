//! The declared-`error`-value assertion of a Kotlin or Kotlin Android test.

use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ErrorDef;
use crate::e2e::codegen::declared_error_variant::{DeclaredErrorAssertion, classify, skip_line};
use crate::e2e::escape::escape_kotlin;
use crate::e2e::fixture::Fixture;

/// What follows the `assertFailsWith` block of a fixture's declared `error` value.
pub(super) struct DeclaredErrorCheck {
    lines: String,
    reads_thrown: bool,
}

impl DeclaredErrorCheck {
    /// The binding that keeps the thrown exception for the assertions.
    pub(super) fn binding(&self) -> &'static str {
        if self.reads_thrown { "val thrown = " } else { "" }
    }

    pub(super) fn write(&self, out: &mut String) {
        out.push_str(&self.lines);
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
    let (mut lines, mut reads_thrown) = match classify(verdict_language, fixture, errors) {
        DeclaredErrorAssertion::Undeclared => (String::new(), false),
        DeclaredErrorAssertion::Assert(declared) => {
            let escaped = escape_kotlin(declared);
            let line = format!(
                "        kotlin.test.assertTrue(thrown.message.orEmpty().contains(\"{escaped}\") || \
                 thrown::class.simpleName.orEmpty().contains(\"{escaped}\"), \"expected error to match: {escaped}\")\n"
            );
            (line, true)
        }
        DeclaredErrorAssertion::Unsubstantiable(variant) => {
            let line = skip_line("        ", "//", variant, &fixture.id, language);
            (line + "\n", false)
        }
    };
    if kotlin_android_style {
        let status = status_checks(fixture, errors, config);
        reads_thrown |= status.contains("thrown as?");
        lines.push_str(&status);
    }
    DeclaredErrorCheck { lines, reads_thrown }
}

/// The errors whose `status_code` the Kotlin Android bridge exception carries as `status`.
pub(super) fn reachable_errors(errors: &[ErrorDef]) -> Vec<ErrorDef> {
    crate::e2e::codegen::error_field_checks::reachable_errors(
        errors,
        crate::e2e::codegen::error_field_checks::STATUS_CODE,
    )
}

fn status_checks(fixture: &Fixture, errors: &[ErrorDef], config: &ResolvedCrateConfig) -> String {
    let package = crate::backends::kotlin_android::naming::kotlin_package(config);
    let bridge = crate::core::jni::bridge_class_name(&config.name);
    crate::e2e::codegen::error_field_checks::render(
        fixture,
        &reachable_errors(errors),
        "        // ",
        "kotlin_android",
        |_, method, expected| {
            format!(
                "        kotlin.test.assertEquals({expected}, (thrown as? {package}.{bridge}Exception)?.status, \
                 \"expected {method} {expected}\")\n"
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::declared_error_check;
    use crate::core::config::ResolvedCrateConfig;
    use crate::e2e::codegen::error_field_checks::test_fixtures::{status_code_errors, status_code_fixture};

    #[test]
    fn kotlin_android_checks_the_status_of_the_thrown_exception() {
        let config = ResolvedCrateConfig {
            name: "sample".to_string(),
            ..ResolvedCrateConfig::default()
        };
        let check = declared_error_check(&status_code_fixture(429), &status_code_errors(), true, &config);
        assert_eq!(check.binding(), "val thrown = ");
        let mut out = String::new();
        check.write(&mut out);
        assert!(out.contains("assertEquals(429, (thrown as? "), "{out}");
        assert!(out.contains("SampleBridgeException)?.status"), "{out}");
    }
}
