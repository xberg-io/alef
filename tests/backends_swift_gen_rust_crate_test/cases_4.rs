use super::*;

/// Test 3: Multi-line features format must produce valid, parseable TOML.
#[test]
fn cargo_toml_multi_line_features_is_valid_toml() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "sample-language-pack".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "sample-language-pack"
sources = ["src/lib.rs"]

[crates.swift]
features = ["serde", "config", "download"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    let _parsed: toml::Value =
        toml::from_str(&cargo.content).expect("Generated Cargo.toml must be valid TOML after multi-line features");

    assert!(
        cargo
            .content
            .contains("features = [\n    \"config\",\n    \"download\",\n    \"serde\",\n]"),
        "Multi-line features must be formatted correctly; got:\n{}",
        cargo.content
    );
}

/// Test that a function with Vec<TaggedEnum> parameter generates correct shim.
/// Tagged enums must be JSON-deserialized at the shim boundary, not treated
/// as struct wrappers with `.0` access.
#[test]
fn function_with_vec_tagged_enum_param_uses_json_deserial() {
    let tagged_enum = make_tagged_enum(
        "PageAction",
        vec![("Click", vec!["selector"]), ("TypeText", vec!["selector", "text"])],
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "interact".into(),
            rust_path: "demo::interact".into(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "actions".into(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("PageAction".to_string()))),
                optional: false,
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
                core_wrapper: alef::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: String::new(),
            cfg: None,
            sanitized: false,
            return_sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        enums: vec![tagged_enum],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("fn interact(actions: Vec<String>)"),
        "extern block must declare actions: Vec<String> for tagged enum; got:\n{}",
        lib.content
    );

    assert!(
        lib.content.contains("pub fn interact(actions: Vec<String>)"),
        "shim impl must take Vec<String>, not Vec<PageAction>; got:\n{}",
        lib.content
    );

    assert!(
        lib.content.contains("::serde_json::from_str::<demo::PageAction>"),
        "shim impl must JSON-deserialize each Vec<String> element; got:\n{}",
        lib.content
    );

    assert!(
        !lib.content.contains("actions.into_iter().map(|w| w.0)"),
        "shim impl must not use .0 unwrapping for tagged enum; got:\n{}",
        lib.content
    );
}

/// A serde-bearing struct used to route primitive getters through `serde_json::Value`. That
/// round-trip allocated per read and turned a NaN or infinite float into `null`, which
/// `unwrap_or_default()` then reported as 0. The bridge type of a primitive is the core primitive
/// itself, so the getters must read it directly. ~keep
#[test]
fn serde_struct_primitive_and_vec_primitive_getters_avoid_the_json_round_trip() {
    let mut ty = make_type(
        "Embedding",
        vec![
            make_field("score", TypeRef::Primitive(PrimitiveType::F64)),
            make_field("data", TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F32)))),
            make_field("dim", TypeRef::Primitive(PrimitiveType::Usize)),
        ],
    );
    ty.has_serde = true;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![ty],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("pub fn score(&self) -> f64 {\n        self.0.score\n    }"),
        "a primitive getter must read the field directly, got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("pub fn dim(&self) -> usize {\n        self.0.dim\n    }"),
        "a usize getter must read the field directly, got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("pub fn data(&self) -> Vec<f32> {\n        self.0.data.clone()\n    }"),
        "a Vec<primitive> getter must clone the vector, got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("serde_json::to_value(&self.0.score)")
            && !lib.content.contains("serde_json::to_value(&self.0.data)")
            && !lib.content.contains("serde_json::to_value(&self.0.dim)"),
        "primitive getters must not go through serde_json, got:\n{}",
        lib.content
    );
}
