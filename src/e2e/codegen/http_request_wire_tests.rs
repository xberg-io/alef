//! What an HTTP fixture's request puts on the wire, in every backend that renders one.

use super::E2eCodegen;
use super::test_support::generate_from_toml;

const CONFIG: &str = r#"
[workspace]
languages = ["rust", "python", "node", "wasm", "go", "java", "kotlin", "csharp", "php", "ruby", "elixir", "zig", "dart", "swift"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "serve"
module = "sample"
result_var = "result"
args = []
"#;

/// The same config with a server-under-test harness, under which Python renders a suite of its own.
fn harness_config() -> String {
    format!("{CONFIG}\n[crates.e2e.harness]\nimports = [\"sample\"]\n")
}

fn render(codegen: &dyn E2eCodegen, config: &str, request: serde_json::Value) -> String {
    let path = request["path"].clone();
    let method = request["method"].clone();
    let fixture = serde_json::json!({
        "id": "session_probe",
        "description": "Probing a session",
        "http": {
            "handler": {"route": path, "method": method},
            "request": request,
            "expected_response": {"status_code": 200}
        }
    });
    generate_from_toml(codegen, config, &[fixture], &[], &[])
}

fn assert_each(config: &str, request: &serde_json::Value, cases: &[(&dyn E2eCodegen, &[&str])]) {
    let failures: Vec<String> = cases
        .iter()
        .filter_map(|(codegen, expected)| {
            let out = render(*codegen, config, request.clone());
            let missing: Vec<&&str> = expected.iter().filter(|snippet| !out.contains(**snippet)).collect();
            let lines: Vec<&str> = out
                .lines()
                .filter(|line| {
                    let line = line.to_ascii_lowercase();
                    ["cookie", "content-type", "content_type", "body"]
                        .iter()
                        .any(|word| line.contains(word))
                })
                .collect();
            (!missing.is_empty()).then(|| {
                format!(
                    "{}: missing {missing:?} in\n{}",
                    codegen.language_name(),
                    lines.join("\n")
                )
            })
        })
        .collect();
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}

fn cookie_request() -> serde_json::Value {
    serde_json::json!({
        "method": "GET",
        "path": "/me",
        "headers": {"X-Trace": "1"},
        "cookies": {"session": "abc", "theme": "dark"}
    })
}

#[test]
fn every_backend_sends_the_fixtures_cookies() {
    const PAIRS: &str = "session=abc; theme=dark";
    assert_each(
        CONFIG,
        &cookie_request(),
        &[
            (&super::rust::RustE2eCodegen, &[PAIRS, "X-Trace"]),
            (&super::python::PythonE2eCodegen, &[PAIRS, "X-Trace"]),
            (&super::typescript::TypeScriptCodegen, &[PAIRS, "X-Trace"]),
            (&super::wasm::WasmCodegen, &[PAIRS, "X-Trace"]),
            (&super::go::GoCodegen, &["Value: `abc`", "X-Trace"]),
            (&super::java::JavaCodegen, &[PAIRS, "X-Trace"]),
            (&super::kotlin::KotlinE2eCodegen, &[PAIRS, "X-Trace"]),
            (&super::csharp::CSharpCodegen, &[PAIRS, "X-Trace"]),
            // One `headers` entry: a second one would replace the first.
            (
                &super::php::PhpCodegen,
                &["'headers' => [\"Cookie\" => \"session=abc; theme=dark\", \"X-Trace\" => \"1\"]"],
            ),
            (&super::ruby::RubyCodegen, &[PAIRS, "X-Trace"]),
            (&super::elixir::ElixirCodegen, &[PAIRS, "X-Trace"]),
            (&super::zig::ZigE2eCodegen, &[PAIRS, "X-Trace"]),
            (&super::dart::DartE2eCodegen, &[PAIRS]),
            (&super::swift::SwiftE2eCodegen, &[PAIRS, "X-Trace"]),
        ],
    );
}

#[test]
fn the_python_server_harness_suite_sends_the_fixtures_cookies() {
    assert_each(
        &harness_config(),
        &cookie_request(),
        &[(&super::python::PythonE2eCodegen, &["session=abc; theme=dark"])],
    );
}
