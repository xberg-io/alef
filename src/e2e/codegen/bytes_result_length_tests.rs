//! GH#1339: a length assertion on a byte-array result measures the array, whether the call is
//! declared `result_is_bytes` or only the IR says it returns bytes.

use super::test_support::generate_from_toml;
use crate::core::ir::{FunctionDef, TypeRef};

fn config(extra: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["java", "csharp", "kotlin"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "render"
module = "sample"
result_var = "result"
{extra}
"#
    )
}

fn fixture() -> serde_json::Value {
    serde_json::json!({
        "id": "render_annotation",
        "description": "Rendering returns bytes",
        "input": {},
        "assertions": [{"type": "min_length", "value": 4}, {"type": "max_length", "value": 90}]
    })
}

fn returns_bytes() -> Vec<FunctionDef> {
    vec![FunctionDef {
        name: "render".to_string(),
        return_type: TypeRef::Bytes,
        ..Default::default()
    }]
}

/// The three ways a call can be known to return bytes.
fn cases(language: &str) -> Vec<(String, Vec<FunctionDef>)> {
    vec![
        (config("result_is_bytes = true"), Vec::new()),
        (
            config(&format!(
                "[crates.e2e.call.overrides.{language}]\nresult_is_bytes = true"
            )),
            Vec::new(),
        ),
        (config(""), returns_bytes()),
    ]
}

#[test]
fn java_measures_a_byte_array_with_its_length_field() {
    for (config, functions) in cases("java") {
        let out = generate_from_toml(&super::java::JavaCodegen, &config, &[fixture()], &[], &functions);
        assert!(out.contains("assertTrue(result.length >= 4, "), "{out}");
        assert!(out.contains("assertTrue(result.length <= 90, "), "{out}");
        assert!(!out.contains("result.length()"), "{out}");
    }
}

#[test]
fn csharp_measures_a_byte_array_with_its_length_property() {
    for (config, functions) in cases("csharp") {
        let out = generate_from_toml(&super::csharp::CSharpCodegen, &config, &[fixture()], &[], &functions);
        assert!(out.contains("Assert.True(result.Length >= 4);"), "{out}");
        assert!(out.contains("Assert.True(result.Length <= 90);"), "{out}");
    }
}

#[test]
fn kotlin_counts_a_byte_array() {
    for (config, functions) in cases("kotlin") {
        let out = generate_from_toml(&super::kotlin::KotlinE2eCodegen, &config, &[fixture()], &[], &functions);
        assert!(
            out.contains("assertTrue(result.count() >= 4, \"expected length >= 4\")"),
            "{out}"
        );
        assert!(
            out.contains("assertTrue(result.count() <= 90, \"expected length <= 90\")"),
            "{out}"
        );
    }
}

/// GH#1351: `String` has no `.size`.
#[test]
fn kotlin_counts_a_simple_string_result() {
    let functions = [FunctionDef {
        name: "render".to_string(),
        return_type: TypeRef::String,
        ..Default::default()
    }];
    let config = config("result_is_simple = true");
    let out = generate_from_toml(&super::kotlin::KotlinE2eCodegen, &config, &[fixture()], &[], &functions);
    assert!(
        out.contains("assertTrue(result.count() >= 4, \"expected length >= 4\")"),
        "{out}"
    );
    assert!(!out.contains("result.size"), "{out}");
}
