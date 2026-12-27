//! A fixture's `repeat` and `follow_up` calls.

use std::fmt::Write as FmtWrite;

use heck::ToUpperCamelCase;

use super::DartTestCaseContext;
use crate::core::config::ResolvedCrateConfig;
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

/// Bind the arguments built inline, so every repeated call receives the same object.
pub(super) fn hoist_arguments(arguments: &str, setup_lines: &mut Vec<String>) -> String {
    let (declarations, arguments) = crate::e2e::codegen::repeat::hoist_arguments(
        arguments,
        |n| format!("repeatedArg{n}"),
        |name, value| format!("final {name} = {value};"),
    );
    setup_lines.extend(declarations);
    arguments
}

/// Make each `follow_up` call in a block of its own, so its locals cannot collide with another's.
pub(super) fn render_steps(out: &mut String, fixture: &Fixture, context: DartTestCaseContext<'_>) {
    for (index, step) in fixture.follow_up_fixtures().enumerate() {
        let mut body = String::new();
        super::render_call(&mut body, &step, context);
        let _ = writeln!(out, "    {{");
        for line in name_step_stubs(&body, fixture, index + 1).lines() {
            let indent = if line.is_empty() { "" } else { "  " };
            let _ = writeln!(out, "{indent}{line}");
        }
        let _ = writeln!(out, "    }}");
    }
}

/// The module-level stub classes of the fixture's call and of each `follow_up` call.
pub(in crate::e2e::codegen::dart) fn collect_stub_classes(
    out: &mut String,
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
) {
    let collect = |out: &mut String, call: &Fixture| {
        super::super::stubs::collect_test_stub_classes(out, call, e2e_config, config, type_defs, enums);
    };
    collect(out, fixture);
    for (index, step) in fixture.follow_up_fixtures().enumerate() {
        let mut classes = String::new();
        collect(&mut classes, &step);
        out.push_str(&name_step_stubs(&classes, fixture, index + 1));
    }
}

/// Stub names derive from the fixture id, which every call of a fixture shares, and Dart declares
/// them all at module level.
fn name_step_stubs(source: &str, fixture: &Fixture, step: usize) -> String {
    let stub = format!("TestStub{}", fixture.id.to_upper_camel_case());
    source.replace(&stub, &format!("{stub}Then{step}"))
}

#[cfg(test)]
mod tests {
    use super::name_step_stubs;
    use crate::e2e::fixture::Fixture;

    #[test]
    fn a_follow_up_stub_gets_names_of_its_own() {
        let fixture = Fixture {
            id: "drives_backend".to_string(),
            ..Fixture::default()
        };
        let source = "class TestStubDrivesBackend {}\nawait _createTestStubDrivesBackendWrapper()";
        assert_eq!(
            name_step_stubs(source, &fixture, 2),
            "class TestStubDrivesBackendThen2 {}\nawait _createTestStubDrivesBackendThen2Wrapper()"
        );
    }
}
