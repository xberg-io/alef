//! A fixture's `follow_up` calls in a Swift test: each step becomes a private method that the
//! main test calls after its assertions and before its teardown.

use heck::ToUpperCamelCase;

use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

pub(super) fn follow_up_name(method_name: &str, position: usize) -> String {
    format!("followUp{method_name}{position}")
}

pub(super) fn follow_up_is_async(e2e_config: &E2eConfig, step: &Fixture) -> bool {
    let call = e2e_config.resolve_call_for_fixture(
        step.call.as_deref(),
        &step.id,
        &step.resolved_category(),
        &step.tags,
        &step.input,
    );
    call.overrides
        .get("swift")
        .and_then(|o| o.r#async)
        .unwrap_or(call.r#async)
}

/// Turn a step rendered as a test into the private method the main test calls.
pub(in crate::e2e::codegen::swift) fn into_follow_up_helper(rendered: &str, step: &Fixture, position: usize) -> String {
    let method_name = step.id.to_upper_camel_case();
    rendered.replacen(
        &format!("func test{method_name}()"),
        &format!("private func {}()", follow_up_name(&method_name, position)),
        1,
    )
}
