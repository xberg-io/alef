use alef::backends::swift::gen_rust_crate;
use alef::core::config::{ResolvedCrateConfig, TraitBridgeConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, EnumDef, EnumVariant, FieldDef, FunctionDef, MethodDef, ParamDef, PrimitiveType,
    ReceiverKind, TypeDef, TypeRef,
};
use alef::core::template_versions;

fn make_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional: false,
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

fn make_param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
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
    }
}

fn make_type(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        fields,
        methods: vec![],
        is_opaque: false,
        is_clone: true,

        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

fn make_enum(name: &str, variants: Vec<&str>) -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        variants: variants
            .into_iter()
            .map(|v| EnumVariant {
                serde_untagged: false,
                name: v.to_string(),
                fields: vec![],
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            })
            .collect(),
        methods: vec![],
        doc: String::new(),
        cfg: None,
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,

        is_copy: false,
        has_serde: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    }
}

fn make_config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

#[test]
fn cargo_toml_contains_swift_bridge_version() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
        version: "1.2.3".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    let expected_bridge = template_versions::cargo::SWIFT_BRIDGE;
    let expected_build = template_versions::cargo::SWIFT_BRIDGE_BUILD;

    assert!(
        cargo.content.contains(&format!("swift-bridge = \"{expected_bridge}\"")),
        "Cargo.toml missing swift-bridge version: {}",
        cargo.content
    );
    assert!(
        cargo
            .content
            .contains(&format!("swift-bridge-build = \"{expected_build}\"")),
        "Cargo.toml missing swift-bridge-build version: {}",
        cargo.content
    );
}

#[test]
fn cargo_toml_preserves_configured_authors() {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["swift"]
[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
[crates.package_metadata]
authors = ["Ada Lovelace <ada@example.com>"]
"#,
    )
    .unwrap();
    let config = cfg.resolve().unwrap().remove(0);
    let api = ApiSurface {
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        ..ApiSurface::default()
    };
    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|file| file.path.ends_with("Cargo.toml")).unwrap();
    let manifest: toml::Value = toml::from_str(&cargo.content).expect("generated Cargo.toml must be valid TOML");
    assert_eq!(
        manifest["package"]["authors"].as_array().expect("authors"),
        &vec![toml::Value::String("Ada Lovelace <ada@example.com>".into())]
    );
}

#[test]
fn cargo_toml_emits_configured_package_exclude() {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["swift"]
[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
[crates.package_metadata.cargo]
exclude = ["tests/**", "benches/**"]
"#,
    )
    .expect("test config must parse");
    let config = config.resolve().expect("test config must resolve").remove(0);
    let api = ApiSurface {
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        ..Default::default()
    };

    let files = gen_rust_crate::emit(&api, &config).expect("Swift Rust crate generation succeeds");
    let cargo = files
        .iter()
        .find(|file| file.path.ends_with("Cargo.toml"))
        .expect("Cargo.toml");
    let manifest = toml::from_str::<toml::Value>(&cargo.content).expect("valid generated Cargo.toml");

    assert_eq!(
        manifest["package"]["exclude"].as_array().expect("package.exclude"),
        &vec![
            toml::Value::String("tests/**".into()),
            toml::Value::String("benches/**".into()),
        ]
    );
}

#[test]
fn cargo_toml_contains_crate_name_and_version() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
        version: "0.5.1".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo.content.contains("name = \"my-lib-swift\""),
        "Cargo.toml missing package name: {}",
        cargo.content
    );
    assert!(
        cargo.content.contains("version = \"0.5.1\""),
        "Cargo.toml missing version: {}",
        cargo.content
    );
}

#[test]
fn cargo_toml_has_cdylib_and_staticlib() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo.content.contains("\"cdylib\""),
        "Cargo.toml missing cdylib: {}",
        cargo.content
    );
    assert!(
        cargo.content.contains("\"staticlib\""),
        "Cargo.toml missing staticlib: {}",
        cargo.content
    );
}

#[test]
fn cargo_toml_contains_swift_extra_dependencies() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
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
name = "demo"
sources = ["src/lib.rs"]

[crates.extra_dependencies]
demo-core = { path = "../../../crates/demo-core" }

[crates.swift.extra_dependencies]
demo-http = { path = "../../../crates/demo-http", features = ["server"] }
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo
            .content
            .contains("demo-core = { path = \"../../../crates/demo-core\" }"),
        "Cargo.toml missing crate-level extra dependency: {}",
        cargo.content
    );
    assert!(
        cargo
            .content
            .contains("demo-http = { features = [\"server\"], path = \"../../../crates/demo-http\" }"),
        "Cargo.toml missing Swift extra dependency: {}",
        cargo.content
    );
}

#[test]
fn lib_rs_contains_bridge_module() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("#[swift_bridge::bridge]"),
        "lib.rs missing bridge attribute: {}",
        lib.content
    );
    assert!(
        lib.content.contains("mod ffi {"),
        "lib.rs missing ffi module: {}",
        lib.content
    );
}

#[test]
fn lib_rs_has_extern_rust_block_per_type() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type(
                "Point",
                vec![
                    make_field("x_coord", TypeRef::Primitive(PrimitiveType::I64)),
                    make_field("y_coord", TypeRef::Primitive(PrimitiveType::I64)),
                ],
            ),
            make_type("Empty", vec![]),
        ],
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
        lib.content.contains("extern \"Rust\""),
        "lib.rs missing extern Rust block: {}",
        lib.content
    );
    assert!(
        lib.content.contains("type Point;"),
        "lib.rs missing Point type decl: {}",
        lib.content
    );
    assert!(
        lib.content.contains("type Empty;"),
        "lib.rs missing Empty type decl: {}",
        lib.content
    );
}

#[test]
fn lib_rs_type_has_constructor_and_getters() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_type(
            "Point",
            vec![
                make_field("x_coord", TypeRef::Primitive(PrimitiveType::I64)),
                make_field("y_coord", TypeRef::Primitive(PrimitiveType::I64)),
            ],
        )],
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
        lib.content.contains("#[swift_bridge(init)]"),
        "lib.rs missing init attribute: {}",
        lib.content
    );
    assert!(
        lib.content.contains("fn new("),
        "lib.rs missing constructor: {}",
        lib.content
    );
    assert!(
        lib.content.contains("fn x_coord("),
        "lib.rs missing x_coord getter: {}",
        lib.content
    );
    assert!(
        lib.content.contains("fn y_coord("),
        "lib.rs missing y_coord getter: {}",
        lib.content
    );
}

#[test]
fn lib_rs_has_free_function_shim() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "fetch_data".into(),
            rust_path: "demo::fetch_data".into(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::String,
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
        lib.content.contains("fn fetch_data("),
        "lib.rs missing fetch_data shim: {}",
        lib.content
    );
    assert!(
        lib.content.contains("demo::fetch_data("),
        "lib.rs shim not delegating to source crate: {}",
        lib.content
    );
}

#[test]
fn lib_rs_async_function_spawns_on_shared_tokio_runtime() {
    // (the build script's parser rejects `#[swift_bridge(async)]`). Async
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "load_async".into(),
            rust_path: "demo::load_async".into(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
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
        !lib.content.contains("#[swift_bridge(async)]"),
        "swift_bridge(async) is not a real attribute in v0.1.x: {}",
        lib.content
    );
    assert!(
        lib.content
            .contains("async fn load_async() -> Result<String, AlefBridgeError>;"),
        "bridge module should declare the function as a swift-bridge `async fn`: {}",
        lib.content
    );
    assert!(
        lib.content
            .contains("pub async fn load_async() -> Result<String, AlefBridgeError> {"),
        "wrapper should be an async fn the Swift caller suspends on: {}",
        lib.content
    );
    assert!(
        lib.content.contains("crate::__alef_tokio_runtime().spawn(async move {"),
        "wrapper should spawn the work on the shared tokio runtime: {}",
        lib.content
    );
    assert!(
        lib.content.contains("__alef_task.await.unwrap_or_else("),
        "wrapper should await the JoinHandle and map a join failure to Err: {}",
        lib.content
    );
    assert!(
        !lib.content.contains(".block_on("),
        "wrapper must not block a thread on the future: {}",
        lib.content
    );
}

#[test]
fn lib_rs_result_function_has_map_err_chain() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "parse_input".into(),
            rust_path: "demo::parse_input".into(),
            original_rust_path: String::new(),
            params: vec![make_param("raw", TypeRef::String)],
            return_type: TypeRef::Primitive(PrimitiveType::I32),
            original_return_type: None,
            is_async: false,
            error_type: Some("ParseError".into()),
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
            .contains("demo::parse_input(raw).map_err(alef_bridge_error)"),
        "lib.rs missing map_err chain: {}",
        lib.content
    );
    assert!(
        lib.content.contains("Result<"),
        "lib.rs missing Result return type: {}",
        lib.content
    );
}

#[test]
fn build_rs_calls_parse_bridges() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let build = files.iter().find(|f| f.path.ends_with("build.rs")).unwrap();

    assert!(
        build.content.contains("swift_bridge_build::parse_bridges"),
        "build.rs missing parse_bridges call: {}",
        build.content
    );
    assert!(
        build.content.contains("OUT_DIR"),
        "build.rs missing OUT_DIR: {}",
        build.content
    );
}

#[test]
fn emit_returns_three_files() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    assert_eq!(files.len(), 3, "expected 3 generated files, got {}", files.len());

    let paths: Vec<String> = files.iter().map(|f| f.path.to_string_lossy().to_string()).collect();
    assert!(
        paths.iter().any(|p| p.ends_with("Cargo.toml")),
        "missing Cargo.toml in {:?}",
        paths
    );
    assert!(
        paths.iter().any(|p| p.ends_with("src/lib.rs")),
        "missing src/lib.rs in {:?}",
        paths
    );
    assert!(
        paths.iter().any(|p| p.ends_with("build.rs")),
        "missing build.rs in {:?}",
        paths
    );
}

#[test]
fn lib_rs_has_generated_header_comment() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("// Generated by alef. Do not edit by hand."),
        "lib.rs missing generated header comment: {}",
        lib.content
    );
}

#[test]
fn lib_rs_has_wrapper_newtype_for_type() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_type(
            "Point",
            vec![
                make_field("x_coord", TypeRef::Primitive(PrimitiveType::I64)),
                make_field("y_coord", TypeRef::Primitive(PrimitiveType::I64)),
            ],
        )],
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
        lib.content.contains("pub struct Point("),
        "lib.rs missing Point wrapper newtype: {}",
        lib.content
    );
    assert!(
        lib.content.contains("demo::Point"),
        "lib.rs wrapper not referencing source crate: {}",
        lib.content
    );
}

#[test]
fn lib_rs_enum_extern_block_and_wrapper() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![make_enum("Status", vec!["Active", "Inactive"])],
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
        lib.content.contains("type Status;"),
        "lib.rs must contain Status opaque type declaration: {}",
        lib.content
    );
    assert!(
        lib.content.contains("pub enum Status {"),
        "lib.rs missing Status wrapper enum: {}",
        lib.content
    );
    assert!(
        lib.content.contains("pub fn to_string"),
        "lib.rs missing Status to_string impl: {}",
        lib.content
    );
}

#[test]
fn lib_rs_struct_with_enum_field_returns_string() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![{
            let mut t = make_type("Item", vec![make_field("status", TypeRef::Named("Status".to_string()))]);
            t.has_serde = true;
            t
        }],
        functions: vec![],
        enums: vec![make_enum("Status", vec!["Active", "Inactive"])],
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
        lib.content.contains("fn status(&self) -> String;"),
        "extern block must declare status() -> String, not the opaque enum type: {}",
        lib.content
    );
    assert!(
        lib.content.contains("Status::from(") && lib.content.contains(".to_string()"),
        "wrapper impl must call Status::from(...).to_string(): {}",
        lib.content
    );
    assert!(
        lib.content.contains("type Status;"),
        "lib.rs must declare Status as opaque extern type (needed for param usage): {}",
        lib.content
    );
}

#[test]
fn lib_rs_struct_with_tagged_enum_field_serializes_to_json() {
    let payload = EnumDef {
        is_non_exhaustive: false,
        name: "Payload".to_string(),
        rust_path: "demo::Payload".to_string(),
        original_rust_path: String::new(),
        variants: vec![EnumVariant {
            serde_untagged: false,
            name: "Text".to_string(),
            fields: vec![make_field("value", TypeRef::String)],
            doc: String::new(),
            is_default: false,
            serde_rename: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_tuple: false,
            sensitive: false,
            originally_had_data_fields: true,
            cfg: None,
            version: Default::default(),
        }],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        serde_tag: Some("type".to_string()),
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        is_copy: false,
        has_serde: true,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![{
            let mut t = make_type(
                "Item",
                vec![make_field("payload", TypeRef::Named("Payload".to_string()))],
            );
            t.has_serde = true;
            t
        }],
        functions: vec![],
        enums: vec![payload],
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
        lib.content.contains("fn payload(&self) -> String;"),
        "extern block must declare payload() -> String: {}",
        lib.content
    );
    assert!(
        lib.content.contains("serde_json::to_string(&self.0.payload)"),
        "tagged-enum getter must serialize via serde_json::to_string: {}",
        lib.content
    );
}

/// swift-bridge 0.1.59 cannot parse `Option<Vec<T>>`, so optional vectors use JSON at the boundary. ~keep
#[test]
fn optional_vec_of_serde_struct_getter_on_opaque_parent_uses_json_bridge() {
    let section = {
        let mut t = make_type("Section", vec![make_field("text", TypeRef::String)]);
        t.has_serde = true;
        t
    };
    let article = {
        let sections = FieldDef {
            optional: true,
            ..make_field(
                "sections",
                TypeRef::Vec(Box::new(TypeRef::Named("Section".to_string()))),
            )
        };
        // A `Bytes` field forces Article out of the first-class set, so it renders opaque. This
        // used to be a `Map`, which stopped working the moment Swift `Dictionary` became a
        // first-class stored property -- the test would have stayed GREEN while silently no longer
        // exercising an opaque parent, which is the only thing it exists to check. ~keep
        let raw = make_field("raw", TypeRef::Bytes);
        let mut t = make_type("Article", vec![sections, raw]);
        t.has_serde = true;
        t
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![section, article],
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
        lib.content.contains("fn sections(&self) -> String;"),
        "optional vec getter must use the parseable JSON bridge: {}",
        lib.content
    );
    assert!(
        !lib.content.contains("Option<Vec<Section>>"),
        "swift-bridge cannot parse nested optional vectors: {}",
        lib.content
    );
}

fn make_method(
    name: &str,
    params: Vec<ParamDef>,
    return_type: TypeRef,
    is_async: bool,
    error_type: Option<&str>,
) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async,
        is_static: false,
        error_type: error_type.map(|s| s.to_string()),
        doc: String::new(),
        receiver: Some(ReceiverKind::Ref),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

fn make_trait_type(name: &str, rust_path: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: rust_path.to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods,
        is_opaque: false,
        is_clone: false,

        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: true,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

fn config_with_bridge(trait_name: &str) -> ResolvedCrateConfig {
    let mut cfg = make_config();
    cfg.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);
    cfg
}

fn config_with_plugin_bridge(trait_name: &str, super_trait: &str) -> ResolvedCrateConfig {
    let mut cfg = config_with_bridge(trait_name);
    cfg.update_trait_bridge(0, |bridge| bridge.super_trait = Some(super_trait.to_string()));
    cfg
}

/// Test 1: a trait with only sync unit methods emits the correct extern block and wrapper.
#[test]
fn trait_bridge_sync_unit_methods_emits_box_type_and_trampolines() {
    let trait_def = make_trait_type(
        "Validator",
        "demo::Validator",
        vec![
            make_method(
                "validate",
                vec![make_param("score", TypeRef::Primitive(PrimitiveType::F64))],
                TypeRef::Primitive(PrimitiveType::Bool),
                false,
                None,
            ),
            make_method("priority", vec![], TypeRef::Primitive(PrimitiveType::I32), false, None),
        ],
    );
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let cfg = config_with_bridge("Validator");
    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("type ValidatorBox;"),
        "lib.rs missing ValidatorBox extern type: {}",
        lib.content
    );
    assert!(
        lib.content.contains("fn validator_call_validate("),
        "lib.rs missing validator_call_validate trampoline: {}",
        lib.content
    );
    assert!(
        lib.content.contains("fn validator_call_priority("),
        "lib.rs missing validator_call_priority trampoline: {}",
        lib.content
    );
    assert!(
        lib.content
            .contains("pub struct ValidatorBox(pub Box<dyn demo::Validator"),
        "lib.rs missing ValidatorBox wrapper struct: {}",
        lib.content
    );
    assert!(
        lib.content.contains("this.0.validate("),
        "lib.rs trampoline not delegating to this.0.validate: {}",
        lib.content
    );
    assert!(
        lib.content.contains("this.0.priority("),
        "lib.rs trampoline not delegating to this.0.priority: {}",
        lib.content
    );
}

/// Test 2: a trait with an async method emits a tokio block_on wrapper.
#[test]
fn trait_bridge_async_method_emits_block_on() {
    let trait_def = make_trait_type(
        "Processor",
        "demo::Processor",
        vec![make_method(
            "run",
            vec![make_param("input", TypeRef::String)],
            TypeRef::String,
            true,
            Some("MyError"),
        )],
    );
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let cfg = config_with_bridge("Processor");
    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("type ProcessorBox;"),
        "lib.rs missing ProcessorBox extern type: {}",
        lib.content
    );
    assert!(
        lib.content
            .contains("pub struct ProcessorBox(pub Box<dyn demo::Processor"),
        "lib.rs missing ProcessorBox wrapper struct: {}",
        lib.content
    );
    assert!(
        lib.content.contains("tokio::runtime::Builder"),
        "async trait method trampoline must use tokio runtime: {}",
        lib.content
    );
    assert!(
        lib.content.contains(".block_on("),
        "async trait method trampoline must call block_on: {}",
        lib.content
    );
    assert!(
        lib.content.contains(r#"format!("{{\"ok\": {}}}""#) && lib.content.contains(r#"format!("{{\"err\": {}}}""#),
        "async Result trampoline must emit JSON envelope: {}",
        lib.content
    );
}

#[test]
fn sync_inbound_methods_and_plugin_hooks_run_off_the_async_worker() {
    let trait_def = make_trait_type(
        "OcrBackend",
        "demo::OcrBackend",
        vec![
            make_method("process", vec![], TypeRef::Unit, false, None),
            make_method(
                "should_process",
                vec![],
                TypeRef::Primitive(PrimitiveType::Bool),
                false,
                None,
            ),
        ],
    );
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let cfg = config_with_plugin_bridge("OcrBackend", "demo::plugins::Plugin");
    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("fn alef_run_off_worker<F, R>"),
        "a crate with trait bridges must emit the shared off-worker helper: {}",
        lib.content
    );
    for call in [
        "self.inner.alef_process(",
        "self.inner.alef_should_process(",
        "self.inner.alef_name()",
        "self.inner.alef_version()",
        "self.inner.alef_initialize()",
        "self.inner.alef_shutdown()",
    ] {
        assert!(
            lib.content.contains(&format!("crate::alef_run_off_worker(|| {call}")),
            "extern shim `{call}` must run off the async worker: {}",
            lib.content
        );
    }
}

#[test]
fn async_inbound_methods_run_the_swift_shim_on_the_blocking_pool() {
    let trait_def = make_trait_type(
        "OcrBackend",
        "demo::OcrBackend",
        vec![make_method(
            "process_image",
            vec![],
            TypeRef::String,
            true,
            Some("demo::Error"),
        )],
    );
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let cfg = config_with_plugin_bridge("OcrBackend", "demo::plugins::Plugin");
    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    let body = {
        let start = lib
            .content
            .find("async fn process_image(")
            .unwrap_or_else(|| panic!("async inbound method impl must be emitted:\n{}", lib.content));
        let rest = &lib.content[start..];
        let end = rest
            .find("\n    }\n")
            .unwrap_or_else(|| panic!("the inbound method impl must close at method indentation:\n{rest}"));
        &rest[..end]
    };
    assert!(
        body.contains("tokio::task::spawn_blocking(move ||"),
        "an async inbound method must run the synchronous extern Swift shim on the blocking pool:\n{body}"
    );
    assert!(
        body.contains("inner.alef_process_image()"),
        "the extern Swift shim call must move into the blocking task:\n{body}"
    );
    assert!(
        !body.contains("crate::alef_run_off_worker(|| self.inner.alef_process_image("),
        "an async method must not run the shim inline through the sync off-worker helper:\n{body}"
    );
}

#[test]
fn inbound_plugin_impl_uses_qualified_super_trait_config_path() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![make_trait_type("TextBackend", "demo::plugins::TextBackend", vec![])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let cfg = config_with_plugin_bridge("TextBackend", "demo::plugin_api::Plugin");

    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("impl demo::plugin_api::Plugin for SwiftTextBackendWrapper"),
        "inbound plugin impl must use the configured super_trait path; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content
            .contains("impl demo_crate::plugins::Plugin for SwiftTextBackendWrapper"),
        "inbound plugin impl must not assume a plugins module convention; got:\n{}",
        lib.content
    );
}

#[test]
fn swift_trait_bridge_error_constructor_receives_callback_trait_name() {
    let api = ApiSurface {
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![
            make_trait_type(
                "TextBackend",
                "demo::TextBackend",
                vec![make_method("scan", vec![], TypeRef::String, false, Some("Error"))],
            ),
            make_trait_type(
                "Tokenizer",
                "demo::Tokenizer",
                vec![make_method("reset", vec![], TypeRef::Unit, false, Some("Error"))],
            ),
        ],
        ..ApiSurface::default()
    };
    let mut config = config_with_plugin_bridge("TextBackend", "demo::Plugin");
    let tokenizer = config_with_plugin_bridge("Tokenizer", "demo::Plugin");
    config.push_trait_bridge(
        tokenizer
            .trait_bridges_for(alef::core::config::Language::Swift)
            .next()
            .unwrap()
            .clone(),
    );
    config.error_constructor = Some("demo::Error::from_plugin({trait}, {msg}, {source})".into());

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let lib = &files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap().content;
    assert!(
        lib.contains("demo::Error::from_plugin(alef_trait_name, message, None)"),
        "{lib}"
    );
    assert!(
        lib.contains(r#"decode_inbound_envelope::<String>(&envelope, "TextBackend")"#),
        "{lib}"
    );
    assert!(
        lib.contains(r#"decode_inbound_envelope::<()>(&envelope, "Tokenizer")"#),
        "{lib}"
    );
    for (method, trait_name) in [("initialize", "TextBackend"), ("shutdown", "Tokenizer")] {
        assert!(
            lib.contains(&format!(
                "decode_inbound_envelope::<()>(&crate::alef_run_off_worker(|| self.inner.alef_{method}()), {trait_name:?})"
            )),
            "{lib}"
        );
    }
}

#[test]
fn inbound_plugin_impl_omits_unresolved_simple_super_trait_with_diagnostic() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![make_trait_type("TextBackend", "demo::plugins::TextBackend", vec![])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let cfg = config_with_plugin_bridge("TextBackend", "Plugin");

    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("could not resolve its Rust path"),
        "unresolved Plugin super-trait must emit a clear diagnostic; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content
            .contains("impl demo_crate::plugins::Plugin for SwiftTextBackendWrapper"),
        "inbound plugin impl must not fall back to demo_crate::plugins::Plugin; got:\n{}",
        lib.content
    );
}

#[test]
fn cargo_toml_has_license_field() {
    use alef::core::config::ScaffoldConfig;

    let mut config = make_config();
    config.scaffold = Some(ScaffoldConfig {
        description: Some("Demo library".to_string()),
        license: Some("Apache-2.0".to_string()),
        repository: None,
        homepage: None,
        authors: vec![],
        keywords: vec![],
        generated_header: None,
        cargo: None,
    });

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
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

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo.content.contains("license = \"Apache-2.0\""),
        "Cargo.toml must include license field; got:\n{}",
        cargo.content
    );
}

#[test]
fn cargo_toml_license_defaults_to_mit_when_scaffold_absent() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo.content.contains("license = \"MIT\""),
        "Cargo.toml must default license to MIT when scaffold config is absent; got:\n{}",
        cargo.content
    );
}

#[test]
fn cargo_toml_includes_serde_json_dep() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo.content.contains("serde_json"),
        "Cargo.toml must list serde_json (required for Codable propagation); got:\n{}",
        cargo.content
    );
}

#[test]
fn cargo_toml_serde_json_dep_present_when_has_serde_type_with_vec_field() {
    let serde_type = TypeDef {
        name: "DeviceInfo".to_string(),
        rust_path: "demo::DeviceInfo".to_string(),
        original_rust_path: String::new(),
        fields: vec![FieldDef {
            version: Default::default(),
            name: "device_id".to_string(),
            ty: TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U8))),
            optional: false,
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
        }],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: true,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
        version: "0.1.0".into(),
        types: vec![serde_type],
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
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("serde_json"),
        "lib.rs should emit serde_json calls for has_serde type with Vec field; got:\n{}",
        lib.content
    );
    assert!(
        cargo.content.contains("serde_json"),
        "Cargo.toml must list serde_json when lib.rs emits serde_json calls; got:\n{}",
        cargo.content
    );
}

fn config_with_full_bridge(
    trait_name: &str,
    unregister_fn: Option<&str>,
    clear_fn: Option<&str>,
) -> ResolvedCrateConfig {
    let mut cfg = make_config();
    cfg.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        super_trait: None,
        registry_getter: Some("demo::plugins::registry::get_test_registry".to_string()),
        register_fn: Some("register_test_plugin".to_string()),
        unregister_fn: unregister_fn.map(str::to_string),
        clear_fn: clear_fn.map(str::to_string),
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);
    cfg
}

fn make_minimal_trait_api(trait_name: &str) -> ApiSurface {
    let trait_def = make_trait_type(trait_name, &format!("demo::{trait_name}"), vec![]);
    ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

/// When `unregister_fn` and `clear_fn` are both configured, the generated lib.rs
/// must contain both functions with the configured names and the correct signatures.
#[test]
fn trait_bridge_unregister_and_clear_fns_emitted_when_both_configured() {
    let api = make_minimal_trait_api("Analyzer");
    let cfg = config_with_full_bridge("Analyzer", Some("unregister_analyzer"), Some("clear_analyzers"));

    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("pub fn unregister_analyzer(name: String) -> Result<(), AlefBridgeError>"),
        "lib.rs must contain unregister_analyzer signature; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("demo::plugins::registry::get_test_registry()"),
        "unregister_analyzer body must call registry getter; got:\n{}",
        lib.content
    );

    assert!(
        lib.content
            .contains("pub fn clear_analyzers() -> Result<(), AlefBridgeError>"),
        "lib.rs must contain clear_analyzers signature; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("pub fn clear_analyzers() -> Result<(), AlefBridgeError>"),
        "clear_analyzers body must be emitted; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("demo::plugins::test::clear_analyzers().map_err(alef_bridge_error)"),
        "clear_analyzers must call the configured public host function; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("guard.clear()"),
        "clear_analyzers must not bypass host recovery semantics; got:\n{}",
        lib.content
    );

    assert!(
        lib.content
            .contains("fn unregister_analyzer(name: String) -> Result<(), AlefBridgeError>;"),
        "extern Rust block must declare unregister_analyzer; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("fn clear_analyzers() -> Result<(), AlefBridgeError>;"),
        "extern Rust block must declare clear_analyzers; got:\n{}",
        lib.content
    );
}

/// When `unregister_fn` and `clear_fn` are both `None`, neither function must appear in the generated lib.rs.
#[test]
fn trait_bridge_no_unregister_or_clear_when_both_none() {
    let api = make_minimal_trait_api("Analyzer");
    let cfg = config_with_full_bridge("Analyzer", None, None);

    let files = gen_rust_crate::emit(&api, &cfg).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        !lib.content.contains("unregister_"),
        "lib.rs must not emit any unregister fn when unregister_fn is None; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("clear_"),
        "lib.rs must not emit any clear fn when clear_fn is None; got:\n{}",
        lib.content
    );
}

/// When a `[[crates.adapters]]` entry has `pattern = "streaming"` and
/// `owner_type` set to an opaque-handle type, the generated `lib.rs` must:
///
/// 1. Declare the opaque `{Owner}{Adapter}StreamHandle` type plus its `_start`
///    free function and `next` method inside the `#[swift_bridge::bridge]` module.
/// 2. Emit a concrete Rust handle struct + `_start` free function (returning
///    `Result<Handle, String>`) + `impl Handle { fn next(&mut self) -> Result<String, String> }`
///    that drives the underlying stream and JSON-encodes each chunk.
///
/// These three pieces back the host-side `AsyncThrowingStream<Item, Error>` wrapper
/// emitted by `gen_bindings::emit_streaming_client_method`. swift-bridge generates the
/// matching Swift `class` shadow with `deinit` so no explicit `_free` is needed.
#[test]
fn streaming_adapter_emits_extern_block_and_rust_shim() {
    use alef::core::ir::ReceiverKind;

    let config = {
        let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo_lib"
sources = ["src/lib.rs"]

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "demo_lib::chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "ChatCompletionRequest"
"#;
        let cfg: alef::core::config::new_config::NewAlefConfig = toml::from_str(toml).expect("test config must parse");
        cfg.resolve().expect("test config must resolve").remove(0)
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo_lib".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "demo_lib::DefaultClient".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "chat".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: Some("DemoError".to_string()),
                doc: String::new(),
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                trait_source: None,
                has_default_impl: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            is_opaque: true,
            is_clone: false,
            is_copy: false,
            is_trait: false,
            has_default: false,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: String::new(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("type DefaultClientChatStreamStreamHandle;"),
        "extern block must declare DefaultClientChatStreamStreamHandle; got:\n{}",
        lib.content
    );
    assert_eq!(
        lib.content.matches("type DefaultClient;").count(),
        1,
        "owner must be declared exactly once (its own block), referenced bare in streaming; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("already_declared"),
        "streaming block must reference the already-declared owner bare, not re-declare it; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("fn default_client_chat_stream_start("),
        "extern block must declare default_client_chat_stream_start; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("Result<DefaultClientChatStreamStreamHandle, AlefBridgeError>"),
        "_start must return Result<Handle, AlefBridgeError>; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("async fn default_client_chat_stream_start(client: &DefaultClient"),
        "_start must be declared as a swift-bridge `async fn`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("async fn next(self: &DefaultClientChatStreamStreamHandle) -> Result<String, AlefBridgeError>"),
        "extern block must declare `async fn next(self: &Handle) -> Result<String, AlefBridgeError>`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("defaultClientChatStreamStart"),
        "extern block must set swift_name = \"defaultClientChatStreamStart\"; got:\n{}",
        lib.content
    );

    assert!(
        lib.content.contains("pub struct DefaultClientChatStreamStreamHandle"),
        "lib.rs must emit a concrete DefaultClientChatStreamStreamHandle struct; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("pub async fn default_client_chat_stream_start("),
        "lib.rs must emit a concrete async _start function; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("impl DefaultClientChatStreamStreamHandle"),
        "lib.rs must emit an `impl` block defining `next` on the handle; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("pub async fn next(&self)"),
        "handle impl must define `async fn next(&self)`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("::futures_util::lock::Mutex<"),
        "the stream must sit behind an async mutex because the guard is held across `.await`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("self.stream.lock().await"),
        "next() must await the stream lock rather than block on it; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains(".block_on("),
        "stream shims must not block a thread on the runtime; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("Ok(String::new())"),
        "next() must return Ok(String::new()) on clean EOF; got:\n{}",
        lib.content
    );
}

/// Two streaming adapters sharing the same `owner_type`, whose owner is already
/// declared in its own type block, must not re-declare it in the streaming block.
/// The owner is referenced bare (deduped across both adapters), leaving exactly
/// one `type DefaultClient;` declaration module-wide.
#[test]
fn streaming_adapters_with_shared_owner_emit_single_owner_decl() {
    use alef::core::ir::ReceiverKind;

    let config = {
        let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo_lib"
sources = ["src/lib.rs"]

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "demo_lib::chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "ChatCompletionRequest"

[[crates.adapters]]
name = "completion_stream"
pattern = "streaming"
core_path = "demo_lib::completion_stream"
owner_type = "DefaultClient"
item_type = "CompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "CompletionRequest"
"#;
        let cfg: alef::core::config::new_config::NewAlefConfig = toml::from_str(toml).expect("test config must parse");
        cfg.resolve().expect("test config must resolve").remove(0)
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo_lib".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "demo_lib::DefaultClient".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "chat".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: Some("DemoError".to_string()),
                doc: String::new(),
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                trait_source: None,
                has_default_impl: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            is_opaque: true,
            is_clone: false,
            is_copy: false,
            is_trait: false,
            has_default: false,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: String::new(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    let total_decls = lib.content.matches("type DefaultClient;").count();
    assert_eq!(
        total_decls, 1,
        "expected 1 `type DefaultClient;` decl (own block; streaming refs bare); got {}; lib.rs:\n{}",
        total_decls, lib.content
    );

    assert!(
        lib.content.contains("type DefaultClientChatStreamStreamHandle;"),
        "streaming extern must declare ChatStream handle; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("type DefaultClientCompletionStreamStreamHandle;"),
        "streaming extern must declare CompletionStream handle; got:\n{}",
        lib.content
    );
}

/// When no adapters are configured (or none with pattern = streaming), no
/// extra extern blocks or shims must be emitted.
/// Methods with `ReceiverKind::RefMut` on an opaque type must emit `client: &mut TypeName`
/// in both the `extern "Rust"` block declaration and the Rust free-function shim,
/// so that `client.0.method()` can borrow the inner value mutably.
#[test]
fn opaque_type_refmut_method_emits_mut_receiver_in_extern_and_shim() {
    let set_language_method = MethodDef {
        name: "set_language".to_string(),
        params: vec![ParamDef {
            name: "name".to_string(),
            ty: TypeRef::String,
            optional: false,
            default: None,
            sanitized: false,
            typed_default: None,
            is_ref: true,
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
        is_static: false,
        error_type: Some("Error".to_string()),
        doc: String::new(),
        receiver: Some(ReceiverKind::RefMut),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "Parser".to_string(),
            rust_path: "demo::Parser".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![set_language_method],
            is_opaque: true,
            is_clone: false,
            is_copy: false,
            is_trait: false,
            has_default: false,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: String::new(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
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
        lib.content.contains("client: &mut Parser"),
        "extern block and shim must use &mut Parser for RefMut method; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("pub fn parser_set_language(client: &mut Parser"),
        "shim must declare `client: &mut Parser` for RefMut receiver; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("pub fn parser_set_language(client: &Parser"),
        "shim must not use immutable &Parser for a RefMut receiver; got:\n{}",
        lib.content
    );
}

#[test]
fn no_streaming_adapters_emits_no_extra_blocks() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        !lib.content.contains("chat_stream"),
        "lib.rs must not contain streaming symbols when no adapters configured; got:\n{}",
        lib.content
    );
}

fn make_simple_method(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: Some(ReceiverKind::Ref),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

fn make_opaque_type(name: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        fields: vec![],
        methods,
        is_opaque: true,
        is_clone: false,
        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

/// `Option<Named(T)>` return types on opaque-type methods must NOT be wrapped with
/// `serde_json::to_string` — they should pass through as `Option<T>` using `.map(T)`.
/// This is the Class A fix: capsule_types / handle-returned-type passthrough.
#[test]
fn option_named_return_on_method_uses_map_not_serde_json() {
    let parent_method = make_simple_method(
        "parent",
        vec![],
        TypeRef::Optional(Box::new(TypeRef::Named("Node".to_string()))),
    );
    let child_method = make_simple_method(
        "child",
        vec![ParamDef {
            name: "index".to_string(),
            ty: TypeRef::Primitive(PrimitiveType::U32),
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
        TypeRef::Optional(Box::new(TypeRef::Named("Node".to_string()))),
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Node", vec![parent_method, child_method])],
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
        lib.content.contains(".map(Node)"),
        "Option<Named> return must use .map(T) not serde_json; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("serde_json::to_string(&(client.0.parent()))"),
        "parent() must not serialize Option<Node> via serde_json; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("serde_json::to_string(&(client.0.child("),
        "child() must not serialize Option<Node> via serde_json; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("fn node_parent(client: &Node) -> Option<Node>"),
        "extern block must declare node_parent -> Option<Node>, not String; got:\n{}",
        lib.content
    );
}

/// Method with a `Bytes` param where `is_ref = true` must pass `&name` (not `name`)
/// so the core method receives `&[u8]` instead of `Vec<u8>`. This is Class B bug 1.
#[test]
fn bytes_ref_param_on_method_passes_borrowed_slice() {
    let parse_bytes_method = {
        let mut m = make_simple_method(
            "parse_bytes",
            vec![ParamDef {
                name: "source".to_string(),
                ty: TypeRef::Bytes,
                optional: false,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: true,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: alef::core::ir::CoreWrapper::None,
            }],
            TypeRef::Optional(Box::new(TypeRef::Named("Tree".to_string()))),
        );
        m.receiver = Some(ReceiverKind::RefMut);
        m
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_opaque_type("Tree", vec![]),
            make_opaque_type("Parser", vec![parse_bytes_method]),
        ],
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
        lib.content.contains("client.0.parse_bytes(&source)"),
        "Bytes+is_ref param must pass &source; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("client.0.parse_bytes(source)"),
        "Bytes+is_ref param must NOT pass owned source; got:\n{}",
        lib.content
    );
}

/// Method with a `Path` param (not is_ref) must call `PathBuf::from(name)` not `&name`. This is Class B bug 2.
#[test]
fn path_param_on_method_converts_to_pathbuf() {
    let add_dir_method = make_simple_method(
        "add_extra_libs_dir",
        vec![ParamDef {
            name: "dir".to_string(),
            ty: TypeRef::Path,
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
        TypeRef::Unit,
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Registry", vec![add_dir_method])],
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
        lib.content.contains("::std::path::PathBuf::from(dir)"),
        "Path param must convert via PathBuf::from; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("add_extra_libs_dir(&dir)"),
        "Path param must NOT pass &dir (that yields &String not PathBuf); got:\n{}",
        lib.content
    );
}

/// Method with a `Path` param where `is_ref = true` must pass `&Path`, not owned `PathBuf`.
#[test]
fn path_ref_param_on_method_converts_to_path_ref() {
    let mut dir_param = make_param("dir", TypeRef::Path);
    dir_param.is_ref = true;
    let extend_method = make_simple_method("extend_from_dir", vec![dir_param], TypeRef::Unit);

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Registry", vec![extend_method])],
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
            .contains("client.0.extend_from_dir(::std::path::Path::new(&dir))"),
        "Path ref param must convert via Path::new(&dir); got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("extend_from_dir(::std::path::PathBuf::from(dir))"),
        "Path ref param must not pass owned PathBuf; got:\n{}",
        lib.content
    );
}

/// Method return shims must wrap first-class DTO returns, including references and vectors.
#[test]
fn named_method_returns_wrap_optional_refs_and_vectors() {
    let mut get_method = make_simple_method(
        "get",
        vec![make_param("id", TypeRef::String)],
        TypeRef::Optional(Box::new(TypeRef::Named("Preset".to_string()))),
    );
    get_method.returns_ref = true;
    let summaries_method = make_simple_method(
        "summaries",
        vec![],
        TypeRef::Vec(Box::new(TypeRef::Named("PresetSummary".to_string()))),
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type("Preset", vec![make_field("id", TypeRef::String)]),
            make_type("PresetSummary", vec![make_field("id", TypeRef::String)]),
            make_opaque_type("Registry", vec![get_method, summaries_method]),
        ],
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
        // `id` is an owned `String` param (`make_param` sets `is_ref: false`), so the call must
        // NOT borrow it. This assertion previously demanded `&id`, encoding the unconditional
        // borrow that `TypeRef::String => format!("&{name}")` used to emit for every string
        // param regardless of `is_ref` -- an E0308 against any method taking an owned String. ~keep
        lib.content.contains("(client.0.get(id)).map(|v| Preset(v.clone()))"),
        "Optional ref DTO return must clone and wrap; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("(client.0.summaries()).into_iter().map(PresetSummary).collect()"),
        "Vec DTO return must wrap each element; got:\n{}",
        lib.content
    );
}

/// Method with a `Named` param where `is_ref = true` must pass `&name.0` not `name.0`.
/// This is Class B bug 3.
#[test]
fn named_ref_param_on_method_passes_borrow_of_inner() {
    let process_method = {
        let mut m = make_simple_method(
            "process",
            vec![
                ParamDef {
                    name: "source".to_string(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    sanitized: false,
                    typed_default: None,
                    is_ref: true,
                    is_mut: false,
                    newtype_wrapper: None,
                    original_type: None,
                    map_is_ahash: false,
                    map_key_is_cow: false,
                    vec_inner_is_ref: false,
                    map_is_btree: false,
                    core_wrapper: alef::core::ir::CoreWrapper::None,
                },
                ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("ProcessConfig".to_string()),
                    optional: false,
                    default: None,
                    sanitized: false,
                    typed_default: None,
                    is_ref: true,
                    is_mut: false,
                    newtype_wrapper: None,
                    original_type: None,
                    map_is_ahash: false,
                    map_key_is_cow: false,
                    vec_inner_is_ref: false,
                    map_is_btree: false,
                    core_wrapper: alef::core::ir::CoreWrapper::None,
                },
            ],
            TypeRef::Named("ProcessResult".to_string()),
        );
        m.error_type = Some("Error".to_string());
        m
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type("ProcessConfig", vec![]),
            make_type("ProcessResult", vec![]),
            make_opaque_type("Registry", vec![process_method]),
        ],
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
        lib.content.contains("&config.0"),
        "Named+is_ref param must pass &config.0; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains(".process(&source, config.0)"),
        "Named+is_ref param must NOT pass owned config.0; got:\n{}",
        lib.content
    );
}

/// Method with a `Vec<String>` param where `is_ref = true` must emit
/// `&name.iter().map(|s| s.as_str()).collect::<Vec<_>>()` so the core
/// method receives `&[&str]` instead of `Vec<String>`.
/// This is Class B bug 4.
#[test]
fn vec_string_ref_param_on_method_converts_to_str_slice() {
    let ensure_languages_method = make_simple_method(
        "ensure_languages",
        vec![ParamDef {
            name: "names".to_string(),
            ty: TypeRef::Vec(Box::new(TypeRef::String)),
            optional: false,
            default: None,
            sanitized: false,
            typed_default: None,
            is_ref: true,
            is_mut: false,
            newtype_wrapper: None,
            original_type: None,
            map_is_ahash: false,
            map_key_is_cow: false,
            vec_inner_is_ref: true,
            map_is_btree: false,
            core_wrapper: alef::core::ir::CoreWrapper::None,
        }],
        TypeRef::Unit,
    );

    let mut m = ensure_languages_method;
    m.error_type = Some("Error".to_string());

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Downloader", vec![m])],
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
            .contains("&names.iter().map(|s| s.as_str()).collect::<Vec<_>>()"),
        "Vec<String>+is_ref param must convert to &[&str]; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("ensure_languages(names)"),
        "Vec<String>+is_ref must NOT pass owned names directly; got:\n{}",
        lib.content
    );
}

/// Test 1: Two features should stay on a single line.
#[test]
fn cargo_toml_two_features_stay_single_line() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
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
name = "my-lib"
sources = ["src/lib.rs"]

[crates.swift]
features = ["serde", "config"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo.content.contains("features = [\"config\", \"serde\"]"),
        "Two features should stay on single line; got:\n{}",
        cargo.content
    );
    assert!(
        !cargo.content.contains("features = [\n    \"config\","),
        "Two features should not be multi-line; got:\n{}",
        cargo.content
    );
}

/// Test 2: Three features should switch to multi-line format.
#[test]
fn cargo_toml_three_features_use_multi_line() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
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
name = "my-lib"
sources = ["src/lib.rs"]

[crates.swift]
features = ["serde", "config", "download"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo
            .content
            .contains("features = [\n    \"config\",\n    \"download\",\n    \"serde\",\n]"),
        "Three features should be multi-line; got:\n{}",
        cargo.content
    );
    assert!(
        !cargo
            .content
            .contains("features = [\"config\", \"download\", \"serde\"]"),
        "Three features should not be single-line; got:\n{}",
        cargo.content
    );
    let parsed: toml::Value = toml::from_str(&cargo.content).expect("Generated Cargo.toml must be valid TOML");
    assert!(
        parsed.get("dependencies").is_some(),
        "Generated Cargo.toml must have [dependencies]; got:\n{}",
        cargo.content
    );
}

/// Test 3: Multi-line features format must produce valid, parseable TOML.
#[test]
fn cargo_toml_multi_line_features_is_valid_toml() {
    let api = ApiSurface {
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

/// Helper to create a tagged enum with variants that have fields.
fn make_tagged_enum(name: &str, variants: Vec<(&str, Vec<&str>)>) -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        variants: variants
            .into_iter()
            .map(|(v_name, fields)| EnumVariant {
                serde_untagged: false,
                name: v_name.to_string(),
                fields: fields
                    .into_iter()
                    .map(|f| FieldDef {
                        version: Default::default(),
                        name: f.to_string(),
                        ty: TypeRef::String,
                        optional: false,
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
                    })
                    .collect(),
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: true,
                cfg: None,
                version: Default::default(),
            })
            .collect(),
        methods: vec![],
        doc: String::new(),
        cfg: None,
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        is_copy: false,
        has_serde: true,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    }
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
