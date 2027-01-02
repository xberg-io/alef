//! A method and a field accessor spell the same C symbol. FFI generation must not drop a method
//! the accessor cannot stand in for: Go, C# and the other C ABI backends would call the accessor
//! with the method's signature (#1486).
#![cfg(unix)]

use alef::backends::csharp::CsharpBackend;
use alef::backends::ffi::FfiBackend;
use alef::backends::go::GoBackend;
use alef::backends::zig::ZigBackend;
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
prefix = "demo"
lib_name = "sample_core_ffi"

[crates.scaffold]
repository = "https://example.com/sample"
authors = ["Sample <sample@example.com>"]
license = "MIT"
description = "Sample"
"#;

const STRUCT: &str = r#"
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ServerConfig {
    pub development: bool,
    pub port: u16,
    pub name: String,
    pub label: Option<String>,
    pub tags: Option<Vec<String>>,
    pub blob: Vec<u8>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Limits {
    pub depth: u32,
}

impl Limits {
    pub fn depth(self) -> u32 {
        self.depth
    }
}
"#;

fn fixture(root: &std::path::Path, methods: &str, exclude: &str) -> ffi_fixture::Fixture {
    let core = format!("{STRUCT}\nimpl ServerConfig {{\n{methods}\n}}\n");
    ffi_fixture::Fixture::new(root, &core, DEPENDENCIES, &format!("{ALEF_TOML}{exclude}"))
}

#[test]
fn should_reject_a_method_the_field_accessor_cannot_stand_in_for() {
    for (name, method) in [
        (
            "development",
            "pub fn development(mut self, on: bool) -> Self { self.development = on; self }",
        ),
        ("port", "pub fn port(&self) -> String { self.port.to_string() }"),
        // Only a `Copy` receiver survives being taken by value.
        ("port", "pub fn port(self) -> u16 { self.port }"),
        (
            "label",
            "pub fn label(&self) -> String { self.label.clone().unwrap_or_else(|| \"none\".into()) }",
        ),
        ("blob", "pub fn blob(&self) -> &[u8] { &self.blob }"),
        (
            "name",
            "pub fn name(&self) -> Result<String, String> { Ok(self.name.clone()) }",
        ),
    ] {
        let directory = tempfile::tempdir().expect("tempdir");
        let fixture = fixture(directory.path(), method, "");

        let error = FfiBackend
            .generate_bindings(&fixture.api, &fixture.config)
            .expect_err(method)
            .to_string();

        assert_eq!(
            error,
            format!(
                "`ServerConfig.{name}` needs the symbol `demo_server_config_{name}`, which the accessor of the field \
                 `{name}` uses. Rename the method, or add \"ServerConfig.{name}\" to `[crates.exclude] methods`."
            )
        );
    }
}

#[test]
fn should_build_when_the_accessor_is_the_method_or_the_method_is_excluded() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = fixture(
        directory.path(),
        "pub fn development() -> Self { Self { development: true, ..Self::default() } }\n\
         pub fn port(&self) -> u16 { self.port }\n\
         pub fn name(&self) -> &str { &self.name }\n\
         pub fn label(&self) -> Option<&str> { self.label.as_deref() }\n\
         pub fn tags(&self) -> &[String] { self.tags.as_deref().unwrap_or_default() }",
        "\n[crates.exclude]\nmethods = [\"ServerConfig.development\"]\n",
    );
    fixture.generate(Language::Ffi, &FfiBackend);
    let library_dir = fixture.build_ffi("ffi-method-named-like-field");

    let printed = ffi_fixture::run_c_consumer(
        &fixture,
        &library_dir,
        "sample_core_ffi",
        r#"
#include <stdio.h>
#include "demo.h"

int main(void) {
    uint64_t config = demo_server_config_from_json(
        "{\"development\": true, \"port\": 8, \"name\": \"a\", \"label\": \"b\", \"blob\": []}");
    if (config == 0) return 1;
    char *name = demo_server_config_name(config);
    char *label = demo_server_config_label(config);
    if (demo_server_config_tags(config) != 0) return 2;
    printf("%d %u %s %s\n", demo_server_config_development(config), demo_server_config_port(config), name, label);
    uint64_t limits = demo_limits_from_json("{\"depth\": 3}");
    if (limits == 0 || demo_limits_depth(limits) != 3 || demo_limits_depth(limits) != 3) return 3;
    demo_limits_free(limits);
    demo_free_string(name);
    demo_free_string(label);
    demo_server_config_free(config);
    return 0;
}
"#,
    );

    assert_eq!(printed, "1 8 a b\n");
}

/// The C ABI leaves out a static method named like a field; the accessor keeps the symbol (#1652).
#[test]
fn should_leave_a_static_method_named_like_a_field_out_of_the_c_abi() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = fixture(
        directory.path(),
        "pub fn development() -> Self { Self { development: true, ..Self::default() } }\n\
         pub fn port(value: u16) -> Self { Self { port: value, ..Self::default() } }",
        "",
    );
    fixture.generate(Language::Ffi, &FfiBackend);
    let library_dir = fixture.build_ffi("ffi-static-method-named-like-field");

    let printed = ffi_fixture::run_c_consumer(
        &fixture,
        &library_dir,
        "sample_core_ffi",
        r#"
#include <stdio.h>
#include "demo.h"

int main(void) {
    uint64_t config = demo_server_config_from_json(
        "{\"development\": true, \"port\": 8, \"name\": \"a\", \"blob\": []}");
    if (config == 0) return 1;
    printf("%d %u\n", demo_server_config_development(config), demo_server_config_port(config));
    demo_server_config_free(config);
    return 0;
}
"#,
    );

    assert_eq!(printed, "1 8\n");
}

#[test]
fn should_not_call_the_field_accessor_for_a_static_method_from_c_abi_backends() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = fixture(
        directory.path(),
        "pub fn development() -> Self { Self { development: true, ..Self::default() } }\n\
         pub fn production() -> Self { Self::default() }",
        "",
    );
    let backends: [(&dyn Backend, &str, &str); 2] = [
        (&GoBackend, "ServerConfigDevelopment", "ServerConfigProduction"),
        (
            &CsharpBackend,
            "NativeMethods.ServerConfigDevelopment(",
            "NativeMethods.ServerConfigProduction(",
        ),
    ];

    for (backend, shadowed, kept) in backends {
        let output = backend
            .generate_bindings(&fixture.api, &fixture.config)
            .expect("generation succeeds")
            .into_iter()
            .map(|file| file.content)
            .collect::<String>();

        assert!(output.contains(kept), "{kept} is missing");
        assert_eq!(output.matches(shadowed).count(), 0, "{shadowed} is generated");
    }
}

/// Generates `backend` for a fixture with `core` as its source and `extra` appended to the config.
fn generated(backend: &dyn Backend, core: &str, extra: &str) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), core, DEPENDENCIES, &format!("{ALEF_TOML}{extra}"));
    backend
        .generate_bindings(&fixture.api, &fixture.config)
        .expect("generation succeeds")
        .into_iter()
        .map(|file| file.content)
        .collect()
}

#[test]
fn should_not_call_the_omitted_symbol_from_zig_for_a_type_without_serde() {
    let core = r#"
pub struct Handle {
    pub development: bool,
}

impl Handle {
    pub fn development() -> Self { Self { development: true } }
    pub fn production() -> Self { Self { development: false } }
}
"#;

    let zig = generated(&ZigBackend, core, "");

    assert!(
        zig.contains("demo_handle_production("),
        "the other constructor is missing"
    );
    assert_eq!(zig.matches("demo_handle_development(").count(), 0);
}

#[test]
fn should_leave_the_method_out_of_csharp_when_it_excludes_the_type_of_the_field() {
    let core = r#"
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Mode {
    pub level: u32,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ServerConfig {
    pub development: Mode,
}

impl ServerConfig {
    pub fn development() -> Self { Self::default() }
    pub fn production() -> Self { Self::default() }
}
"#;

    let csharp = generated(&CsharpBackend, core, "\n[crates.csharp]\nexclude_types = [\"Mode\"]\n");

    assert!(csharp.contains("NativeMethods.ServerConfigProduction("));
    assert_eq!(csharp.matches("NativeMethods.ServerConfigDevelopment(").count(), 0);
}

/// A `serde(skip)` field of a serde type gets no accessor, so the method keeps the symbol.
#[test]
fn should_keep_a_static_method_named_like_a_field_that_has_no_accessor() {
    let core = r#"
use serde::{Deserialize, Serialize};

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct ServerConfig {
    #[serde(skip)]
    pub development: bool,
}

impl ServerConfig {
    pub fn development() -> Self { Self { development: true } }
}
"#;

    for (backend, call) in [
        (&FfiBackend as &dyn Backend, "fn demo_server_config_development("),
        (&GoBackend, "C.demo_server_config_development()"),
        (&CsharpBackend, "NativeMethods.ServerConfigDevelopment()"),
    ] {
        let output = generated(backend, core, "");

        assert!(output.contains(call), "{call} is missing");
    }
}
