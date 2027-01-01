use super::*;
use crate::core::config::{
    Language, NewAlefConfig, PythonConfig, ResolvedCrateConfig, ScaffoldCargoTargets, ScaffoldConfig,
};
use std::path::{Path, PathBuf};

fn test_config() -> ResolvedCrateConfig {
    test_config_from_toml("")
}

fn test_config_from_toml(extra_crate_config: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["python", "node"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.scaffold]
description = "Test library"
license = "MIT"
repository = "https://github.com/test/my-lib"
authors = ["Alice"]
keywords = ["test"]
{extra_crate_config}
"#,
    ))
    .expect("valid toml");
    cfg.resolve().expect("resolve ok").remove(0)
}

fn minimal_config_from_toml(extra_crate_config: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["python", "node"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]
{extra_crate_config}
"#,
    ))
    .expect("valid toml");
    cfg.resolve().expect("resolve ok").remove(0)
}

fn test_api() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        crate_name: "my-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
        unresolved_modules: Vec::new(),
    }
}

#[test]
fn binding_excluded_type_does_not_add_a_scaffold_dependency_feature() {
    let config = test_config();
    let api = ApiSurface {
        crate_name: config.name.clone(),
        version: "0.1.0".to_string(),
        types: vec![crate::core::ir::TypeDef {
            name: "RustOnlyOptions".to_string(),
            rust_path: "my_lib::RustOnlyOptions".to_string(),
            cfg: Some(r#"feature = "rust-only""#.to_string()),
            binding_excluded: true,
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = scaffold(&api, &config, &[Language::Python]).expect("Python scaffold");
    let cargo_toml = files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with("-py/Cargo.toml"))
        .expect("Python Cargo.toml");
    assert!(
        !cargo_toml.content.contains("rust-only"),
        "Rust-only type must not add binding dependency features: {}",
        cargo_toml.content
    );
}

/// Filter out project-level scaffold files (like poly.toml)
/// to isolate language-specific scaffold tests.
fn language_files(files: &[GeneratedFile]) -> Vec<&GeneratedFile> {
    files
        .iter()
        .filter(|f| {
            // `.ends_with("/LICENSE")`/`.ends_with(".cargo/config.toml")` below are
            // forward-slash-shaped suffix checks, so `f.path` must be rendered portably rather
            // than with `to_string_lossy()`'s host separator -- see
            // `crate::test_support::portable_path_string`'s doc (alef task #527). ~keep
            let p = crate::test_support::portable_path_string(&f.path);
            p != "poly.toml"
                && p != "rustfmt.toml"
                && !p.ends_with("rust-toolchain.toml")
                && !p.ends_with(".cargo/config.toml")
                // Extension-crate build scripts are covered by `tests::extension_build_rs`. ~keep
                && !p.ends_with("/build.rs")
                && p != ".gitattributes"
                && p != ".clang-format"
                // LICENSE files are synced from the workspace root; the consolidated
                // single-crate layout runs tests from the repo root which has a LICENSE
                // file, causing scaffold_license_files() to emit per-package LICENSE
                && !p.ends_with("/LICENSE")
                && p != "LICENSE"
        })
        .collect()
}

mod cargo_config;
mod cargo_table_order;
mod components_only;
mod core_deps;
mod dependency_key_order;
mod extension_build_rs;
mod extra_deps;
mod ffi_core_dep_features;
mod ffi_go_java_ruby;
mod general;
mod java_checkstyle;
mod java_pom_compiler;
mod language_elixir;
mod language_php_dart;
mod language_swift_kotlin_gleam_zig;
mod licenses;
mod marker_stamping;
mod npm_manifest_format;
mod package_filters;
mod poly;
mod poly_migrations;
mod poly_schema_exclude;
mod poly_v2;
mod poly_v2_migration;
mod publish_metadata;
mod python_node;
mod r_rust_msrv;
mod repair;
mod unstamped_cache_miss;
mod workspace_inheritance;
mod wrapper_default_features;
