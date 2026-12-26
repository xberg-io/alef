//! A function returning a serde data enum hands Go the variant, not `nil`: `encoding/json` cannot
//! fill the sealed interface, so every decode goes through `Unmarshal{Type}`.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::backends::go::GoBackend;
use alef::core::config::Language;
use std::process::Command;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind")]
pub enum Shape {
    Circle { radius: u32 },
    Square { side: u32 },
}

pub fn default_shape() -> Shape {
    Shape::Circle { radius: 3 }
}

pub fn maybe_shape(wanted: bool) -> Option<Shape> {
    wanted.then_some(Shape::Square { side: 4 })
}

pub fn checked_shape() -> Result<Shape, String> {
    Ok(Shape::Circle { radius: 5 })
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
"#;

const PROBE: &str = r#"package {package}

import (
	"fmt"
	"strings"
	"testing"
)

func TestSumTypeReturns(t *testing.T) {
	checked, err := CheckedShape()
	if err != nil {
		t.Fatal(err)
	}
	for _, got := range []struct {
		value *Shape
		want  string
	}{
		{DefaultShape(), "3"},
		{MaybeShape(true), "4"},
		{checked, "5"},
	} {
		if got.value == nil || *got.value == nil {
			t.Fatalf("want %s, got nil", got.want)
		}
		if text := fmt.Sprintf("%+v", *got.value); !strings.Contains(text, got.want) {
			t.Fatalf("want %s, got %s", got.want, text)
		}
	}
	if MaybeShape(false) != nil {
		t.Fatal("None must stay nil")
	}
}
"#;

#[test]
fn should_return_the_variant_of_a_sum_type_from_go() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(
        directory.path(),
        CORE,
        "serde = { version = \"1\", features = [\"derive\"] }\n",
        ALEF_TOML,
    );
    fixture.generate(Language::Ffi, &FfiBackend);
    let go_files = fixture.generate(Language::Go, &GoBackend);
    let library_dir = fixture.build_ffi("ffi-go-sum-type-return");

    let binding = go_files
        .iter()
        .find(|path| path.ends_with("binding.go"))
        .expect("binding file");
    let package_dir = binding.parent().expect("Go package directory");
    let header = fixture.header_path();
    ffi_fixture::write(
        &package_dir
            .join("include")
            .join(header.file_name().expect("header name")),
        &std::fs::read_to_string(&header).expect("generated header"),
    );
    let source = std::fs::read_to_string(binding).expect("binding source");
    let package = source
        .lines()
        .find_map(|line| line.strip_prefix("package "))
        .expect("package clause");
    ffi_fixture::write(
        &package_dir.join("sum_type_return_test.go"),
        &PROBE.replace("{package}", package),
    );

    ffi_fixture::run(
        Command::new("go")
            .args(["test", "-mod=mod", "-count=1", "."])
            .current_dir(package_dir)
            .env("GOWORK", "off")
            .env("CGO_LDFLAGS", format!("-L{0} -Wl,-rpath,{0}", library_dir.display())),
    );
}
