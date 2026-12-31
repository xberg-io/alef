//! What an HTTP fixture's request puts on the wire, in every backend that renders one.

use crate::e2e::codegen::test_support::generate_from_toml;
use crate::e2e::codegen::{
    E2eCodegen, csharp, dart, elixir, go, java, kotlin, php, python, ruby, rust, swift, typescript, wasm, zig,
};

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
            (&rust::RustE2eCodegen, &[PAIRS, "X-Trace"]),
            (&python::PythonE2eCodegen, &[PAIRS, "X-Trace"]),
            (&typescript::TypeScriptCodegen, &[PAIRS, "X-Trace"]),
            (&wasm::WasmCodegen, &[PAIRS, "X-Trace"]),
            (&go::GoCodegen, &["Value: `abc`", "X-Trace"]),
            (&java::JavaCodegen, &[PAIRS, "X-Trace"]),
            (&kotlin::KotlinE2eCodegen, &[PAIRS, "X-Trace"]),
            (&csharp::CSharpCodegen, &[PAIRS, "X-Trace"]),
            // One `headers` entry: a second one would replace the first.
            (
                &php::PhpCodegen,
                &["'headers' => [\"Cookie\" => \"session=abc; theme=dark\", \"X-Trace\" => \"1\"]"],
            ),
            (&ruby::RubyCodegen, &[PAIRS, "X-Trace"]),
            (&elixir::ElixirCodegen, &[PAIRS, "X-Trace"]),
            (&zig::ZigE2eCodegen, &[PAIRS, "X-Trace"]),
            (&dart::DartE2eCodegen, &[PAIRS]),
            (&swift::SwiftE2eCodegen, &[PAIRS, "X-Trace"]),
        ],
    );
}

#[test]
fn the_python_server_harness_suite_sends_the_fixtures_cookies() {
    assert_each(
        &harness_config(),
        &cookie_request(),
        &[(&python::PythonE2eCodegen, &["session=abc; theme=dark"])],
    );
}

/// Each backend's spelling of a request whose string body reaches the server unquoted.
fn body_cases(literal: [&'static str; 14]) -> Vec<(&'static dyn E2eCodegen, &'static str)> {
    let codegens: [&'static dyn E2eCodegen; 14] = [
        &rust::RustE2eCodegen,
        &python::PythonE2eCodegen,
        &typescript::TypeScriptCodegen,
        &wasm::WasmCodegen,
        &go::GoCodegen,
        &java::JavaCodegen,
        &kotlin::KotlinE2eCodegen,
        &csharp::CSharpCodegen,
        &php::PhpCodegen,
        &ruby::RubyCodegen,
        &elixir::ElixirCodegen,
        &zig::ZigE2eCodegen,
        &dart::DartE2eCodegen,
        &swift::SwiftE2eCodegen,
    ];
    codegens.into_iter().zip(literal).collect()
}

const PLAIN_TEXT_BODY: [&str; 14] = [
    r#""say hello".as_bytes()"#,
    r#"_body = ("say hello").encode()"#,
    r#"body: Buffer.from("say hello", 'utf-8')"#,
    r#"body: Buffer.from("say hello", 'utf-8')"#,
    "strings.NewReader(`say hello`)",
    r#"ofString("say hello")"#,
    r#"ofString("say hello")"#,
    r#"StringContent("say hello", System.Text.Encoding.UTF8, "text/plain")"#,
    r#"'body' => "say hello""#,
    "request.body = 'say hello'\n",
    r#"body: "say hello""#,
    r#"body_bytes: []const u8 = "say hello";"#,
    "utf8.encode('say hello')",
    r#"_req.httpBody = "say hello".data(using: .utf8)"#,
];

/// The same bodies under `application/json`: only C#'s literal names the content type itself.
const PLAIN_TEXT_BODY_AS_JSON: [&str; 14] = {
    let mut bodies = PLAIN_TEXT_BODY;
    bodies[7] = r#"StringContent("say hello", System.Text.Encoding.UTF8, "application/json")"#;
    bodies
};

fn assert_body(request: &serde_json::Value, bodies: [&'static str; 14], content_type: &str) {
    let expected: Vec<[&str; 2]> = bodies.iter().map(|body| [*body, content_type]).collect();
    let cases: Vec<(&dyn E2eCodegen, &[&str])> = body_cases(bodies)
        .into_iter()
        .zip(&expected)
        .map(|((codegen, _), snippets)| (codegen, snippets.as_slice()))
        .collect();
    assert_each(CONFIG, request, &cases);
}

#[test]
fn every_backend_sends_a_string_body_as_written_with_its_declared_content_type() {
    let request = serde_json::json!({
        "method": "POST",
        "path": "/me",
        "content_type": "text/plain",
        "body": "say hello"
    });
    assert_body(&request, PLAIN_TEXT_BODY, "text/plain");
}

#[test]
fn every_backend_leaves_a_malformed_json_body_malformed() {
    let request = serde_json::json!({
        "method": "POST",
        "path": "/me",
        "headers": {"Content-Type": "application/json"},
        "body": "say hello"
    });
    assert_body(&request, PLAIN_TEXT_BODY_AS_JSON, "application/json");
}

#[test]
fn the_python_server_harness_suite_sends_a_string_body_as_written() {
    let request = serde_json::json!({
        "method": "POST",
        "path": "/me",
        "content_type": "application/xml",
        "body": "<a/>"
    });
    assert_each(
        &harness_config(),
        &request,
        &[(
            &python::PythonE2eCodegen,
            &[r#"_body = ("<a/>").encode()"#, r#""application/xml""#],
        )],
    );
}
