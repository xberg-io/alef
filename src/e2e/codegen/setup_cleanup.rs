//! Which generators run a fixture's `setup` and `cleanup` calls.

use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

use super::{InclusionDecision, fixture_inclusion};

const SETUP_LANGUAGES: &[&str] = &["csharp", "go", "ruby", "rust"];
const CLEANUP_LANGUAGES: &[&str] = &["csharp", "go", "rust"];

/// Why the fixture's `setup` or `cleanup` calls keep it out of `language`'s suite.
pub(crate) fn exclusion(fixture: &Fixture, language: &str, e2e_config: &E2eConfig) -> Option<&'static str> {
    if fixture.setup.is_empty() {
        return None;
    }
    if !SETUP_LANGUAGES.contains(&language) {
        return Some("`setup` is not rendered for this language");
    }
    if fixture.cleanup_fixtures().next().is_some() && !CLEANUP_LANGUAGES.contains(&language) {
        return Some("`cleanup` is not rendered for this language");
    }
    if fixture.is_http_test() {
        return Some("`setup` and `cleanup` are not rendered for an HTTP test");
    }
    let cleanups = fixture.cleanup_fixtures().map(|step| (step, true));
    fixture
        .setup_fixtures()
        .map(|step| (step, false))
        .chain(cleanups)
        .find_map(|(step, is_cleanup)| {
            let call = e2e_config.resolve_call_for_fixture(
                step.call.as_deref(),
                &step.id,
                &step.resolved_category(),
                &step.tags,
                &step.input,
            );
            if call.effective_function(language).is_none() {
                return Some("a `setup` or `cleanup` call has no callable function");
            }
            if is_cleanup && language == "rust" && (call.r#async || step.mock_response.is_some()) {
                return Some("Rust runs `cleanup` from `Drop`, which cannot await");
            }
            match fixture_inclusion(&step, language, e2e_config) {
                InclusionDecision::Include => None,
                InclusionDecision::Exclude(reason) => Some(reason),
            }
        })
}

#[cfg(test)]
mod tests {
    use super::exclusion;
    use crate::e2e::config::{CallConfig, E2eConfig};
    use crate::e2e::fixture::Fixture;

    fn reasons(cleanup: bool, asynchronous: bool) -> Vec<Option<&'static str>> {
        let cleanup = if cleanup { r#","cleanup":{"call":"undo"}"# } else { "" };
        let fixture: Fixture = serde_json::from_str(&format!(
            r#"{{"id":"f","description":"d","setup":[{{"call":"make"{cleanup}}}]}}"#
        ))
        .expect("fixture parses");
        let call = |function: &str| CallConfig {
            function: function.to_string(),
            r#async: asynchronous,
            ..CallConfig::default()
        };
        let mut e2e_config = E2eConfig::default();
        e2e_config.calls.insert("make".to_string(), call("make"));
        e2e_config.calls.insert("undo".to_string(), call("undo"));
        ["rust", "csharp", "go", "ruby", "python"]
            .map(|language| exclusion(&fixture, language, &e2e_config))
            .to_vec()
    }

    #[test]
    fn a_target_that_cannot_run_the_sequence_says_why() {
        let no_setup = Some("`setup` is not rendered for this language");
        let no_cleanup = Some("`cleanup` is not rendered for this language");
        assert_eq!(reasons(false, false), [None, None, None, None, no_setup]);
        assert_eq!(reasons(true, false), [None, None, None, no_cleanup, no_setup]);
        assert_eq!(
            reasons(true, true)[0],
            Some("Rust runs `cleanup` from `Drop`, which cannot await")
        );
    }
}
