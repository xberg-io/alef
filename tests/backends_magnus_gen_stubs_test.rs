// ! Tests for Ruby type stub (.rbs) generation via Magnus backend. !
//! These tests verify that the `generate_type_stubs` method correctly generates
//! RBS (Ruby Type Signatures) type stubs from API surfaces. The stubs define Ruby
// ! class and method signatures for use with the built native extension. !
// ! Test coverage: ! - Basic stub generation with types, functions, and enums
//! - Ruby type mapping (Integer, String, Float, Array, Hash, Optional, etc.)
//! - Enum variant generation
//! - Opaque type stubs (methods only, no fields)
//! - Type stubs with both fields and methods
//! - Module naming conventions (crate_name -> module name)
//! - Graceful handling when stubs config is not enabled

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::ResolvedCrateConfig;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::*;

fn resolved_one(toml: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml).unwrap();
    cfg.resolve().unwrap().remove(0)
}

/// Helper to create a FieldDef with all defaults.
fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: CoreWrapper::None,
        vec_inner_core_wrapper: CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        ..Default::default()
    }
}

/// Helper to create a basic ResolvedCrateConfig with Ruby and stubs enabled.
fn make_config_with_stubs() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"

[crates.ruby.stubs]
output = "packages/ruby/sig/"
"#,
    )
}

/// Helper to create a ResolvedCrateConfig with Ruby, stubs, and emit_docstrings enabled.
fn make_config_with_stubs_and_docs() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"

[crates.ruby.stubs]
output = "packages/ruby/sig/"
emit_docstrings = true
"#,
    )
}

fn tagged_enum_stub(fields: Vec<FieldDef>) -> String {
    let api = ApiSurface {
        crate_name: "test_lib".into(),
        enums: vec![EnumDef {
            name: "Event".into(),
            rust_path: "test_lib::Event".into(),
            serde_tag: Some("kind".into()),
            variants: vec![EnumVariant {
                name: "Ready".into(),
                fields,
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![FunctionDef {
            name: "event".into(),
            return_type: TypeRef::Named("Event".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    MagnusBackend
        .generate_type_stubs(&api, &make_config_with_stubs())
        .unwrap()
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap()
        .content
}

#[path = "backends_magnus_gen_stubs/trait_bridge.rs"]
mod trait_bridge;

#[path = "backends_magnus_gen_stubs_test/cases_1.rs"]
mod cases_1;

#[path = "backends_magnus_gen_stubs_test/cases_2.rs"]
mod cases_2;
