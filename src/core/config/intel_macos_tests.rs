use super::*;
use crate::core::config::new_config::NewAlefConfig;

fn config(workspace: &str, extra: &str) -> NewAlefConfig {
    toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi"]
{workspace}

[[crates]]
name = "sample"
sources = ["src/lib.rs"]
{extra}
"#
    ))
    .expect("config should deserialize")
}

fn rejection(workspace: &str, extra: &str) -> String {
    config(workspace, extra)
        .resolve()
        .expect_err("an Intel macOS setting must be rejected")
        .to_string()
}

#[test]
fn mac_intel_enabled_is_rejected() {
    for (workspace, extra) in [
        ("[workspace.targets]\nmac_intel = true", ""),
        ("", "[crates.targets]\nmac_intel = true"),
    ] {
        let error = rejection(workspace, extra);
        assert!(error.contains("mac_intel = true"), "{error}");
        assert!(error.contains("Intel macOS (x86_64) is not supported"), "{error}");
    }
}

#[test]
fn mac_intel_disabled_still_resolves_and_is_dropped() {
    let resolved = config("[workspace.targets]\nmac_intel = false", "")
        .resolve()
        .expect("a disabled key only warns")
        .remove(0);

    assert!(resolved.targets.is_empty(), "{:?}", resolved.targets);
}

#[test]
fn settings_naming_intel_macos_are_rejected_by_name() {
    for (extra, setting) in [
        (
            "[crates.elixir]\nnif_targets = [\"x86_64-apple-darwin\"]",
            "elixir.nif_targets (`x86_64-apple-darwin`)",
        ),
        (
            "[crates.publish.languages.node]\nnpm_subpackage_platforms = [\"darwin-x64\"]",
            "publish.languages.node.npm_subpackage_platforms (`darwin-x64`)",
        ),
        (
            "[crates.publish.languages.csharp]\ncsharp_rid = \"osx-x64\"",
            "publish.languages.csharp.csharp_rid (`osx-x64`)",
        ),
        (
            "[crates.publish.languages.java]\njni_classifier = \"macos-x86_64\"",
            "publish.languages.java.jni_classifier (`macos-x86_64`)",
        ),
        (
            "[crates.e2e.call]\nfunction = \"run\"\n[crates.e2e.registry.packages.zig.platform_hashes]\n\
             x86_64-apple-darwin = \"hash\"",
            "e2e.registry.packages.zig.platform_hashes (`x86_64-apple-darwin`)",
        ),
    ] {
        let error = rejection("", extra);
        assert!(error.contains(setting), "{setting}: {error}");
    }
}

#[test]
fn component_targets_naming_intel_macos_are_rejected() {
    let mut config = config("", "");
    let component = toml::from_str(
        "name = \"ocr\"\nprovides = []\nfeatures = []\ntargets = [\"x86_64-apple-darwin\"]\n\
         bundled_on = [\"x86_64-apple-darwin\"]",
    )
    .expect("component should deserialize");
    let mut resolved = config.resolve().expect("base config resolves").remove(0);
    config.crates.clear();
    resolved.components = vec![component];

    let error = enforce(&resolved).expect_err("Intel component targets").to_string();

    assert!(error.contains("components.ocr.targets"), "{error}");
    assert!(error.contains("components.ocr.bundled_on"), "{error}");
}

#[test]
fn entries_without_effect_are_reported_but_do_not_fail() {
    let resolved = config(
        "",
        r#"
[crates.node]
exclude_platforms = ["darwin-x64"]

[[crates.ffi.target_dep_overrides]]
cfg = 'all(target_os = "macos", target_arch = "x86_64")'
features = ["portable"]

[[crates.python.target_dep_overrides]]
cfg = 'not(all(target_os = "macos", target_arch = "x86_64"))'
features = ["portable"]
"#,
    )
    .resolve()
    .expect("entries without effect only warn")
    .remove(0);

    let found = ineffective_settings(&resolved);

    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("node.exclude_platforms"), "{found:?}");
    assert!(found[1].contains("ffi.target_dep_overrides"), "{found:?}");
}
