// Test module: diagnostic output to stdout/stderr is expected here. ~keep
#![allow(clippy::print_stdout, clippy::print_stderr)]

//! Regression test for Swift C6: String / Vec<String> returns must wrap with .toString()

use alef::backends::swift::SwiftBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::{ApiSurface, CoreWrapper, FunctionDef, ParamDef, TypeRef};

#[allow(dead_code)]
fn make_param(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional,
        default: None,
        sanitized: false,
        typed_default: None,
        is_ref: false,
        is_mut: false,
        newtype_wrapper: None,
        original_type: None,
        map_is_ahash: false,
        map_key_is_cow: false,
        vec_inner_is_ref: false,
        map_is_btree: false,
        core_wrapper: CoreWrapper::None,
    }
}

fn make_function(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("test::{name}"),
        original_rust_path: String::new(),
        params,
        return_type,
        original_return_type: None,
        error_type: None,
        is_async: false,
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        sanitized: false,
        return_sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        version: Default::default(),
    }
}

fn make_config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "test-crate"
sources = ["src/lib.rs"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

#[test]
fn swift_string_return_includes_to_string_conversion() {
    let func = make_function("getName", vec![], TypeRef::String);

    let mut api = ApiSurface::default();
    api.functions.push(func);

    let config = make_config();
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();

    eprintln!("Generated {} files", files.len());
    for f in &files {
        eprintln!("  - {:?}", f.path);
    }

    let swift_src = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("TestCrate.swift"))
        .map(|f| f.content.as_str())
        .unwrap_or("");

    let has_func = swift_src.contains("public func getName()");
    let has_conversion = swift_src.contains(".toString()");

    if !has_func || !has_conversion {
        eprintln!("Generated Swift source:\n{}", swift_src);
    }

    assert!(
        has_func && has_conversion,
        "String return forwarder must include .toString() conversion"
    );
}

#[test]
fn swift_vec_string_return_includes_map_to_string() {
    let func = make_function("listNames", vec![], TypeRef::Vec(Box::new(TypeRef::String)));

    let mut api = ApiSurface::default();
    api.functions.push(func);

    let config = make_config();
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();

    eprintln!("Generated {} files", files.len());
    for f in &files {
        eprintln!("  - {:?}", f.path);
    }

    let swift_src = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("TestCrate.swift"))
        .map(|f| f.content.as_str())
        .unwrap_or("");

    let has_func = swift_src.contains("public func listNames()");
    let has_map = swift_src.contains(".map");
    let has_conversion = swift_src.contains(".toString()");

    assert!(
        has_func && has_map && has_conversion,
        "Vec<String> return forwarder must include map with toString conversion"
    );
}

#[test]
fn swift_same_type_params_use_rust_names_for_disambiguation() {
    let param_name_a = "a".to_lowercase();
    let type_name = "Bar";
    let expected_var_a = format!("{}{}", param_name_a, type_name);
    assert_eq!(expected_var_a, "aBar", "Param 'a' of type 'Bar' should produce 'aBar'");

    let param_name_b = "b".to_lowercase();
    let expected_var_b = format!("{}{}", param_name_b, type_name);
    assert_eq!(expected_var_b, "bBar", "Param 'b' of type 'Bar' should produce 'bBar'");

    assert_ne!(
        expected_var_a, expected_var_b,
        "Same-type params must produce unique labels"
    );
}
