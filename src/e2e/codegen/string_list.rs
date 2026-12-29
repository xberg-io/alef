//! GH#1369: containment assertions on a call that returns a list of strings test membership of a
//! whole element. A substring search over the list's text would let `markdown_extra` satisfy
//! `markdown`, and several bindings have no substring search on a list at all.

use crate::e2e::field_access::FieldResolver;
use crate::e2e::fixture::Assertion;

/// Write `assertion` as element membership checks, returning `false`, with nothing written, when it
/// is not a containment assertion with string values on a string-list result itself.
///
/// `has` spells "the list has this element", `or` joins two such expressions, and `line` spells a
/// statement requiring the expression to be true (`true`) or false (`false`).
pub(crate) fn try_render(
    out: &mut String,
    assertion: &Assertion,
    field_resolver: &FieldResolver,
    has: impl Fn(&str) -> String,
    or: &str,
    line: impl Fn(bool, &str) -> String,
) -> bool {
    let Some(values) = string_list_values(assertion, field_resolver) else {
        return false;
    };
    let checks: Vec<String> = values.into_iter().map(has).collect();
    let expected = assertion.assertion_type != "not_contains";
    let checks = if assertion.assertion_type == "contains_any" {
        vec![checks.join(or)]
    } else {
        checks
    };
    for check in checks {
        out.push_str(&line(expected, &check));
        out.push('\n');
    }
    true
}

/// The strings a containment assertion on a string-list result names, or `None` for any other
/// assertion.
pub(crate) fn string_list_values<'a>(assertion: &'a Assertion, field_resolver: &FieldResolver) -> Option<Vec<&'a str>> {
    let is_containment = matches!(
        assertion.assertion_type.as_str(),
        "contains" | "contains_all" | "contains_any" | "not_contains"
    );
    let names_field = assertion.field.as_deref().is_some_and(|field| !field.is_empty());
    if !is_containment || names_field || !field_resolver.returns_string_list() {
        return None;
    }
    let values = assertion
        .expected_values()
        .into_iter()
        .map(serde_json::Value::as_str)
        .collect::<Option<Vec<_>>>()?;
    (!values.is_empty()).then_some(values)
}

/// For a binding that hands the list back as JSON text (C, Zig): the four fragments of which a
/// compact JSON array of strings holds one exactly when `value` is one of its elements.
pub(crate) fn json_array_element_fragments(value: &str) -> [String; 4] {
    let element = serde_json::Value::String(value.to_string()).to_string();
    [
        format!("[{element}]"),
        format!("[{element},"),
        format!(",{element},"),
        format!(",{element}]"),
    ]
}
