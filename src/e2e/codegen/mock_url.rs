//! When a fixture needs the mock server, and how a test refers to its address.

use super::{preserved_url_list, preserved_url_literal, with_follow_up_steps};

/// Placeholder that e2e fixtures can embed inside structured JSON arguments.
///
/// This is useful for APIs where a URL lives inside a request DTO rather than in a
/// top-level `mock_url` argument. Language generators replace the token at test
/// runtime with the per-fixture mock server base URL.
pub(crate) const MOCK_URL_PLACEHOLDER: &str = "$mock_url";

/// Whether `fixture` or one of its follow-up steps takes the mock server's address: as a
/// `mock_url` or `mock_url_list` argument, or as a placeholder in its input. A suite with such a
/// fixture has to start the server even when no fixture declares a response. ~keep
fn fixture_takes_mock_url(fixture: &crate::e2e::fixture::Fixture, e2e_config: &crate::e2e::config::E2eConfig) -> bool {
    with_follow_up_steps(fixture).into_iter().any(|step| {
        let call = e2e_config.resolve_call_for_fixture(
            step.call.as_deref(),
            &step.id,
            &step.resolved_category(),
            &step.tags,
            &step.input,
        );
        step.resolved_args(call).iter().any(|arg| {
            let value = step.resolve_field(&arg.field);
            match arg.arg_type.as_str() {
                "mock_url" => preserved_url_literal(step.preserve_input_urls, value).is_none(),
                "mock_url_list" => preserved_url_list(step.preserve_input_urls, value).is_none(),
                _ => false,
            }
        }) || value_contains_mock_url_placeholder(&step.input)
    })
}

/// Whether `fixture` or a follow-up step reaches the mock server: it scripts a response, or takes
/// the server's address. Every gate that starts the server for a suite asks this. ~keep
pub(crate) fn fixture_uses_mock_server(
    fixture: &crate::e2e::fixture::Fixture,
    e2e_config: &crate::e2e::config::E2eConfig,
) -> bool {
    with_follow_up_steps(fixture).any(|step| step.needs_mock_server()) || fixture_takes_mock_url(fixture, e2e_config)
}

/// Return true when a fixture value recursively contains [`MOCK_URL_PLACEHOLDER`].
pub(crate) fn value_contains_mock_url_placeholder(value: &serde_json::Value) -> bool {
    match value {
        serde_json::Value::String(value) => value.contains(MOCK_URL_PLACEHOLDER),
        serde_json::Value::Array(values) => values.iter().any(value_contains_mock_url_placeholder),
        serde_json::Value::Object(values) => values.values().any(value_contains_mock_url_placeholder),
        serde_json::Value::Null | serde_json::Value::Bool(_) | serde_json::Value::Number(_) => false,
    }
}

/// Environment variable used by the mock server for fixtures with a host-root listener.
pub(crate) fn mock_url_env_key(fixture_id: &str) -> String {
    format!("MOCK_SERVER_{}", fixture_id.to_uppercase())
}
