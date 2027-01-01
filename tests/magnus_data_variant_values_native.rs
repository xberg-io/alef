//! #1482: the `Data` variant objects of a tagged enum can be passed back to native code.
//! Extracts a real core crate, builds the generated Magnus extension and drives it from Ruby.

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "support/managed_tool.rs"]
mod managed_tool;

const CORE: &str = include_str!("magnus_data_variant_values/core.rs");
const PROBE: &str = include_str!("magnus_data_variant_values/probe.rb");

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

#[test]
#[ignore = "requires Cargo magnus dependencies, Ruby headers and sorbet-runtime"]
fn should_pass_tagged_enum_variant_objects_back_to_native_code() {
    let ruby = managed_tool::executable("ruby");
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("crates/sample/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample/Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"ruby\"]\n\
         [[crates]]\nname = \"sample\"\nsources = [\"crates/sample/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Ruby]).expect("scaffolds");
    let bindings = MagnusBackend.generate_bindings(&api, &config).expect("generates");
    let public_api = MagnusBackend
        .generate_public_api(&api, &config)
        .expect("generates the API");
    let mut manifests = Vec::new();
    let mut classes = None;
    for file in scaffold.into_iter().chain(bindings).chain(public_api) {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("Cargo.toml") && file.content.contains("[lib]") {
            manifests.push(path);
        } else if file.content.contains("Data.define") && path.extension().is_some_and(|ext| ext == "rb") {
            classes = Some(path);
        }
    }
    assert_eq!(manifests.len(), 1, "{manifests:?}");
    let manifest = manifests.remove(0);
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    if !content.contains("\n[workspace]") {
        write(&manifest, &format!("{content}\n[workspace]\n"));
    }
    let target = std::env::var_os("ALEF_VARIANT_VALUES_TARGET_DIR").map_or_else(|| root.join("target"), PathBuf::from);
    let output = Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .current_dir(manifest.parent().expect("crate directory"))
        .env("RUBY", &ruby)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("spawns cargo");
    assert!(
        output.status.success(),
        "Ruby binding does not build:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let script = root.join("probe.rb");
    write(&script, PROBE);
    let output = Command::new(&ruby)
        .arg(&script)
        .arg(target.join("debug"))
        .arg(classes.expect("generated variant classes"))
        .output()
        .expect("runs Ruby");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(stdout.trim(), "PASS");
}
