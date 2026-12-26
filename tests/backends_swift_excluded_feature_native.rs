//! swift-bridge ignores `#[cfg]` on an `extern "Rust"` block, so a function behind a feature the
//! generated crate does not enable by default must not be declared at all (#1254).
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::backends::swift::SwiftBackend;
use alef::core::config::Language;
use std::process::Command;

#[path = "support/ffi_fixture.rs"]
#[allow(dead_code)]
mod ffi_fixture;

const CORE: &str = r#"
pub type Error = String;

pub fn always() -> String {
    "always".to_string()
}

#[cfg(feature = "rerank")]
pub struct Ranking {
    pub score: u32,
}

#[cfg(feature = "rerank")]
pub fn rerank(query: String) -> Result<Ranking, String> {
    Ok(Ranking { score: query.len() as u32 })
}
"#;

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi", "swift"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]
features = ["full"]

[crates.scaffold]
repository = "https://example.invalid/sample"
authors = ["Sample <sample@example.invalid>"]
license = "MIT"
description = "Sample"

[crates.ffi]
prefix = "demo_kit"
lib_name = "sample_core_ffi"

[crates.swift]
excluded_default_features = ["rerank"]
"#;

#[test]
#[ignore = "builds the generated crates with cargo"]
fn should_build_the_swift_crate_without_an_excluded_default_feature() {
    let directory = tempfile::tempdir().expect("tempdir");
    let mut fixture = ffi_fixture::Fixture::new(directory.path(), CORE, "", ALEF_TOML);
    // The extraction pipeline names the API after the package, which the manifest renames from.
    fixture.api.crate_name = "sample-core".to_string();
    let manifest = directory.path().join("crates/sample-core/Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("core manifest");
    ffi_fixture::write(&manifest, &format!("{content}\n[features]\nfull = []\nrerank = []\n"));
    fixture.generate(Language::Ffi, &FfiBackend);
    let files = fixture.generate(Language::Swift, &SwiftBackend);

    let crate_dir = files
        .iter()
        .find(|path| path.ends_with("rust/src/lib.rs"))
        .and_then(|path| path.parent())
        .and_then(|path| path.parent())
        .expect("Swift Rust crate");
    let manifest = crate_dir.join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("Swift manifest");
    assert!(content.contains("rerank = [\"sample_core/rerank\"]"), "{content}");
    ffi_fixture::write(&manifest, &format!("{content}\n[workspace]\n"));

    ffi_fixture::run(
        Command::new("cargo")
            .args(["build", "--quiet"])
            .current_dir(crate_dir)
            .env(
                "CARGO_TARGET_DIR",
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/swift-excluded-feature"),
            )
            .env_remove("CARGO_BUILD_TARGET")
            .env("RUSTC_WRAPPER", ""),
    );
}
