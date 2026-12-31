//! A binding crate the consumer workspace excludes builds into its own `target/`. ~keep

use crate::core::config::extras::Language;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::publish::package::BuildProfile;
use crate::publish::package::php::{DebugMode, PiePackageOptions, TsMode, package_php};
use crate::publish::platform::RustTarget;
use crate::test_support::{ClearedCargoTargetDirGuard, RealCargoGuard};
use std::fs;
use std::path::Path;

const TRIPLE: &str = "x86_64-unknown-linux-gnu";

fn config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi", "go", "php", "ruby", "r"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.output]
php = "crates/demo-php/src/"
"#,
    )
    .expect("config parses");
    config.resolve().expect("config resolves").remove(0)
}

fn write(path: &Path, content: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    fs::write(path, content).expect("write");
}

/// A workspace that excludes `crate_dir`, with `library` built in that crate's own `target/`.
fn excluded_build(root: &Path, crate_dir: &str, library: &str) {
    write(
        &root.join("Cargo.toml"),
        &format!("[workspace]\nmembers = []\nexclude = [\"{crate_dir}\"]\n"),
    );
    let krate = root.join(crate_dir);
    write(
        &krate.join("Cargo.toml"),
        "[package]\nname = \"binding\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    );
    write(&krate.join("src/lib.rs"), "");
    write(
        &krate.join("target").join(TRIPLE).join("release").join(library),
        "built",
    );
}

#[test]
fn ffi_staging_reads_the_excluded_crates_own_target_directory() {
    let _cargo = RealCargoGuard::acquire();
    let _target_dir = ClearedCargoTargetDirGuard::clear();
    let root = tempfile::tempdir().expect("tempdir");
    excluded_build(root.path(), "crates/demo-ffi", "libdemo_ffi.so");
    let target = RustTarget::parse(TRIPLE).expect("target");

    let staged =
        crate::publish::ffi_stage::stage_ffi(&config(), Language::Go, &target, root.path(), BuildProfile::Release)
            .expect("the built library is found");

    assert_eq!(fs::read_to_string(staged).expect("staged"), "built");
}

#[test]
fn php_packaging_reads_the_excluded_crates_own_target_directory() {
    let _cargo = RealCargoGuard::acquire();
    let _target_dir = ClearedCargoTargetDirGuard::clear();
    let root = tempfile::tempdir().expect("tempdir");
    excluded_build(root.path(), "crates/demo-php", "libdemo_php.so");
    let target = RustTarget::parse(TRIPLE).expect("target");
    let options = PiePackageOptions {
        php_version: "8.4",
        ts_mode: TsMode::Nts,
        debug_mode: DebugMode::NoDebug,
        libc_override: None,
        windows_compiler: None,
    };
    let output = root.path().join("dist");
    fs::create_dir_all(&output).expect("output");

    package_php(&config(), &target, root.path(), &output, "1.0.0", &options).expect("the built library is found");
}

#[test]
fn publish_builds_name_the_binding_manifest() {
    let config = config();
    for (language, manifest) in [
        (Language::Ffi, "crates/demo-ffi"),
        (Language::Go, "crates/demo-ffi"),
        (Language::Php, "crates/demo-php"),
        (Language::Ruby, "packages/ruby/ext/demo_rb/native"),
        (Language::R, "packages/r/src/rust"),
    ] {
        let command = super::build_command_for_lang(language, &config, None, false);
        assert_eq!(
            command,
            format!("cargo build --release --manifest-path '{manifest}/Cargo.toml'"),
            "{language}"
        );
    }
    let static_libs = super::ffi_static_libs_command(&config, None, false);
    assert!(
        static_libs.contains("--lib --manifest-path 'crates/demo-ffi/Cargo.toml' "),
        "{static_libs}"
    );
}
