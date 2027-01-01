use crate::e2e::codegen::swift::values::escape_swift;
use crate::e2e::fixture::Fixture;
use std::fmt::Write as _;

/// The crate's errors narrowed to the introspection methods the typed Swift error carries.
///
/// The same list feeds the skip funnel, so an assertion rendered in the catch block is never also
/// named as skipped.
pub(in crate::e2e::codegen::swift) fn reachable_errors(
    errors: &[crate::core::ir::ErrorDef],
) -> Vec<crate::core::ir::ErrorDef> {
    crate::e2e::codegen::error_field_checks::reachable_errors(
        errors,
        crate::e2e::codegen::error_field_checks::STATUS_CODE,
    )
}

/// Emit the `catch` block for an `error`-asserting test, closing the `do { … }` it follows.
///
/// ~keep When the fixture declares an expected error value, the check must match either
/// the caught error's description or its dynamic type name — never message-only — per the
/// shared contract in `declared_error_value`. With no declared value, output is byte-identical
/// to the old unconditional `// success` stub so untouched fixtures never see a diff. Which of
/// those two conventions applies is decided once by `declared_error_variant::classify`; a variant
/// name is matched against the case of the thrown enum.
pub(super) fn render_error_catch_block(
    out: &mut String,
    fixture: &Fixture,
    errors: &[crate::core::ir::ErrorDef],
    module_name: &str,
) {
    use crate::e2e::codegen::declared_error_variant::{DeclaredErrorAssertion, classify, declared_variant, skip_line};
    let _ = writeln!(out, "        }} catch {{");
    // ~keep The bridge throws the generated `{Error}` enum, which carries a computed property per
    // introspection method, so the check casts the caught error and reads the property. A caught
    // error of another type compares as `nil` and fails the assertion.
    let field_checks = crate::e2e::codegen::error_field_checks::render(
        fixture,
        &reachable_errors(errors),
        "            // ",
        "swift",
        |error, method, expected| {
            let property = heck::ToLowerCamelCase::to_lower_camel_case(method);
            let name = &error.name;
            format!(
                "            XCTAssertEqual((error as? {name})?.{property}, {expected}, \"expected {method} {expected}, got \\(error)\")\n"
            )
        },
    );
    match classify("swift", fixture, errors) {
        DeclaredErrorAssertion::Assert(declared) if let Some((_, variant)) = declared_variant(fixture, errors) => {
            let case = crate::backends::swift::gen_bindings::enums::swift_variant_case(&variant.name);
            // Every error that declares the name: the fixture does not say which one is thrown.
            let matches: String = crate::codegen::binding_projection::visible_errors(errors)
                .filter(|error| crate::backends::swift::gen_bindings::errors::bridge_constructs(error, &variant.name))
                .map(|error| {
                    let name = crate::backends::swift::gen_bindings::errors::swift_error_name(error, module_name);
                    format!("if case .some(.{case}) = (error as? {name}) {{}} else ")
                })
                .collect();
            let _ = writeln!(
                out,
                "            {matches}{{ XCTFail(\"expected {declared}, got \\(error)\") }}"
            );
        }
        DeclaredErrorAssertion::Assert(declared) => {
            let escaped = escape_swift(declared);
            let _ = writeln!(out, "            let _errorMessage = String(describing: error)");
            let _ = writeln!(out, "            let _errorType = String(describing: type(of: error))");
            let _ = writeln!(
                out,
                "            XCTAssertTrue(_errorMessage.contains(\"{escaped}\") || _errorType.contains(\"{escaped}\"), \"expected error to mention \\\"{escaped}\\\", got message: \\(_errorMessage), type: \\(_errorType)\")"
            );
        }
        DeclaredErrorAssertion::Unsubstantiable(variant) => {
            let _ = writeln!(
                out,
                "{}",
                skip_line("            ", "//", variant, &fixture.id, "swift")
            );
        }
        DeclaredErrorAssertion::Undeclared => {
            if field_checks.is_empty() {
                let _ = writeln!(out, "            // success");
            }
        }
    }
    out.push_str(&field_checks);
    let _ = writeln!(out, "        }}");
}
