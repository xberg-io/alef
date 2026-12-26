//! `go vet` accepts the generated Go trait bridge: a `cgo.Handle` is an integer, so converting it to
//! `unsafe.Pointer` in Go is reported as a misuse (#1251).
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::backends::go::GoBackend;
use alef::core::config::Language;
use std::process::Command;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
use std::sync::Arc;

pub type Error = String;

pub trait Plugin: Send + Sync {
    fn name(&self) -> &str;
    fn version(&self) -> String;
    fn initialize(&self) -> Result<(), String>;
    fn shutdown(&self) -> Result<(), String>;
}

pub trait OcrBackend: Plugin {
    fn recognize(&self, image: String) -> Result<String, String>;
    /// Exported as `goOcrBackendUserData`, the name a helper built from the trait alone would take.
    fn user_data(&self, key: String) -> Result<String, String>;
}

#[doc(hidden)]
pub struct OcrRegistry;

impl OcrRegistry {
    pub fn write(&self) -> OcrRegistry {
        OcrRegistry
    }

    pub fn register(&mut self, backend: Arc<dyn OcrBackend>) -> Result<(), String> {
        let _ = backend;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<(), String> {
        let _ = name;
        Ok(())
    }
}

#[doc(hidden)]
pub fn ocr_registry() -> OcrRegistry {
    OcrRegistry
}
"#;

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi", "go"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.scaffold]
repository = "https://example.invalid/sample"
authors = ["Sample <sample@example.invalid>"]
license = "MIT"
description = "Sample"

[crates.ffi]
prefix = "demo_kit"
lib_name = "sample_core_ffi"

[[crates.trait_bridges]]
trait_name = "OcrBackend"
super_trait = "Plugin"
register_fn = "register_ocr_backend"
registry_getter = "sample_core::ocr_registry"
"#;

#[test]
fn should_pass_go_vet_on_the_generated_trait_bridge() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), CORE, "", ALEF_TOML);
    fixture.generate(Language::Ffi, &FfiBackend);
    let go_files = fixture.generate(Language::Go, &GoBackend);
    let library_dir = fixture.build_ffi("ffi-go-trait-bridge-vet");

    let bridges = go_files
        .iter()
        .find(|path| path.ends_with("trait_bridges.go"))
        .expect("trait bridge file");
    let package_dir = bridges.parent().expect("Go package directory");
    let header = fixture.header_path();
    ffi_fixture::write(
        &package_dir
            .join("include")
            .join(header.file_name().expect("header name")),
        &std::fs::read_to_string(&header).expect("generated header"),
    );

    ffi_fixture::run(
        Command::new("go")
            .args(["vet", "-mod=mod", "."])
            .current_dir(package_dir)
            .env("GOWORK", "off")
            .env("CGO_LDFLAGS", format!("-L{}", library_dir.display())),
    );
}
