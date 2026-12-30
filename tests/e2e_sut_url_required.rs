//! A generated HTTP test with no server address has to say so. A built-in default sends the
//! request to whatever happens to listen there.

use alef::core::config::new_config::NewAlefConfig;
use alef::e2e::codegen::all_generators;
use alef::e2e::fixture::{Fixture, FixtureGroup};

// Ruby is absent: with a harness configured, a consumer extension owns its spec files.
const LANGUAGES: &[&str] = &[
    "python", "node", "go", "java", "php", "elixir", "swift", "dart", "csharp", "zig", "gleam", "kotlin",
];

const MESSAGE: &str = "SUT_URL is not set";

fn generate(language: &str) -> Vec<(String, String)> {
    let toml_src = format!(
        r#"
[workspace]
languages = ["{language}"]

[[crates]]
name = "testlib"
sources = ["src/lib.rs"]

[crates.go]
module = "github.com/test/testlib"

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "process"
module = "testlib"
result_var = "result"
args = []

[crates.e2e.harness]
imports = ["sample_app"]
"#
    );
    let config: NewAlefConfig = toml::from_str(&toml_src).expect("config parses");
    let e2e = config.crates[0].e2e.clone().expect("e2e section");
    let resolved = config.resolve().expect("config resolves").remove(0);
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "get_item",
        "category": "items",
        "description": "Get an item",
        "http": {
            "handler": { "route": "/items", "method": "GET" },
            "request": { "method": "GET", "path": "/items" },
            "expected_response": { "status_code": 200 }
        }
    }))
    .expect("fixture parses");
    let groups = vec![FixtureGroup {
        category: "items".to_owned(),
        fixtures: vec![fixture],
    }];
    all_generators()
        .iter()
        .find(|generator| generator.language_name() == language)
        .expect("generator exists")
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("generation succeeds")
        .into_iter()
        .map(|file| (file.path.to_string_lossy().into_owned(), file.content))
        .collect()
}

#[test]
fn http_tests_fail_clearly_without_a_server_address() {
    let silent: Vec<&str> = LANGUAGES
        .iter()
        .copied()
        .filter(|language| !generate(language).iter().any(|(_, content)| content.contains(MESSAGE)))
        .collect();
    assert!(silent.is_empty(), "no `{MESSAGE}` failure generated for {silent:?}");
}

#[test]
fn an_explicit_sut_url_wins_over_the_mock_server_url() {
    let cases = [
        ("node", "process.env.SUT_URL || process.env.MOCK_SERVER_URL"),
        (
            "dart",
            "Platform.environment['SUT_URL'] ?? Platform.environment['MOCK_SERVER_URL']",
        ),
        (
            "csharp",
            "GetEnvironmentVariable(\"SUT_URL\") ?? Environment.GetEnvironmentVariable(\"MOCK_SERVER_URL\")",
        ),
        (
            "kotlin",
            "System.getenv(\"SUT_URL\") ?: System.getProperty(\"SUT_URL\") ?: System.getenv(\"MOCK_SERVER_URL\")",
        ),
        (
            "zig",
            "getenv(\"SUT_URL\")) |v| std.mem.span(v) else if (std.c.getenv(\"MOCK_SERVER_URL\")",
        ),
        ("gleam", "case envoy.get(\"SUT_URL\") {"),
    ];
    let wrong: Vec<&str> = cases
        .iter()
        .filter(|(language, expected)| !generate(language).iter().any(|(_, content)| content.contains(expected)))
        .map(|(language, _)| *language)
        .collect();
    assert!(wrong.is_empty(), "SUT_URL is not preferred by {wrong:?}");
}
