//! A generated test without a mock server address fails; it never calls a built-in address
//! (alef #1471). ~keep

use alef::core::config::NewAlefConfig;
use alef::e2e::codegen::E2eCodegen;
use alef::e2e::codegen::c::CCodegen;
use alef::e2e::codegen::csharp::CSharpCodegen;
use alef::e2e::codegen::elixir::ElixirCodegen;
use alef::e2e::codegen::gleam::GleamE2eCodegen;
use alef::e2e::codegen::go::GoCodegen;
use alef::e2e::codegen::java::JavaCodegen;
use alef::e2e::codegen::kotlin::KotlinE2eCodegen;
use alef::e2e::codegen::kotlin_android::KotlinAndroidE2eCodegen;
use alef::e2e::codegen::php::PhpCodegen;
use alef::e2e::codegen::python::PythonE2eCodegen;
use alef::e2e::codegen::ruby::RubyCodegen;
use alef::e2e::codegen::rust::RustE2eCodegen;
use alef::e2e::codegen::typescript::TypeScriptCodegen;
use alef::e2e::codegen::wasm::WasmCodegen;
use alef::e2e::codegen::zig::ZigE2eCodegen;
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

/// Every generated file of a suite whose one fixture, given as `fixture`, calls `ping` with `args`.
fn suite(codegen: &dyn E2eCodegen, language: &str, args: &str, overrides: &str, fixture: serde_json::Value) -> String {
    let toml_src = format!(
        r#"
[workspace]
languages = ["{language}"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures-that-do-not-exist"
output = "e2e"

[crates.e2e.call]
function = "ping"
result_var = "result"
args = {args}
{overrides}
"#
    );
    let cfg: NewAlefConfig = toml::from_str(&toml_src).expect("config parses");
    let e2e = cfg.crates[0].e2e.clone().expect("e2e config present");
    let resolved = cfg.resolve().expect("config resolves").remove(0);
    let groups = vec![FixtureGroup {
        category: "smoke".to_string(),
        fixtures: vec![serde_json::from_value(fixture).expect("fixture")],
    }];
    codegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("generation succeeds")
        .iter()
        .map(|file| format!("=== {}\n{}\n", file.path.display(), file.content))
        .collect()
}

const ADDRESS_ARGS: &str = r#"[
    { name = "url", field = "input.url", type = "mock_url" },
    { name = "urls", field = "input.urls", type = "mock_url_list" },
    { name = "links", field = "input.links", type = "json_object", element_type = "String" },
]"#;

/// A fixture that takes the server address in every argument shape.
fn address_fixture(extra: serde_json::Value) -> serde_json::Value {
    let mut fixture = serde_json::json!({
        "id": "takes_address",
        "description": "takes the address",
        "input": {"url": "/page", "urls": ["/a"], "links": ["$mock_url/b"]},
        "assertions": [{"type": "not_error"}]
    });
    for (key, value) in extra.as_object().expect("object") {
        fixture[key] = value.clone();
    }
    fixture
}

#[test]
fn elixir_address_arguments_raise_when_the_address_is_unset() {
    let factory = "[crates.e2e.call.overrides.elixir]\nclient_factory = \"create_client\"";
    for extra in [
        serde_json::json!({}),
        serde_json::json!({"mock_response": {"status": 200}}),
        serde_json::json!({"mock_response": {"status": 500}, "assertions": [{"type": "error"}]}),
        serde_json::json!({"mock_response": {"status": 200}, "env": {"api_key_var": "DEMO_API_KEY"}}),
    ] {
        let out = suite(&ElixirCodegen, "elixir", ADDRESS_ARGS, factory, address_fixture(extra));
        assert!(!out.contains("System.get_env(\"MOCK_SERVER_URL\") || \"\""), "{out}");
        assert!(!out.contains("#{System.get_env(\"MOCK_SERVER_URL\")}"), "{out}");
        // The URL, the URL list, the list element and the client factory. ~keep
        assert!(
            out.matches("System.fetch_env!(\"MOCK_SERVER_URL\")").count() >= 4,
            "{out}"
        );
    }
}

#[test]
fn java_url_lists_have_no_built_in_address() {
    let out = suite(
        &JavaCodegen,
        "java",
        ADDRESS_ARGS,
        "",
        address_fixture(serde_json::json!({})),
    );
    assert!(out.contains("String urlsBase = "), "{out}");
    assert!(!out.contains("localhost:8000"), "{out}");
}

#[test]
fn ruby_client_factories_raise_when_the_address_is_unset() {
    let factory = "[crates.e2e.call.overrides.ruby]\nclient_factory = \"create_client\"";
    for streaming in ["", "streaming = true\n"] {
        let fixture = address_fixture(serde_json::json!({
            "mock_response": {"status": 200, "stream_chunks": []},
            "env": {"api_key_var": "DEMO_API_KEY"}
        }));
        let overrides = format!("{streaming}{factory}");
        let out = suite(&RubyCodegen, "ruby", "[]", &overrides, fixture);
        assert!(
            out.contains("mock_url = \"#{ENV.fetch('MOCK_SERVER_URL')}/fixtures/takes_address\""),
            "{out}"
        );
        assert!(!out.contains("#{ENV['MOCK_SERVER_URL']}"), "{out}");
    }
}

/// Every generator that starts the mock server, and the text only that startup emits.
const SPAWNING_SUITES: [(&dyn E2eCodegen, &str, &str); 14] = [
    (&PythonE2eCodegen, "python", "_MOCK_SERVER_BIN"),
    (&ElixirCodegen, "elixir", "mock-server"),
    (&RubyCodegen, "ruby", "mock-server"),
    (&CSharpCodegen, "csharp", "mock-server"),
    (&CCodegen, "c", "mock-server"),
    (&RustE2eCodegen, "rust", "name = \"mock-server\""),
    (&GoCodegen, "go", "mock-server"),
    (&JavaCodegen, "java", "MockServerListener"),
    (&KotlinE2eCodegen, "kotlin", "MockServerListener"),
    (&KotlinAndroidE2eCodegen, "kotlin_android", "MockServerListener"),
    (&PhpCodegen, "php", "mock-server"),
    (&TypeScriptCodegen, "node", "globalSetup.ts"),
    (&WasmCodegen, "wasm", "globalSetup.ts"),
    (&ZigE2eCodegen, "zig", "mock-server"),
];

/// The generators whose suite of one `args` fixture never starts the mock server.
fn suites_without_a_mock_server(args: &str, calls: &str, fixture: serde_json::Value) -> Vec<&'static str> {
    SPAWNING_SUITES
        .iter()
        .filter(|(codegen, language, marker)| !suite(*codegen, language, args, calls, fixture.clone()).contains(marker))
        .map(|(_, language, _)| *language)
        .collect()
}

/// A suite whose only use of the mock server is an address argument still starts it. ~keep
#[test]
fn a_suite_that_only_takes_server_addresses_starts_the_mock_server() {
    for args in [
        r#"[{ name = "url", field = "input.url", type = "mock_url" }]"#,
        r#"[{ name = "urls", field = "input.urls", type = "mock_url_list" }]"#,
    ] {
        let missing = suites_without_a_mock_server(args, "", address_fixture(serde_json::json!({})));
        assert!(missing.is_empty(), "{args}: {missing:?}");
    }
}

/// So does one where only a follow-up call takes the address.
#[test]
fn a_follow_up_that_takes_a_server_address_starts_the_mock_server() {
    let calls = r#"[crates.e2e.calls.visit]
function = "visit"
result_var = "visited"
args = [{ name = "url", field = "input.url", type = "mock_url" }]"#;
    let fixture = serde_json::json!({
        "id": "visits_later",
        "description": "visits later",
        "input": {},
        "assertions": [{"type": "not_error"}],
        "follow_up": [{"call": "visit", "input": {"url": "/page"}, "assertions": [{"type": "not_error"}]}]
    });
    let missing = suites_without_a_mock_server("[]", calls, fixture);
    assert!(missing.is_empty(), "{missing:?}");
}
