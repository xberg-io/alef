//! Generate a Swift package over map, enum and list parameters and returns, and `swift build` it.
//!
//! Only `swiftc` sees a facade that disagrees with the swift-bridge signatures, so this test builds
//! the whole package: the Rust crate, the materialized bridge sources and the facade.

use std::path::Path;
use std::process::Command;

const CORE: &str = include_str!("fixtures/swift_facade/core.rs");

const CORE_MANIFEST: &str = r#"[package]
name = "toolkit"
version = "0.1.0"
edition = "2024"
license = "MIT"

[dependencies]
serde = { version = "1", features = ["derive"] }
serde_json = "1"

[workspace]
members = ["packages/swift/rust", "crates/toolkit-ffi"]
"#;

/// The generated Swift crate links the C crate and calls only its version probe.
const FFI_MANIFEST: &str = "[package]\nname = \"toolkit-ffi\"\nversion = \"0.1.0\"\nedition = \"2024\"\n";

const FFI_SOURCE: &str = r#"
/// # Safety
/// Stub.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn toolkit_version() -> *const std::ffi::c_char {
    static VERSION: &[u8] = b"0.1.0\0";
    VERSION.as_ptr().cast::<std::ffi::c_char>()
}
"#;

const CONFIGURATION: &str = r#"
[workspace]
alef_version = "__ALEF_VERSION__"
languages = ["swift"]

[[crates]]
name = "toolkit"
sources = ["src/lib.rs"]
version_from = "Cargo.toml"

[crates.generate]
public_api = true

[crates.swift.client_constructor_body]
Session = "Ok::<Session, String>(Session(toolkit::Session::default()))"
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn run(program: &str, args: &[&str], cwd: &Path) {
    let output = Command::new(program)
        .args(args)
        .current_dir(cwd)
        .env_remove("CARGO_TARGET_DIR")
        .env("RUSTC_WRAPPER", "")
        .output()
        .unwrap_or_else(|error| panic!("running `{program}`: {error}"));
    assert!(
        output.status.success(),
        "`{program} {}`:\n{}\n{}",
        args.join(" "),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
#[ignore = "requires Cargo swift-bridge dependencies and a Swift toolchain (ALEF_SWIFT overrides `swift`)"]
fn the_generated_swift_package_builds() {
    let workspace = tempfile::tempdir().expect("tempdir");
    let root = workspace.path().canonicalize().expect("canonical root");
    write(&root.join("src/lib.rs"), CORE);
    write(&root.join("Cargo.toml"), CORE_MANIFEST);
    write(&root.join("LICENSE"), "MIT\n");
    write(&root.join("crates/toolkit-ffi/Cargo.toml"), FFI_MANIFEST);
    write(&root.join("crates/toolkit-ffi/src/lib.rs"), FFI_SOURCE);
    write(
        &root.join("alef.toml"),
        &CONFIGURATION.replace("__ALEF_VERSION__", env!("CARGO_PKG_VERSION")),
    );

    let alef = env!("CARGO_BIN_EXE_alef");
    run(alef, &["all"], &root);
    run(
        "cargo",
        &["build", "--quiet", "-p", "toolkit-swift", "-p", "toolkit-ffi"],
        &root,
    );
    // The bridge sources are copied from the Cargo build output.
    run(alef, &["generate"], &root);
    let swift = std::env::var("ALEF_SWIFT").unwrap_or_else(|_| "swift".to_string());
    run(&swift, &["build"], &root.join("packages/swift"));
}
