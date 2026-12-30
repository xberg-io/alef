//! `{{mock_tls_origin}}` opts a generated mock server into TLS. The compile-and-run test writes
//! the generated e2e crate to a temporary directory and performs real handshakes against both the
//! standalone binary and the in-process `MockServer`.

use super::{render_mock_server_binary, render_mock_server_module};
use crate::core::backend::GeneratedFile;
use crate::core::config::NewAlefConfig;
use crate::e2e::codegen::E2eCodegen;
use crate::e2e::codegen::rust::RustE2eCodegen;
use crate::e2e::fixture::{Fixture, FixtureGroup};

const CONFIG: &str = r#"
[workspace]
languages = ["rust"]

[[crates]]
name = "sample-core"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "process"
module = "sample_core"
result_var = "result"
async = true

[crates.e2e.packages.rust]
name = "sample-core"
path = "../../sample-core"
"#;

fn redirect_fixture(target: &str) -> serde_json::Value {
    serde_json::json!({
        "id": "tls_redirect",
        "description": "Redirects to a second page",
        "input": {"mock_responses": [
            {"path": "/", "status_code": 302, "headers": {"Location": target}, "body_inline": ""},
            {"path": "/secure", "status_code": 200, "body_inline": "over tls"}
        ]},
        "assertions": []
    })
}

fn generate(fixtures: &[serde_json::Value], fixtures_dir: &str) -> Vec<GeneratedFile> {
    let parsed: NewAlefConfig = toml::from_str(CONFIG).expect("e2e config must parse");
    let mut e2e = parsed.crates[0].e2e.clone().expect("e2e config present");
    e2e.fixtures = fixtures_dir.to_string();
    let resolved = parsed.resolve().expect("config resolves").remove(0);
    let fixtures: Vec<Fixture> = fixtures
        .iter()
        .map(|fixture| serde_json::from_value(fixture.clone()).expect("fixture must parse"))
        .collect();
    let groups = [FixtureGroup {
        category: "redirect".to_string(),
        fixtures,
    }];
    RustE2eCodegen
        .generate(&groups, &e2e, &resolved, &[], &[], &[], &[])
        .expect("rust e2e crate generates")
}

fn content<'a>(files: &'a [GeneratedFile], suffix: &str) -> &'a str {
    &files
        .iter()
        .find(|file| file.path.ends_with(suffix))
        .unwrap_or_else(|| panic!("{suffix} not generated"))
        .content
}

#[test]
fn servers_without_the_tls_token_carry_no_tls_code_or_dependencies() {
    let files = generate(&[redirect_fixture("/secure")], "no-such-fixtures-dir");
    for suffix in ["Cargo.toml", "src/main.rs", "tests/mock_server.rs"] {
        let generated = content(&files, suffix).to_lowercase();
        for marker in ["tls", "rcgen"] {
            assert!(!generated.contains(marker), "{suffix} must not mention {marker}");
        }
    }
    assert_eq!(content(&files, "tests/mock_server.rs"), render_mock_server_module());
    assert_eq!(content(&files, "src/main.rs"), render_mock_server_binary());
}

/// `exclude_categories` keeps a fixture out of the generated groups, but the standalone binary
/// still loads it from disk.
#[test]
fn a_token_used_only_by_a_fixture_outside_the_groups_still_enables_tls() {
    let fixtures = tempfile::tempdir().expect("fixtures dir");
    let mut excluded = redirect_fixture("{{mock_tls_origin}}/secure");
    excluded["id"] = "excluded".into();
    std::fs::write(fixtures.path().join("excluded.json"), excluded.to_string()).expect("write fixture");

    let files = generate(
        &[redirect_fixture("/secure")],
        fixtures.path().to_str().expect("utf-8 path"),
    );

    assert!(content(&files, "Cargo.toml").contains("rcgen"));
    assert!(content(&files, "src/main.rs").contains("serve_tls_sibling(&shared_table"));
}

#[test]
fn generated_servers_serve_the_tls_origin_over_a_verified_handshake() {
    let _cargo_lock = crate::test_support::RealCargoGuard::acquire();
    let redirect = redirect_fixture("{{mock_tls_origin}}/secure");
    // The token appears only in the body file, so the listener must be chosen from its bytes.
    let from_file = serde_json::json!({
        "id": "tls_body_file",
        "description": "Links to a second page from a body file",
        "input": {"mock_responses": [
            {"path": "/", "status_code": 200, "body_file": "link.txt"},
            {"path": "/secure", "status_code": 200, "body_inline": "over tls"}
        ]},
        "assertions": []
    });

    let root = tempfile::tempdir().expect("temporary project");
    let write = |path: &str, text: &str| {
        let path = root.path().join(path);
        std::fs::create_dir_all(path.parent().expect("file has a parent")).expect("create directory");
        std::fs::write(path, text).expect("write probe file");
    };
    write("fixtures/tls_redirect.json", &redirect.to_string());
    write("fixtures/tls_body_file.json", &from_file.to_string());
    write("fixtures/responses/link.txt", "{{mock_tls_origin}}/secure");
    let fixtures_dir = root.path().join("fixtures");
    let files = generate(&[redirect, from_file], fixtures_dir.to_str().expect("utf-8 path"));
    write(
        "sample-core/Cargo.toml",
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write("sample-core/src/lib.rs", "");
    write("e2e/rust/Cargo.toml", content(&files, "Cargo.toml"));
    write("e2e/rust/src/main.rs", content(&files, "src/main.rs"));
    write("e2e/rust/tests/support/mod.rs", include_str!("testdata/tls_client.rs"));
    write(
        "e2e/rust/tests/binary_probe.rs",
        include_str!("testdata/tls_binary_probe.rs"),
    );
    let module_probe = format!(
        "{}\n{}",
        content(&files, "tests/mock_server.rs"),
        include_str!("testdata/tls_module_probe.rs")
    );
    write("e2e/rust/tests/module_probe.rs", &module_probe);

    let output = std::process::Command::new("cargo")
        .args(["test", "--quiet"])
        .current_dir(root.path().join("e2e/rust"))
        .output()
        .expect("run generated TLS probes");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "generated TLS probe failed:\n{stdout}\n{stderr}"
    );
    assert_eq!(
        stdout.matches("test result: ok. 1 passed").count(),
        2,
        "both handshake probes must actually run:\n{stdout}\n{stderr}"
    );
}
