//! The generated Rust e2e crate, mock server included, passes `clippy -D warnings` (#1407).

use alef::core::config::NewAlefConfig;
use std::path::Path;
use std::process::Command;

const CORE: &str = "pub async fn fetch(url: &str) -> Result<String, std::io::Error> {\n    Ok(url.to_owned())\n}\n";

const FIXTURE: &str = r#"{"id":"fetches_page","description":"fetches a page",
  "input":{"url":"https://example.com"},
  "mock_response":{"status":200,"body":"ok"},
  "assertions":[{"type":"not_error"}]}"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
    std::fs::write(path, content).expect("fixture file");
}

#[test]
#[ignore = "requires the Cargo dependencies of the generated e2e crate and clippy"]
fn generated_rust_e2e_crate_passes_clippy() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    write(&root.join("crates/sample-core/src/lib.rs"), CORE);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n[workspace]\n",
    );
    write(&root.join("fixtures/contract/fetch.json"), FIXTURE);
    let raw: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.call]
function = "fetch"
module = "sample_core"
result_var = "result"
async = true
returns_result = true
args = [{{ name = "url", field = "url", type = "string" }}]
"#,
        fixtures = root.join("fixtures").display()
    ))
    .expect("configuration");
    let mut config = raw.clone().resolve().expect("resolved configuration").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let source = root.join("crates/sample-core/src/lib.rs");
    let api = alef::extract::extractor::extract(&[&source], "sample_core", "0.1.0", None).expect("extraction");
    let e2e = raw.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(
        &config,
        &e2e,
        Some(&["rust".to_string()]),
        &api.types,
        &api.enums,
        &api.functions,
        &api.errors,
    )
    .expect("generation succeeds");
    assert!(error.is_none(), "{error:?}");
    assert!(
        files
            .iter()
            .any(|file| file.content.contains("fn sub_host_resolves_to_loopback")),
        "the mock server is part of the crate"
    );
    for file in files {
        write(&root.join(&file.path), &file.content);
    }

    let output = Command::new("cargo")
        .args(["clippy", "--all-targets", "--", "-D", "warnings"])
        .current_dir(root.join("e2e/rust"))
        .env_remove("CARGO_TARGET_DIR")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("spawns cargo");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}
