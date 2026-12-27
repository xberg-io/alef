//! A fixture's `repeat` and `follow_up` calls, shared by `kotlin` and `kotlin_android`.

use std::fmt::Write as FmtWrite;

use heck::ToUpperCamelCase;

use crate::e2e::codegen::inert_example;
use crate::e2e::fixture::Fixture;

/// Bind the arguments built inline, so every repeated call receives the same object.
pub(super) fn hoist_arguments(arguments: &str, setup_lines: &mut Vec<String>) -> String {
    let (declarations, arguments) = crate::e2e::codegen::repeat::hoist_arguments_keeping(
        arguments,
        // ~keep An empty list, or a list of literals, takes its element type from the parameter:
        // bound on its own, `listOf()` does not compile and `listOf(1)` is no `List<Long>`.
        |expression| expression.starts_with("listOf(") && !expression.contains("MAPPER."),
        |n| format!("repeatedArg{n}"),
        |name, value| format!("val {name} = {value}"),
    );
    setup_lines.extend(declarations);
    arguments
}

/// The calls made before the one the assertions read.
pub(super) fn write_earlier_calls(out: &mut String, fixture: &Fixture, call: &str) {
    for _ in 0..fixture.repeated_calls() {
        let _ = writeln!(out, "        {call}");
    }
}

/// Close the main call's assertion region, then call each `follow_up` method, ahead of any
/// teardown the caller writes next.
pub(super) fn finish_assertions(out: &mut String, assertions_start: usize, fixture: &Fixture, language: &str) {
    // ~keep A refusal aborts the test, so it must not replace the main call's assertions while a
    // later call still has some to run.
    if fixture.follow_up.iter().all(|step| step.assertions.is_empty()) {
        super::refuse_inert_example(out, assertions_start, fixture, language);
    } else {
        out.push_str(&inert_example::coverage_warning(
            &out[assertions_start..],
            language,
            &fixture.id,
        ));
    }
    let method_name = fixture.id.to_upper_camel_case();
    for step in 1..=fixture.follow_up.len() {
        let _ = writeln!(out, "        {}()", step_method_name(&method_name, step));
    }
}

/// Render each `follow_up` call as a test method of its own, turned into a private one.
pub(super) fn render_step_methods(
    out: &mut String,
    fixture: &Fixture,
    render: impl Fn(&mut String, &Fixture) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let method_name = fixture.id.to_upper_camel_case();
    let declaration = format!("    @Test\n    fun test{method_name}(");
    for (index, step) in fixture.follow_up_fixtures().enumerate() {
        let mut rendered = String::new();
        render(&mut rendered, &step)?;
        let helper = format!("    private fun {}(", step_method_name(&method_name, index + 1));
        out.push('\n');
        out.push_str(&rendered.replacen(&declaration, &helper, 1));
    }
    Ok(())
}

fn step_method_name(method_name: &str, step: usize) -> String {
    format!("test{method_name}Then{step}")
}
