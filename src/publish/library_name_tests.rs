//! Packaging reads what the scaffolded binding crates build and what the scaffolds write. ~keep

use crate::core::backend::Backend as _;
use crate::core::config::extras::Language;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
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

const PHP_CONFIGS: [&str; 3] = [
    "",
    "[crates.php]\ncargo_crate_name = \"named-php\"",
    "[crates.output]\nphp = \"crates/other-php/src/\"",
];

/// The library cargo builds from the PHP binding manifest the scaffold writes.
fn scaffolded_php_library(config: &ResolvedCrateConfig) -> String {
    let files = crate::scaffold::scaffold(&ApiSurface::default(), config, &[Language::Php]).expect("scaffold");
    let manifest = files
        .iter()
        .find(|file| file.path == std::path::Path::new("crates/demo-core-php/Cargo.toml"))
        .expect("the binding manifest");
    let manifest: toml::Value = toml::from_str(&manifest.content).expect("manifest parses");
    let name = manifest["package"]["name"].as_str().expect("package name");
    format!("lib{}.so", name.replace('-', "_"))
}

#[test]
fn php_packaging_takes_the_library_the_scaffolded_manifest_builds() {
    for extra in PHP_CONFIGS {
        let config = config(extra);
        let library = scaffolded_php_library(&config);
        let root = tempfile::tempdir().expect("tempdir");
        let release = root.path().join("target").join(TRIPLE).join("release");
        fs::create_dir_all(&release).expect("release dir");
        fs::write(release.join(&library), "built").expect("library");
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

        let packaged = package_php(&config, &target, root.path(), &output, "1.0.0", &options);

        assert!(packaged.is_ok(), "{extra:?} builds {library}: {:?}", packaged.err());
    }
}

#[test]
fn the_php_source_build_takes_the_library_the_scaffolded_manifest_builds() {
    for extra in PHP_CONFIGS {
        let config = config(extra);
        let library = scaffolded_php_library(&config);
        let files = crate::backends::php::PhpBackend
            .generate_bindings(&ApiSurface::default(), &config)
            .expect("bindings");
        let script = files
            .iter()
            .find(|file| file.path.ends_with("config.m4"))
            .expect("config.m4");

        let built = format!("crates/demo-core-php/target/release/{library}");
        assert!(
            script.content.contains(&built),
            "{extra:?} builds {built}: {}",
            script.content
        );
    }
}

#[test]
fn ruby_packaging_reads_the_gemspec_the_scaffold_writes() {
    let config = config("[crates.ruby]\ngem_name = \"my-gem\"");
    let root = tempfile::tempdir().expect("tempdir");
    let files = crate::scaffold::scaffold(&ApiSurface::default(), &config, &[Language::Ruby]).expect("scaffold");
    for file in files.iter().filter(|file| file.path.starts_with("packages/ruby")) {
        let path = root.path().join(&file.path);
        fs::create_dir_all(path.parent().expect("parent")).expect("parent dir");
        fs::write(path, &file.content).expect("scaffolded file");
    }
    let release = root.path().join("target").join(TRIPLE).join("release");
    fs::create_dir_all(&release).expect("release dir");
    fs::write(release.join("libdemo_core_rb.so"), "built").expect("library");
    let target = RustTarget::parse(TRIPLE).expect("target");

    // `gem build` may still reject the bare tree; only the gemspec lookup is under test. ~keep
    if let Err(error) = package_ruby(&config, &target, root.path(), &root.path().join("dist"), "1.0.0") {
        let error = format!("{error:#}");
        assert!(!error.contains("missing source gemspec"), "{error}");
        assert!(!error.contains("not found in"), "{error}");
    }
}
