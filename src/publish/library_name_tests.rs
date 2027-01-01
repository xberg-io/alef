//! Packaging looks for the library the scaffolded binding crate builds. ~keep

use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::publish::package::php::{DebugMode, PiePackageOptions, TsMode, package_php};
use crate::publish::package::ruby::package_ruby;
use crate::publish::platform::RustTarget;
use std::fs;

const TRIPLE: &str = "x86_64-unknown-linux-gnu";

/// A package whose core crate directory is not its name, so the two cannot be mixed up.
fn config(extra: &str) -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["php", "ruby"]

[[crates]]
name = "demo"
sources = ["crates/demo-core/src/lib.rs"]
{extra}
"#
    ))
    .expect("config parses");
    config.resolve().expect("config resolves").remove(0)
}

/// Package the PHP extension from a tree holding only `library`.
fn package_php_from(config: &ResolvedCrateConfig, library: &str) {
    let root = tempfile::tempdir().expect("tempdir");
    let release = root.path().join("target").join(TRIPLE).join("release");
    fs::create_dir_all(&release).expect("release dir");
    fs::write(release.join(library), "built").expect("library");
    let output = root.path().join("dist");
    fs::create_dir_all(&output).expect("output");
    let target = RustTarget::parse(TRIPLE).expect("target");
    let options = PiePackageOptions {
        php_version: "8.4",
        ts_mode: TsMode::Nts,
        debug_mode: DebugMode::NoDebug,
        libc_override: None,
        windows_compiler: None,
    };

    package_php(config, &target, root.path(), &output, "1.0.0", &options).expect("the built library is found");
}

#[test]
fn php_packaging_looks_for_the_scaffolded_crates_library() {
    package_php_from(&config(""), "libdemo_core_php.so");
}

#[test]
fn php_packaging_follows_a_configured_crate_directory_and_crate_name() {
    let output = "[crates.output]\nphp = \"crates/other-php/src/\"";
    package_php_from(&config(output), "libother_php.so");
    let named = "[crates.php]\ncargo_crate_name = \"named-php\"";
    package_php_from(&config(named), "libnamed_php.so");
}

/// The package has no gemspec, so packaging stops right after it has copied the library.
#[test]
fn ruby_packaging_takes_the_scaffolded_extensions_library() {
    let root = tempfile::tempdir().expect("tempdir");
    let release = root.path().join("target").join(TRIPLE).join("release");
    fs::create_dir_all(&release).expect("release dir");
    fs::write(release.join("libdemo_core_rb.so"), "built").expect("library");
    fs::create_dir_all(root.path().join("packages/ruby")).expect("package dir");
    let target = RustTarget::parse(TRIPLE).expect("target");

    let error = package_ruby(&config(""), &target, root.path(), &root.path().join("dist"), "1.0.0")
        .expect_err("there is no gemspec")
        .to_string();

    assert!(error.contains("missing source gemspec"), "{error}");
    let copied: Vec<_> = fs::read_dir(root.path().join("packages/ruby/lib/demo_core_rb"))
        .expect("the extension directory")
        .map(|abi| abi.expect("entry").path().join("demo_core_rb.so"))
        .collect();
    assert_eq!(copied.len(), 1);
    assert!(copied[0].is_file(), "{copied:?}");
}
