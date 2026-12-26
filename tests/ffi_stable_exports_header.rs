//! `[crates.ffi] stable_exports` marks every other export in the header cbindgen writes, and a C
//! compiler sees the mark (#1267).
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::process::Command;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Settings {
    pub retries: u32,
}

pub fn answer() -> u32 {
    42
}

pub fn helper() -> u32 {
    7
}
"#;

const DEPENDENCIES: &str = "serde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n";

fn alef_toml(stable_exports: &str) -> String {
    format!(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.ffi]
prefix = "demo"
lib_name = "sample_core_ffi"
stable_exports = [{stable_exports}]
"#
    )
}

const CONSUMER: &str = r#"
#ifdef REJECT_INTERNAL
#define DEMO_INTERNAL __attribute__((deprecated("internal")))
#endif
#include <stdio.h>
#include "HEADER"

int main(void) {
    printf("%u %u\n", (unsigned)demo_answer(), (unsigned)CALL());
    return 0;
}
"#;

/// The `DEMO_INTERNAL` mark, if any, of the declaration of `function`.
fn is_marked(header: &str, function: &str) -> bool {
    let call = format!(" {function}(");
    let lines: Vec<&str> = header.lines().collect();
    let index = lines
        .iter()
        .position(|line| line.contains(&call) && !line.trim_start().starts_with('*'))
        .unwrap_or_else(|| panic!("{function} is not declared:\n{header}"));
    lines[index].contains("DEMO_INTERNAL") || lines[index.saturating_sub(1)].trim() == "DEMO_INTERNAL"
}

#[test]
fn should_mark_every_export_outside_the_stable_list() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(
        directory.path(),
        CORE,
        DEPENDENCIES,
        &alef_toml("\"demo_answer\", \"demo_free_string\""),
    );
    fixture.generate(Language::Ffi, &FfiBackend);
    let library_dir = fixture.build_ffi("ffi-stable-exports-probe");

    let header_path = fixture.header_path();
    let header = std::fs::read_to_string(&header_path).expect("generated header");
    assert!(!header.contains("cbindgen:"), "{header}");
    for stable in ["demo_answer", "demo_free_string"] {
        assert!(!is_marked(&header, stable), "{stable} is stable:\n{header}");
    }
    for internal in ["demo_helper", "demo_settings_retries", "demo_settings_free"] {
        assert!(is_marked(&header, internal), "{internal} is internal:\n{header}");
    }

    let file_name = header_path.file_name().expect("header name").to_string_lossy();
    let consumer = CONSUMER.replace("HEADER", &file_name);
    let call = |function: &str| consumer.replace("CALL", function);
    let printed = ffi_fixture::run_c_consumer(&fixture, &library_dir, "sample_core_ffi", &call("demo_helper"));
    assert_eq!(printed, "42 7\n");

    // A program that defines the macro first is told about each internal function it calls.
    let strict = fixture.root.join("consumer/strict.c");
    for (function, accepted) in [("demo_answer", true), ("demo_helper", false)] {
        ffi_fixture::write(&strict, &format!("#define REJECT_INTERNAL 1\n{}", call(function)));
        let output = ffi_fixture::output(
            Command::new("cc")
                .args(["-std=c11", "-Wall", "-Werror", "-fsyntax-only"])
                .arg(&strict)
                .arg("-I")
                .arg(fixture.ffi_crate_dir().join("include")),
        );
        assert_eq!(output.status.success(), accepted, "{function}: {output:?}");
    }
}

#[test]
fn should_refuse_a_stable_export_that_does_not_exist() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(
        directory.path(),
        CORE,
        DEPENDENCIES,
        &alef_toml("\"demo_answer\", \"demo_missing\""),
    );

    let error = FfiBackend
        .generate_bindings(&fixture.api, &fixture.config)
        .expect_err("a listed name that is not exported must fail");

    assert!(error.to_string().ends_with("does not export: demo_missing"), "{error}");
}
