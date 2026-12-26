//! `[crates.scaffold] publish = false` reaches every binding crate manifest alef writes.

use std::collections::BTreeMap;

use alef::backends::{dart::DartBackend, swift::SwiftBackend, wasm::WasmBackend};
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::NewAlefConfig;
use alef::{ApiSurface, Language, ResolvedCrateConfig};

const LANGUAGES: [Language; 12] = [
    Language::Ffi,
    Language::Jni,
    Language::Node,
    Language::Php,
    Language::Python,
    Language::Wasm,
    Language::Ruby,
    Language::Elixir,
    Language::R,
    Language::Dart,
    Language::Swift,
    Language::Java,
];

fn config(scaffold_keys: &str) -> ResolvedCrateConfig {
    let source = format!(
        r#"
[workspace]
languages = ["ffi", "jni", "node", "php", "python", "wasm", "ruby", "elixir", "r", "dart", "swift", "java", "kotlin_android"]

[[crates]]
name = "demo-lib"
sources = ["src/lib.rs"]

[crates.kotlin_android]
package = "dev.sample.demo"
namespace = "dev.sample.demo"

[crates.scaffold]
description = "Demo"
repository = "https://github.com/example/demo"
license = "MIT"
authors = ["Demo <demo@example.com>"]
{scaffold_keys}
"#
    );
    let parsed: NewAlefConfig = toml::from_str(&source).expect("config parses");
    parsed.resolve().expect("config resolves").remove(0)
}

/// The `[package] publish` value of every binding manifest, keyed by manifest path.
fn publish_keys(config: &ResolvedCrateConfig) -> BTreeMap<String, Option<bool>> {
    let api = ApiSurface {
        crate_name: "demo-lib".to_string(),
        version: "1.0.0".to_string(),
        ..Default::default()
    };
    let mut files: Vec<GeneratedFile> = alef::scaffold::scaffold(&api, config, &LANGUAGES).expect("scaffold succeeds");
    for backend in [&DartBackend as &dyn Backend, &SwiftBackend, &WasmBackend] {
        files.extend(backend.generate_bindings(&api, config).expect("generation succeeds"));
    }
    files
        .iter()
        .filter(|file| file.path.ends_with("Cargo.toml"))
        .filter_map(|file| {
            let manifest: toml::Table = toml::from_str(&file.content)
                .unwrap_or_else(|error| panic!("{}: {error}\n{}", file.path.display(), file.content));
            let package = manifest.get("package")?;
            let publish = package.get("publish").and_then(toml::Value::as_bool);
            Some((file.path.to_string_lossy().replace('\\', "/"), publish))
        })
        .collect()
}

#[test]
fn every_binding_manifest_refuses_cargo_publish_when_asked() {
    let manifests = publish_keys(&config("publish = false"));

    for fragment in [
        "-ffi/",
        "-jni/",
        "-node/",
        "-php/",
        "-py/",
        "-wasm/",
        "packages/ruby/",
        "packages/elixir/",
        "packages/r/",
        "packages/dart/",
        "packages/swift/",
    ] {
        assert!(
            manifests.keys().any(|path| path.contains(fragment)),
            "no manifest matching {fragment} was generated: {manifests:?}"
        );
    }
    let publishable: Vec<_> = manifests.iter().filter(|(_, value)| **value != Some(false)).collect();
    assert!(
        publishable.is_empty(),
        "manifests without `publish = false`: {publishable:?}"
    );
}

#[test]
fn binding_manifests_carry_no_publish_key_by_default() {
    let manifests = publish_keys(&config(""));

    assert!(manifests.len() >= 11, "{manifests:?}");
    assert!(manifests.values().all(Option::is_none), "{manifests:?}");
}
