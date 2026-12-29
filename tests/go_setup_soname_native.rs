//! A packaged Linux library carries its SONAME alias, and the generated Go `cmd/setup` unpacks it:
//! the program linked against `lib*.so` looks up `lib*.so.<abi_version>` at run time (#1266).
#![cfg(unix)]

use alef::backends::go::GoBackend;
use alef::core::config::Language;
use alef::publish::package::go::package_go_ffi;
use alef::publish::platform::RustTarget;
use std::process::Command;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
pub fn version_number() -> u32 {
    1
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
abi_version = 3
"#;

const EXTRACT_TEST: &str = r#"package main

import (
	"os"
	"path/filepath"
	"testing"
)

func TestExtractsTheSoname(t *testing.T) {
	archive, err := os.Open(os.Getenv("ARCHIVE"))
	if err != nil {
		t.Fatal(err)
	}
	defer archive.Close()
	dir := t.TempDir()
	if err := extractTarGz(archive, dir); err != nil {
		t.Fatal(err)
	}
	contents, err := os.ReadFile(filepath.Join(dir, "libsample_core_ffi.so.3"))
	if err != nil {
		t.Fatal(err)
	}
	if string(contents) != "library" {
		t.Fatalf("unexpected contents %q", contents)
	}
}
"#;

#[test]
fn the_go_setup_command_unpacks_the_versioned_library_name() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), CORE, "", ALEF_TOML);
    let files = fixture.generate(Language::Go, &GoBackend);
    let setup = files
        .iter()
        .find(|path| path.ends_with("cmd/setup/main.go"))
        .expect("cmd/setup is generated");
    ffi_fixture::write(&setup.with_file_name("main_test.go"), EXTRACT_TEST);

    let target = RustTarget::parse("x86_64-unknown-linux-gnu").expect("target");
    ffi_fixture::write(
        &fixture
            .root
            .join("target/x86_64-unknown-linux-gnu/release/libsample_core_ffi.so"),
        "library",
    );
    let output = fixture.root.join("dist");
    std::fs::create_dir_all(&output).expect("dist");
    ffi_fixture::write(&fixture.root.join("LICENSE"), "license text\n");
    let artifact = package_go_ffi(&fixture.config, &target, &fixture.root, &output, "0.1.0").expect("packages");

    let module = setup.ancestors().nth(3).expect("Go module directory");
    ffi_fixture::run(
        Command::new("go")
            .args(["test", "-count=1", "./cmd/setup"])
            .current_dir(module)
            .env("ARCHIVE", &artifact.path)
            .env("GOFLAGS", "-mod=mod"),
    );
}
