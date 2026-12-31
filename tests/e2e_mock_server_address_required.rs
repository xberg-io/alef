//! A generated test without a mock server address fails; it never calls a built-in address
//! (alef #1471). ~keep

use alef::core::config::NewAlefConfig;
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::elixir::ElixirCodegen;
use alef::e2e::codegen::gleam::GleamE2eCodegen;
use alef::e2e::codegen::python::PythonE2eCodegen;
use alef::e2e::codegen::ruby::RubyCodegen;
use alef::e2e::fixture::{Fixture, FixtureGroup};

/// Every generated file of a suite whose one fixture reaches the mock server through a `mock_url`
/// argument, a client factory and a request count, plus one HTTP fixture.
fn generate(codegen: &dyn E2eCodegen, language: &str) -> String {
    let toml_src = format!(
        r#"
[workspace]
languages = ["{language}"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "ping"
result_var = "result"
args = [{{ name = "url", field = "input.url", type = "mock_url" }}]

[crates.e2e.call.overrides.{language}]
client_factory = "create_client"
"#
    );
    let cfg: NewAlefConfig = toml::from_str(&toml_src).expect("config parses");
    let e2e = cfg.crates[0].e2e.clone().expect("e2e config present");
    let resolved = cfg.resolve().expect("config resolves").remove(0);
    let call: Fixture = serde_json::from_value(serde_json::json!({
        "id": "counts_requests",
        "description": "counts requests",
        "input": {"url": "/page"},
        "mock_response": {"status": 200, "body": {}},
        "assertions": [{"type": "equals", "field": "mock.requests.total", "value": 1}]
    }))
    .expect("call fixture");
    let http: Fixture = serde_json::from_value(serde_json::json!({
        "id": "pings",
        "description": "pings",
        "http": {
            "handler": {"route": "/ping", "method": "GET"},
            "request": {"method": "GET", "path": "/ping"},
            "expected_response": {"status_code": 200}
        }
    }))
    .expect("http fixture");
    let groups = vec![FixtureGroup {
        category: "smoke".to_string(),
        fixtures: vec![call, http],
    }];
    codegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("generation succeeds")
        .iter()
        .map(|file| format!("=== {}\n{}\n", file.path.display(), file.content))
        .collect()
}

#[test]
fn gleam_lookups_panic_when_the_address_is_unset() {
    let out = generate(&GleamE2eCodegen, "gleam");
    assert!(!out.contains("localhost:8080"), "{out}");
    let message = "panic as \"MOCK_SERVER_URL is not set";
    // The argument, the client factory and the request count each look the address up. ~keep
    assert!(out.matches(message).count() >= 3, "{out}");
}

#[test]
fn elixir_lookups_raise_when_the_address_is_unset() {
    let out = generate(&ElixirCodegen, "elixir");
    assert!(!out.contains("localhost:8080"), "{out}");
    assert!(
        out.contains("defp mock_server_url do\n    System.fetch_env!(\"MOCK_SERVER_URL\")"),
        "{out}"
    );
    assert!(
        out.contains("alef_mock_request_count(System.fetch_env!(\"MOCK_SERVER_URL\"), "),
        "{out}"
    );
}

#[test]
fn python_helper_raises_when_the_address_is_unset() {
    let out = generate(&PythonE2eCodegen, "python");
    assert!(!out.contains("localhost:8080"), "{out}");
    assert!(out.contains("base_url = os.environ[\"MOCK_SERVER_URL\"]"), "{out}");
}

#[test]
fn ruby_helper_raises_when_the_address_is_unset() {
    let out = generate(&RubyCodegen, "ruby");
    assert!(!out.contains("localhost:8080"), "{out}");
    assert!(out.contains("ENV.fetch('MOCK_SERVER_URL') }"), "{out}");
}
