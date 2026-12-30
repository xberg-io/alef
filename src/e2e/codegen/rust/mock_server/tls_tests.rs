//! `{{mock_tls_origin}}` opts a generated mock server into TLS. The compile-and-run test writes
//! the generated e2e crate to a temporary directory and performs real handshakes against both the
//! standalone binary and the in-process `MockServer`.

use super::render_mock_server_module;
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

fn generate(fixture: &serde_json::Value) -> Vec<GeneratedFile> {
    let parsed: NewAlefConfig = toml::from_str(CONFIG).expect("e2e config must parse");
    let e2e = parsed.crates[0].e2e.clone().expect("e2e config present");
    let resolved = parsed.resolve().expect("config resolves").remove(0);
    let fixture: Fixture = serde_json::from_value(fixture.clone()).expect("fixture must parse");
    let groups = [FixtureGroup {
        category: "redirect".to_string(),
        fixtures: vec![fixture],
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
    let files = generate(&redirect_fixture("/secure"));
    for suffix in ["Cargo.toml", "src/main.rs", "tests/mock_server.rs"] {
        let generated = content(&files, suffix).to_lowercase();
        for marker in ["tls", "rcgen"] {
            assert!(!generated.contains(marker), "{suffix} must not mention {marker}");
        }
    }
    assert!(
        content(&files, "tests/mock_server.rs").ends_with(render_mock_server_module().as_str()),
        "the module must be the plain rendering"
    );
}

#[test]
fn generated_servers_serve_the_tls_origin_over_a_verified_handshake() {
    let _cargo_lock = crate::test_support::RealCargoGuard::acquire();
    let fixture = redirect_fixture("{{mock_tls_origin}}/secure");
    let files = generate(&fixture);

    let root = tempfile::tempdir().expect("temporary project");
    let write = |path: &str, text: &str| {
        let path = root.path().join(path);
        std::fs::create_dir_all(path.parent().expect("file has a parent")).expect("create directory");
        std::fs::write(path, text).expect("write probe file");
    };
    write("fixtures/tls_redirect.json", &fixture.to_string());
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
