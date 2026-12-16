//! Resolving fixture-input field paths to JSON values, and picking the call config
//! whose required args those paths can satisfy.

use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

/// Common aliases for list-valued URL fields, used by [`resolve_urls_field`] and
/// [`Fixture::resolve_urls_field`].
const URL_FIELD_ALIASES: &[(&str, &str)] = &[
    ("batch_urls", "urls"),
    ("urls", "batch_urls"),
    ("batch_urls", "url_list"),
    ("batch_urls", "urls_list"),
    ("urls", "url_list"),
    ("urls", "urls_list"),
];

/// Resolve a dotted subpath inside `base`, or `None` when any segment is absent.
fn lookup_path<'a>(base: &'a serde_json::Value, path: &str) -> Option<&'a serde_json::Value> {
    if path.is_empty() {
        return Some(base);
    }
    let mut current = base;
    for part in path.split('.') {
        current = current.get(part)?;
    }
    Some(current)
}

/// Resolve a JSON field from a fixture input by path.
///
/// Field paths in call config are "input.path", "input.config", etc.
/// Since we already receive `fixture.input`, strip the leading "input." prefix.
/// When `field_path` is exactly `"input"`, the whole input object is returned.
pub(crate) fn resolve_field<'a>(input: &'a serde_json::Value, field_path: &str) -> &'a serde_json::Value {
    // "input" with no subpath means "the entire input object".
    if field_path == "input" {
        // New fixture schema wraps the call input DTO under `extract_input`
        // alongside a sibling `mock_responses` array (so a single fixture can both
        // declare the input and configure the mock server). Unwrap it so the arg
        // resolves to the actual DTO. Flat fixtures — where `input` *is* the DTO —
        // have no `extract_input` key and are returned unchanged.
        if let Some(inner) = input.get("extract_input") {
            return inner;
        }
        return input;
    }
    let path = field_path.strip_prefix("input.").unwrap_or(field_path);
    lookup_path(input, path).unwrap_or(&serde_json::Value::Null)
}

/// Resolve an argument field using an explicit input value and an optional fixture-level
/// config fallback.
///
/// The whole-input path (`"input"`) returns only `input` (unwrapping the `extract_input`
/// wrapper), never the fixture-level `config`. A config path (`"config"`, `"input.config"`,
/// or a nested subpath) uses an explicit `input.config` when `input` has one and otherwise
/// falls back to `config`.
pub(crate) fn resolve_field_opt_with_config<'a>(
    input: &'a serde_json::Value,
    config: Option<&'a serde_json::Value>,
    field_path: &str,
) -> Option<&'a serde_json::Value> {
    if field_path == "input" {
        return Some(input.get("extract_input").unwrap_or(input));
    }
    let path = field_path.strip_prefix("input.").unwrap_or(field_path);
    if path == "config" || path.starts_with("config.") {
        let base = input.get("config").or(config)?;
        let rest = path.strip_prefix("config").unwrap_or_default();
        return lookup_path(base, rest.strip_prefix('.').unwrap_or(rest));
    }
    lookup_path(input, path)
}

pub(crate) fn resolve_field_with_config<'a>(
    input: &'a serde_json::Value,
    config: Option<&'a serde_json::Value>,
    field_path: &str,
) -> &'a serde_json::Value {
    resolve_field_opt_with_config(input, config, field_path).unwrap_or(&serde_json::Value::Null)
}

/// Resolve a list-type argument field against explicit input and optional fixture config,
/// trying both the declared field name and common aliases.
pub(crate) fn resolve_urls_field_with_config<'a>(
    input: &'a serde_json::Value,
    config: Option<&'a serde_json::Value>,
    field_path: &str,
) -> &'a serde_json::Value {
    resolve_urls_field_with(field_path, |path| resolve_field_with_config(input, config, path))
}

/// Resolve an argument field against the fixture, including its top-level `config`.
///
/// The whole-input path (`"input"`) returns only the fixture's `input` (unwrapping the
/// `extract_input` wrapper), never the fixture-level `config`. A config path
/// (`"config"`, `"input.config"`, or a nested subpath) uses an explicit `input.config`
/// when the fixture wrote one there and otherwise falls back to the fixture-level `config`.
impl Fixture {
    pub(crate) fn resolve_field_opt(&self, field_path: &str) -> Option<&serde_json::Value> {
        resolve_field_opt_with_config(&self.input, self.config.as_ref(), field_path)
    }

    pub(crate) fn resolve_field(&self, field_path: &str) -> &serde_json::Value {
        resolve_field_with_config(&self.input, self.config.as_ref(), field_path)
    }

    /// Resolve a list-type argument field, trying both the declared field name and
    /// common aliases (batch_urls, urls; urls_list, url_list).
    pub(crate) fn resolve_urls_field(&self, field_path: &str) -> &serde_json::Value {
        resolve_urls_field_with_config(&self.input, self.config.as_ref(), field_path)
    }
}

/// Select the best-matching call for a fixture based on input field availability.
///
/// When the initially resolved call config has required args whose fields are
/// missing from fixture input, search the named calls for one whose args better
/// match the available input fields. This allows generic call selection even when
/// select_when conditions are too specific (e.g., category-restricted).
///
/// Returns the passed-in `initial_call` if no better match is found.
pub(crate) fn select_best_matching_call<'a>(
    initial_call: &'a crate::e2e::config::CallConfig,
    e2e_config: &'a E2eConfig,
    fixture: &Fixture,
) -> &'a crate::e2e::config::CallConfig {
    // Check if initial call's required args can be satisfied from fixture input
    let initial_satisfied = initial_call.args.iter().all(|arg| {
        if arg.optional {
            return true;
        }
        // For mock_url_list args, use resolve_urls_field which handles aliasing
        // (e.g., batch_urls ↔ urls). For other arg types, use regular resolve_field.
        let field_value = if arg.arg_type == "mock_url_list" {
            fixture.resolve_urls_field(&arg.field)
        } else {
            fixture.resolve_field(&arg.field)
        };
        field_value.as_null().is_none()
    });

    if initial_satisfied {
        return initial_call;
    }

    // Initial call has unsatisfied required args. Search named calls for a better match.
    for alt_call in e2e_config.calls.values() {
        let all_satisfied = alt_call.args.iter().all(|arg| {
            if arg.optional {
                return true;
            }
            // For mock_url_list args, use resolve_urls_field which handles aliasing
            // (e.g., batch_urls ↔ urls). For other arg types, use regular resolve_field.
            let field_value = if arg.arg_type == "mock_url_list" {
                fixture.resolve_urls_field(&arg.field)
            } else {
                fixture.resolve_field(&arg.field)
            };
            field_value.as_null().is_none()
        });

        if all_satisfied {
            return alt_call;
        }
    }

    // No better call found; use initial
    initial_call
}

/// Resolve a list-type argument field, trying both the declared field name and
/// common aliases (batch_urls, urls; urls_list, url_list).
///
/// Used by codegen for `mock_url_list` arguments when the fixture may use
/// alternative field names (e.g. some fixtures use `urls` while call config
/// declares `batch_urls`).
pub(crate) fn resolve_urls_field<'a>(input: &'a serde_json::Value, field_path: &str) -> &'a serde_json::Value {
    resolve_urls_field_with(field_path, |path| resolve_field(input, path))
}

fn resolve_urls_field_with<'a>(
    field_path: &str,
    resolve: impl Fn(&str) -> &'a serde_json::Value,
) -> &'a serde_json::Value {
    // Try the declared field first
    let result = resolve(field_path);
    if !result.is_null() {
        return result;
    }

    // Try common aliases if the primary field is not found
    for (orig, alias) in URL_FIELD_ALIASES {
        if field_path.ends_with(orig) {
            let aliased_path = field_path.replace(orig, alias);
            let result = resolve(&aliased_path);
            if !result.is_null() {
                return result;
            }
        }
    }

    // Nothing found; return null
    &serde_json::Value::Null
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_with_config() -> Fixture {
        Fixture {
            input: serde_json::json!({
                "kind": "bytes",
                "bytes": [37, 80],
                "mime_type": "application/pdf"
            }),
            config: Some(serde_json::json!({"output_format": "markdown"})),
            ..Fixture::default()
        }
    }

    #[test]
    fn whole_input_excludes_fixture_level_config() {
        let fixture = fixture_with_config();
        let input = fixture.resolve_field("input");
        assert_eq!(
            input,
            &serde_json::json!({
                "kind": "bytes",
                "bytes": [37, 80],
                "mime_type": "application/pdf"
            })
        );
        assert!(input.get("config").is_none());
    }

    #[test]
    fn config_arg_reads_fixture_level_config() {
        let fixture = fixture_with_config();
        assert_eq!(
            fixture.resolve_field("config"),
            &serde_json::json!({"output_format": "markdown"})
        );
        assert_eq!(
            fixture.resolve_field("input.config.output_format"),
            &serde_json::json!("markdown")
        );
    }

    #[test]
    fn explicit_input_config_wins_over_fixture_level_config() {
        let mut fixture = fixture_with_config();
        fixture.input["config"] = serde_json::json!({"output_format": "html"});

        assert_eq!(
            fixture.resolve_field("config.output_format"),
            &serde_json::json!("html")
        );
        assert_eq!(
            fixture.resolve_field("input").get("config"),
            Some(&serde_json::json!({"output_format": "html"}))
        );
    }

    #[test]
    fn whole_input_unwraps_extract_input_wrapper() {
        let mut fixture = fixture_with_config();
        fixture.input = serde_json::json!({
            "extract_input": {"kind": "bytes", "bytes": [37, 80]},
            "mock_responses": []
        });

        assert_eq!(
            fixture.resolve_field("input"),
            &serde_json::json!({"kind": "bytes", "bytes": [37, 80]})
        );
    }
}
