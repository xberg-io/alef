//! A serde type with its own `from_json` wants the symbol the lifecycle helper uses. Only a real
//! build shows that one definition remains, and a C consumer which one it is.
#![cfg(unix)]

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::Language;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const DEPENDENCIES: &str = "serde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n";

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.ffi]
prefix = "demo_kit"
lib_name = "sample_core_ffi"

[crates.scaffold]
repository = "https://example.com/sample"
authors = ["Sample <sample@example.com>"]
license = "MIT"
description = "Sample"
"#;

/// The method doubles `retries`, so a consumer can tell it from a plain serde decode.
const CORE: &str = r#"
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Settings {
    pub retries: u32,
}

impl Settings {
    pub fn from_json(json: &str) -> Result<Self, String> {
        let mut settings: Self = serde_json::from_str(json).map_err(|error| error.to_string())?;
        settings.retries *= 2;
        Ok(settings)
    }
}

pub fn retries(settings: Settings) -> u32 {
    settings.retries
}
"#;

#[test]
fn should_export_the_types_own_from_json_once_and_compile() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), CORE, DEPENDENCIES, ALEF_TOML);
    fixture.generate(Language::Ffi, &FfiBackend);
    let library_dir = fixture.build_ffi("ffi-from-json-probe");

    let printed = ffi_fixture::run_c_consumer(
        &fixture,
        &library_dir,
        "sample_core_ffi",
        r#"
#include <stdio.h>
#include "demo_kit.h"

int main(void) {
    uint64_t settings = demo_kit_settings_from_json("{\"retries\": 21}");
    if (settings == 0) return 1;
    printf("%u\n", demo_kit_retries(settings));
    demo_kit_settings_free(settings);
    return demo_kit_settings_from_json("not json") == 0 ? 0 : 2;
}
"#,
    );

    assert_eq!(printed, "42\n");
}

#[test]
fn should_fail_generation_when_from_json_cannot_stand_in_for_the_serde_constructor() {
    for signature in [
        "pub fn from_json(&self) -> u32 { self.retries }",
        "pub fn from_json(json: &str, strict: bool) -> Result<Self, String> { let _ = (json, strict); Err(String::new()) }",
    ] {
        let directory = tempfile::tempdir().expect("tempdir");
        let core = format!(
            "use serde::{{Deserialize, Serialize}};\n#[derive(Clone, Serialize, Deserialize)]\n\
             pub struct Settings {{ pub retries: u32 }}\nimpl Settings {{ {signature} }}\n"
        );
        let fixture = ffi_fixture::Fixture::new(directory.path(), &core, DEPENDENCIES, ALEF_TOML);

        let error = FfiBackend
            .generate_bindings(&fixture.api, &fixture.config)
            .expect_err(signature)
            .to_string();

        assert_eq!(
            error,
            "`Settings.from_json` needs the symbol `demo_kit_settings_from_json`, which the serde constructor of \
             `Settings` uses. Make it an associated function from one JSON string to `Self`, rename it, or add \
             \"Settings.from_json\" to `[crates.exclude] methods`."
        );
    }
}
