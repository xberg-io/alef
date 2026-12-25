//! The generated Ruby specs are hash-stamped, so a consumer cannot hand-fix a lint finding in them:
//! `poly lint` must accept every assertion shape as generated.

use alef::core::config::NewAlefConfig;
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::ruby::RubyCodegen;
use alef::e2e::fixture::{Fixture, FixtureGroup};
use serde_json::{Value, json};

const CONFIG: &str = r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "demo-markup-rs"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "convert"
module = "demo_markup"
result_var = "result"
args = [{ name = "html", field = "html", type = "string" }]
"#;

fn fixture(index: usize, assertion: Value) -> Fixture {
    serde_json::from_value(json!({
        "id": format!("assertion_{index}"),
        "category": "lint",
        "description": "one assertion shape",
        "input": { "html": "<p>x</p>" },
        "assertions": [assertion],
    }))
    .expect("fixture")
}

fn assertions() -> Vec<Value> {
    let equals = |value: Value| json!({ "type": "equals", "field": "value", "value": value });
    let mut all: Vec<Value> = [
        json!(null),
        json!(true),
        json!(false),
        json!(0),
        json!(1),
        json!(1.5),
        json!(""),
        json!("text"),
        json!([]),
        json!([null, true]),
        json!({}),
    ]
    .into_iter()
    .map(equals)
    .collect();
    for kind in ["contains", "not_contains", "starts_with", "ends_with", "matches_regex"] {
        all.push(json!({ "type": kind, "field": "value", "value": "text" }));
    }
    for kind in ["contains_all", "contains_any"] {
        all.push(json!({ "type": kind, "field": "value", "values": ["a", "b"] }));
    }
    for kind in ["not_empty", "is_empty", "is_true", "is_false"] {
        all.push(json!({ "type": kind, "field": "value" }));
    }
    for kind in [
        "greater_than",
        "less_than",
        "greater_than_or_equal",
        "less_than_or_equal",
        "min_length",
        "max_length",
        "count_min",
        "count_equals",
    ] {
        for bound in [0, 1] {
            all.push(json!({ "type": kind, "field": "value", "value": bound }));
        }
    }
    all.push(json!({ "type": "not_error" }));
    all.push(json!({ "type": "error" }));
    all.push(json!({ "type": "error", "value": "bad input" }));
    all
}

fn http_fixture() -> Fixture {
    serde_json::from_value(json!({
        "id": "http_shapes",
        "category": "lint",
        "description": "a mock-server response",
        "http": {
            "handler": { "route": "/x", "method": "POST" },
            "request": { "method": "POST", "path": "/x", "body": { "a": null } },
            "expected_response": {
                "status_code": 200,
                "body": null,
                "body_partial": { "a": null, "b": true },
                "headers": { "x-id": "<<uuid>>", "x-none": "<<absent>>", "x-some": "<<present>>", "x-v": "1" },
            },
        },
    }))
    .expect("HTTP fixture")
}

#[test]
#[ignore = "needs poly"]
fn generated_ruby_specs_pass_poly_lint() {
    let config: NewAlefConfig = toml::from_str(CONFIG).expect("config parses");
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let resolved = config.resolve().expect("config resolves").remove(0);
    let groups = [FixtureGroup {
        category: "lint".to_string(),
        fixtures: assertions()
            .into_iter()
            .enumerate()
            .map(|(index, assertion)| fixture(index, assertion))
            .chain([http_fixture()])
            .collect(),
    }];
    let files = RubyCodegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("generates");

    let directory = tempfile::tempdir().expect("lint tree");
    for file in &files {
        let path = directory.path().join(&file.path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(path, &file.content).expect("file");
    }
    std::fs::write(
        directory.path().join("poly.toml"),
        "[engines.rbcop]\nformatter = \"rbcop\"\n",
    )
    .expect("poly config");
    let spec = files
        .iter()
        .find(|file| file.path.ends_with("lint_spec.rb"))
        .expect("spec file");
    assert!(spec.content.contains("to be_nil"), "{}", spec.content);
    assert!(spec.content.contains("response['x-id']"), "{}", spec.content);

    // `alef e2e generate` formats what it wrote before stamping it, so layout is the formatter's.
    for args in [&["fmt", "--fix", "--fix-generated"][..], &["lint"][..]] {
        let output = std::process::Command::new("poly")
            .args(args)
            .args(["--no-cache", "."])
            .current_dir(directory.path())
            .output()
            .expect("poly runs");
        assert!(
            output.status.success(),
            "poly {args:?}:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr),
        );
    }
}
