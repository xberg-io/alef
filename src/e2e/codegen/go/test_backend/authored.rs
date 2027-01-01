//! The Go expression for a fixture-authored stub return value.

use serde_json::Value;

/// `value` as an expression of the Go type `go_type`. A scalar is a literal; anything else is
/// read by `encoding/json`, which is how the binding's own types name their fields.
pub(super) fn expression(value: &Value, go_type: &str, method: &str) -> String {
    let literal = match value {
        Value::String(_) => go_type == "string",
        Value::Bool(_) => go_type == "bool",
        Value::Number(number) => {
            go_type.starts_with("float")
                || (!number.is_f64() && (go_type.starts_with("int") || go_type.starts_with("uint")))
        }
        _ => false,
    };
    if literal {
        return value.to_string();
    }
    // A JSON string is also a Go string literal.
    let json = Value::String(value.to_string()).to_string();
    if go_type == "json.RawMessage" {
        return format!("json.RawMessage({json})");
    }
    format!(
        "func() {go_type} {{ var value {go_type}; if err := json.Unmarshal([]byte({json}), &value); err != nil {{ \
         panic(\"input.backend.{method}: \" + err.Error()) }}; return value }}()"
    )
}
