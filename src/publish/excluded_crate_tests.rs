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

fn elixir_config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.output]
elixir = "packages/elixir/native/demo_nif/src/"
"#,
    )
    .expect("config parses");
    config.resolve().expect("config resolves").remove(0)
}

#[cfg(unix)]
#[test]
fn elixir_publish_build_compiles_the_excluded_nif_crate() {
    let _cargo = RealCargoGuard::acquire();
    let _target_dir = ClearedCargoTargetDirGuard::clear();
    let root = tempfile::tempdir().expect("tempdir");
    let crate_dir = "packages/elixir/native/demo_nif";
    write(
        &root.path().join("Cargo.toml"),
        &format!("[workspace]\nresolver = \"2\"\nmembers = [\"member\"]\nexclude = [\"{crate_dir}\"]\n"),
    );
    for (dir, name) in [("member", "member"), (crate_dir, "demo_nif")] {
        write(
            &root.path().join(dir).join("Cargo.toml"),
            &format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        );
        write(&root.path().join(dir).join("src/lib.rs"), "");
    }

    let command = super::build_command_for_lang(Language::Elixir, &elixir_config(), None, false);
    let output = std::process::Command::new("sh")
        .args(["-c", &command])
        .current_dir(root.path())
        .output()
        .expect("run build command");

    assert!(
        output.status.success(),
        "`{command}`: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        root.path()
            .join(crate_dir)
            .join("target/release/libdemo_nif.rlib")
            .is_file(),
        "`{command}` did not build the NIF crate"
    );
}

#[test]
fn elixir_packaging_reads_the_excluded_crates_own_target_directory() {
    let _cargo = RealCargoGuard::acquire();
    let _target_dir = ClearedCargoTargetDirGuard::clear();
    let root = tempfile::tempdir().expect("tempdir");
    excluded_build(root.path(), "packages/elixir/native/demo_nif", "libdemo_nif.so");
    let target = RustTarget::parse(TRIPLE).expect("target");
    let output = root.path().join("dist");
    fs::create_dir_all(&output).expect("create dist");

    let artifacts =
        crate::publish::package::elixir::package_elixir(&elixir_config(), &target, root.path(), &output, "1.0.0")
            .expect("the built library is found");

    assert!(!artifacts.is_empty());
}

/// With no `[crates.output] elixir`, packaging and checksums look for the library the scaffolded
/// NIF crate builds (alef #1525). ~keep
#[test]
fn elixir_packaging_without_explicit_output_finds_the_scaffolded_library() {
    let _cargo = RealCargoGuard::acquire();
    let _target_dir = ClearedCargoTargetDirGuard::clear();
    let root = tempfile::tempdir().expect("tempdir");
    excluded_build(root.path(), "packages/elixir/native/my_lib_nif", "libmy_lib_nif.so");
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]
"#,
    )
    .expect("config parses");
    let mut config = config.resolve().expect("config resolves").remove(0);
    // Keeps the checksum file, which is written under the package directory, in the tempdir. ~keep
    config
        .elixir
        .get_or_insert_with(|| toml::from_str("").expect("empty ElixirConfig"))
        .scaffold_output = Some(root.path().join("packages/elixir"));
    let target = RustTarget::parse(TRIPLE).expect("target");
    let output = root.path().join("dist");
    fs::create_dir_all(&output).expect("create dist");

    let artifacts = crate::publish::package::elixir::package_elixir(&config, &target, root.path(), &output, "1.0.0")
        .expect("the built library is found");
    let checksums = crate::publish::package::elixir::write_elixir_checksums(&config, &output)
        .expect("the packaged artifacts are checksummed");

    let content = fs::read_to_string(checksums).expect("checksum file");
    assert!(!artifacts.is_empty());
    for artifact in artifacts {
        assert!(
            artifact.name.starts_with("libmy_lib_nif-v1.0.0-nif-"),
            "{}",
            artifact.name
        );
        assert!(content.contains(&artifact.name), "{content}");
    }
}
