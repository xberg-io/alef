//! The native half of the Java and C# cancellation tests: one async core crate and the cdylib
//! alef generates over it.

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("../fixtures/ffi_cancel/core.rs.txt");

pub(crate) fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
    std::fs::write(path, content).expect("fixture file");
}

pub(crate) fn run(command: &mut Command) -> String {
    let output = command.output().expect("spawns");
    assert!(
        output.status.success(),
        "{command:?}: {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

/// Write the core crate, with `extra` appended to its source, under `root` and return its extracted
/// surface and configuration.
#[allow(dead_code)] // Each test binary uses one of the two entry points.
pub(crate) fn prepare(root: &Path, extra: &str) -> (ApiSurface, ResolvedCrateConfig) {
    prepare_with(root, extra, "")
}

/// [`prepare`] with more configuration for the one crate.
pub(crate) fn prepare_with(root: &Path, extra: &str, extra_config: &str) -> (ApiSurface, ResolvedCrateConfig) {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(
        &source,
        &format!("#[allow(unused_imports)]\nuse std::path::PathBuf;\n{CORE}{extra}"),
    );
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\nthiserror = \"2\"\ntokio = { version = \"1\", features = [\"time\"] }\n\
         [lints.rust]\nunexpected_cfgs = { level = \"warn\", check-cfg = ['cfg(alef)'] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let base = r#"
[workspace]
languages = ["ffi", "java", "csharp", "kotlin"]

[workspace.package_metadata]
license = "MIT"

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.ffi]
prefix = "sample"

[crates.ffi.capsule_types.Grammar]
into_raw_type = "sample_core::RawGrammar"
c_return_type = "SAMPLERawGrammar"

[crates.java]
package = "sample"

[crates.java.capsule_types.Grammar]
host_type = "java.lang.foreign.MemorySegment"
construct_expr = "{ptr}"
pointer_ownership = "borrowed_static"
host_destructor = "none"
abi_compatible = true

[crates.csharp]
namespace = "Sample"

[crates.csharp.capsule_types.Grammar]
host_type = "IntPtr"
construct_expr = "{ptr}"
pointer_ownership = "borrowed_static"
host_destructor = "none"
abi_compatible = true

[crates.kotlin]
target = "native"
"#;
    let raw: NewAlefConfig = toml::from_str(&format!("{base}{extra_config}")).expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    (api, config)
}

/// Generate the FFI crate, build it and return the cdylib.
pub(crate) fn build_library(root: &Path, api: &ApiSurface, config: &ResolvedCrateConfig) -> PathBuf {
    let scaffold = alef::scaffold::scaffold(api, config, &[Language::Ffi]).expect("scaffolds");
    let bindings = FfiBackend.generate_bindings(api, config).expect("generates");
    for file in scaffold.into_iter().chain(bindings) {
        write(&root.join(&file.path), &file.content);
    }
    let crate_dir = root.join("crates/sample-core-ffi");
    let manifest = crate_dir.join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("FFI manifest");
    write(&manifest, &format!("{content}\n[workspace]\n"));
    let target = crate_dir.join("target");
    run(Command::new("cargo")
        .arg("build")
        .current_dir(&crate_dir)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        // Writes `include/sample.h` for the hosts that compile against the header.
        .env("ALEF_EXPORT_GENERATED_HEADERS", "1"));
    target.join("debug").join(format!(
        "{}sample_core_ffi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    ))
}
