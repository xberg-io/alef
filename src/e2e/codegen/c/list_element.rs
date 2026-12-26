//! Assertions on an element of a list result, which the C binding returns as one JSON string.
//!
//! The element is cut out of that string with the `alef_json_*` helpers of `test_runner.h`
//! before the assertion is applied to it, so a claim about `[0]` never passes against the
//! whole list.

use std::fmt::Write as FmtWrite;

use crate::e2e::codegen::field_skip::FieldSkip;
use crate::e2e::escape::escape_c;
use crate::e2e::field_access::FieldResolver;
use crate::e2e::fixture::Assertion;

/// Render `assertion` when its field starts at a list element. `false` leaves it to the caller.
pub(super) fn try_render(
    out: &mut String,
    assertion: &Assertion,
    result_var: &str,
    field_resolver: &FieldResolver,
) -> bool {
    let Some(field) = assertion.field.as_deref() else {
        return false;
    };
    let Some((indices, rest)) = field_resolver.list_element_split(field_resolver.resolve(field)) else {
        return false;
    };
    if !field_resolver.is_valid_for_result(field) {
        let message = FieldSkip::NotAvailableOnResultType.message(field);
        let _ = writeln!(out, "    // skipped: {message}");
        return true;
    }
    let mut extraction = Extraction::new(result_var);
    for index in indices.split(['[', ']']).filter(|part| !part.is_empty()) {
        extraction.index(index);
    }
    for segment in rest.split('.').filter(|segment| !segment.is_empty()) {
        let (name, key) = segment
            .split_once('[')
            .map_or((segment, None), |(name, key)| (name, Some(key.trim_end_matches(']'))));
        extraction.field(name);
        match key {
            Some(key) if key.chars().all(|c| c.is_ascii_digit()) => extraction.index(key),
            Some(key) => extraction.field(key.trim_matches(['"', '\''])),
            None => {}
        }
    }
    let Some(checks) = checks(assertion, &extraction.value) else {
        let kind = &assertion.assertion_type;
        let _ = writeln!(
            out,
            "    // skipped: unsupported traversal assertion '{kind}' on '{field}'"
        );
        return true;
    };
    let _ = writeln!(out, "    {{");
    for line in extraction.lines.iter().chain(&checks) {
        let _ = writeln!(out, "        {line}");
    }
    for local in extraction.locals.iter().rev() {
        let _ = writeln!(out, "        free({local});");
    }
    let _ = writeln!(out, "    }}");
    true
}

/// The C statements walking from the whole JSON result down to the asserted value.
struct Extraction {
    lines: Vec<String>,
    locals: Vec<String>,
    value: String,
}

impl Extraction {
    fn new(result_var: &str) -> Self {
        Self {
            lines: Vec::new(),
            locals: Vec::new(),
            value: result_var.to_string(),
        }
    }

    fn bind(&mut self, expression: String) -> String {
        let local = format!("element_{}", self.locals.len());
        self.lines.push(format!("char *{local} = {expression};"));
        self.locals.push(local.clone());
        local
    }

    /// An array element keeps its JSON quotes, unlike a value read by key, so strip them.
    fn index(&mut self, index: &str) {
        let local = self.bind(format!("alef_json_array_get_index({}, {index})", self.value));
        self.lines.push(format!(
            "if ({local} != NULL && {local}[0] == '\"') {{ size_t n = strlen({local}); memmove({local}, {local} + 1, n - 2); {local}[n - 2] = '\\0'; }}"
        ));
        self.value = local;
    }

    /// `alef_json_get_object` answers objects and arrays, `alef_json_get_string` the rest.
    fn field(&mut self, name: &str) {
        let owner = self.value.clone();
        let key = escape_c(name);
        let local = self.bind(format!("alef_json_get_object({owner}, \"{key}\")"));
        self.lines.push(format!(
            "if ({local} == NULL) {local} = alef_json_get_string({owner}, \"{key}\");"
        ));
        self.value = local;
    }
}

/// The JSON payload keeps escapes, so compare against the escaped spelling.
fn escaped_text(expected: &serde_json::Value) -> Option<String> {
    let json = serde_json::Value::from(expected.as_str()?).to_string();
    Some(escape_c(&json[1..json.len() - 1]))
}

/// The C condition holding when the extracted `value` equals `expected`.
fn equals_condition(expected: &serde_json::Value, value: &str) -> Option<String> {
    let condition = match expected {
        serde_json::Value::String(_) => format!("strcmp({value}, \"{}\") == 0", escaped_text(expected)?),
        serde_json::Value::Bool(_) | serde_json::Value::Null => format!("strcmp({value}, \"{expected}\") == 0"),
        serde_json::Value::Number(_) => format!("atof({value}) == {expected}"),
        _ => return None,
    };
    Some(format!("{value} != NULL && {condition}"))
}

/// The `assert` statements for one assertion, or `None` for a type or value with no C spelling.
fn checks(assertion: &Assertion, value: &str) -> Option<Vec<String>> {
    let check = |condition: String, message: &str| format!("assert({condition} && \"{message}\");");
    let number = |expected: &serde_json::Value| expected.is_number().then(|| expected.to_string());
    let present = format!("{value} != NULL");
    let empty = format!(
        "({value} == NULL || {value}[0] == '\\0' || strcmp({value}, \"null\") == 0 || \
         strcmp({value}, \"[]\") == 0 || strcmp({value}, \"{{}}\") == 0)"
    );
    let single = assertion.value.as_ref();
    let each = |condition: &dyn Fn(String) -> String, message: &str| {
        let values = assertion.expected_values();
        let checks: Option<Vec<String>> = values
            .into_iter()
            .map(|expected| Some(check(condition(escaped_text(expected)?), message)))
            .collect();
        checks.filter(|checks| !checks.is_empty())
    };
    let compare = |operator: &str| {
        let expected = number(single?)?;
        Some(vec![check(
            format!("{present} && atof({value}) {operator} {expected}"),
            "comparison assertion failed",
        )])
    };
    match assertion.assertion_type.as_str() {
        "equals" => Some(vec![check(
            equals_condition(single?, value)?,
            "equals assertion failed",
        )]),
        "contains" | "contains_all" => each(
            &|expected| format!("{present} && strstr({value}, \"{expected}\") != NULL"),
            "expected to contain substring",
        ),
        "not_contains" => each(
            &|expected| format!("{present} && strstr({value}, \"{expected}\") == NULL"),
            "expected NOT to contain substring",
        ),
        "starts_with" => each(
            &|expected| format!("{present} && strncmp({value}, \"{expected}\", strlen(\"{expected}\")) == 0"),
            "expected to start with",
        ),
        "not_empty" => Some(vec![check(format!("!{empty}"), "expected non-empty value")]),
        "is_empty" => Some(vec![check(empty, "expected empty value")]),
        "is_true" => Some(vec![check(
            format!("{present} && strcmp({value}, \"true\") == 0"),
            "expected true",
        )]),
        "is_false" => Some(vec![check(
            format!("{present} && strcmp({value}, \"false\") == 0"),
            "expected false",
        )]),
        "count_equals" | "count_min" => {
            let expected = single?.as_u64()?;
            let operator = if assertion.assertion_type == "count_equals" {
                "=="
            } else {
                ">="
            };
            Some(vec![check(
                format!("{present} && alef_json_array_count({value}) {operator} {expected}"),
                "unexpected element count",
            )])
        }
        "greater_than" => compare(">"),
        "greater_than_or_equal" => compare(">="),
        "less_than" => compare("<"),
        "less_than_or_equal" => compare("<="),
        _ => None,
    }
}
