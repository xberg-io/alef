use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, TraitBridgeConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef,
    PrimitiveType, ReceiverKind, TypeDef, TypeRef,
};
use alef::core::template_versions::cargo as tv;

#[path = "backends_dart_gen_rust_crate/error_conversions.rs"]
mod error_conversions;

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

fn make_opaque_type(name: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo_crate::{name}"),
        original_rust_path: String::new(),
        fields: vec![],
        methods,
        is_opaque: true,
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

fn make_config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn make_config_from_toml(extra: &str) -> ResolvedCrateConfig {
    let toml = format!(
        r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
{extra}
"#
    );
    let cfg: NewAlefConfig = toml::from_str(&toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

/// Helper: generate all files and find the one at the given suffix.
fn find_file<'a>(files: &'a [alef::core::backend::GeneratedFile], suffix: &str) -> Option<&'a str> {
    files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(suffix))
        .map(|f| f.content.as_str())
}

#[test]
fn cargo_toml_uses_dart_specific_extra_dependencies() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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
    let config = make_config_from_toml(
        r#"
[crates.extra_dependencies]
shared-crate = { path = "../shared-crate" }

[crates.dart.extra_dependencies]
shared-crate = { path = "../../../crates/shared-crate" }
"#,
    );

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        cargo.contains(r#"shared-crate = { path = "../../../crates/shared-crate" }"#),
        "Cargo.toml must use Dart-specific dependency override: {cargo}"
    );
    assert!(
        !cargo.contains(r#"shared-crate = { path = "../shared-crate" }"#),
        "got: {cargo}"
    );
}

#[test]
fn lib_rs_converts_named_map_values_from_core_to_mirror() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type("SecuritySchemeInfo", vec![]),
            make_type(
                "OpenApiConfig",
                vec![make_field(
                    "security_schemes",
                    TypeRef::Map(
                        Box::new(TypeRef::String),
                        Box::new(TypeRef::Named("SecuritySchemeInfo".to_string())),
                    ),
                    false,
                )],
            ),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains(".map(|(k, v)| (k.into(), SecuritySchemeInfo::from(v)))"),
        "named map values must convert to mirror structs, not JSON strings: {lib}"
    );
    assert!(
        !lib.contains(".map(|(k, v)| (k.into(), serde_json::to_string(&v).unwrap_or_default()))"),
        "named map values must not serialize to String: {lib}"
    );
}

#[test]
fn opaque_methods_convert_optional_ref_string_json_params_and_returns() {
    let mut description = make_method(
        "get_description",
        vec![],
        TypeRef::Optional(Box::new(TypeRef::String)),
        false,
    );
    description.returns_ref = true;

    let mut operation_name = make_param("operation_name", TypeRef::String);
    operation_name.optional = true;
    operation_name.is_ref = true;
    let mut variables = make_param("variables", TypeRef::Json);
    variables.optional = true;
    let mut graphql = make_method(
        "graphql",
        vec![make_param("query", TypeRef::String), variables, operation_name],
        TypeRef::Named("ResponseSnapshot".to_string()),
        true,
    );
    graphql.error_type = Some("SnapshotError".to_string());

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("TestClient", vec![description, graphql])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("let v = self.inner.get_description();")
            && lib.contains("v.map(|s| s.to_string())")
            && !lib.contains("(|v: Option<&str>| v.map(|s| s.to_string()))"),
        "optional borrowed string returns must be owned for FRB: {lib}"
    );
    assert!(
        lib.contains("variables.as_deref().and_then(|s| serde_json::from_str(s).ok())"),
        "optional JSON string params must deserialize before core calls: {lib}"
    );
    assert!(
        lib.contains("operation_name.as_deref()"),
        "optional borrowed string params must use as_deref: {lib}"
    );
}

#[test]
fn cargo_toml_contains_frb_version() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    let expected_frb = tv::FLUTTER_RUST_BRIDGE;
    assert!(
        cargo.contains(expected_frb),
        "Cargo.toml missing FRB version {expected_frb}: {cargo}"
    );
    assert!(cargo.contains("[package]"), "missing [package] section: {cargo}");
    assert!(cargo.contains("demo-crate-dart"), "missing crate name: {cargo}");
    assert!(
        cargo.contains("flutter_rust_bridge"),
        "missing flutter_rust_bridge dep: {cargo}"
    );
    assert!(
        cargo.contains(r#"path = "../../..""#),
        "missing relative path dep: {cargo}"
    );
}

#[test]
fn lib_rs_emits_mirror_struct_per_ir_type() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type(
                "Point",
                vec![
                    make_field("x_coord", TypeRef::Primitive(PrimitiveType::I32), false),
                    make_field("y_coord", TypeRef::Primitive(PrimitiveType::I32), false),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(lib.contains("#[frb(mirror(Point))]"), "missing mirror for Point: {lib}");
    assert!(lib.contains("pub struct Point {"), "missing Point mirror struct: {lib}");
    assert!(lib.contains("pub x_coord: i64"), "x_coord should be i64: {lib}");
    assert!(lib.contains("pub y_coord: i64"), "y_coord should be i64: {lib}");
    assert!(lib.contains("#[frb(mirror(Empty))]"), "missing mirror for Empty: {lib}");
    assert!(lib.contains("pub struct Empty {"), "missing Empty mirror struct: {lib}");
}

#[test]
fn lib_rs_emits_bridge_fn_per_ir_function() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "greet_user".into(),
            rust_path: "demo::greet_user".into(),
            original_rust_path: String::new(),
            params: vec![make_param("user_name", TypeRef::String)],
            return_type: TypeRef::Primitive(PrimitiveType::I32),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    // FRB v2: ordinary public functions need no annotation; bare `#[frb]` is rejected.
    assert!(
        !lib.contains("#[frb]\npub fn"),
        "bare #[frb] on fn is invalid in v2: {lib}"
    );
    assert!(lib.contains("pub fn greet_user"), "missing greet_user fn: {lib}");
    assert!(lib.contains("user_name: String"), "missing user_name param: {lib}");
    assert!(
        lib.contains("demo::greet_user("),
        "should call demo::greet_user via rust_path: {lib}"
    );
}

#[test]
fn lib_rs_async_fn_uses_async_fn_keyword() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "fetch_data".into(),
            rust_path: "demo::fetch_data".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub async fn fetch_data"),
        "missing async fn keyword: {lib}"
    );
}

#[test]
fn lib_rs_result_fn_uses_map_err_to_string() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "parse_input".into(),
            rust_path: "demo::parse_input".into(),
            original_rust_path: String::new(),
            params: vec![make_param("raw", TypeRef::String)],
            return_type: TypeRef::String,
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("Result<String, String>"),
        "missing Result<String, String> return type: {lib}"
    );
    assert!(
        lib.contains(".map_err(|e| e.to_string())"),
        "missing .map_err(|e| e.to_string()): {lib}"
    );
}

#[test]
fn lib_rs_emits_mirror_enum_per_ir_enum() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Status".into(),
            rust_path: "demo::Status".into(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Active".into(),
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
                },
                EnumVariant {
                    serde_untagged: false,
                    name: "Inactive".into(),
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
                },
            ],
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
            has_default: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("#[frb(mirror(Status), unignore)]"),
        "missing mirror for Status: {lib}"
    );
    assert!(lib.contains("pub enum Status {"), "missing Status mirror enum: {lib}");
    assert!(lib.contains("Active,"), "missing Active variant: {lib}");
    assert!(lib.contains("Inactive,"), "missing Inactive variant: {lib}");
}

#[test]
fn build_rs_is_emitted() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let build = find_file(&files, "packages/dart/rust/build.rs").expect("build.rs not found");

    assert!(build.contains("fn main()"), "missing fn main(): {build}");
}

/// The bridge crate emitted at `packages/dart/rust/` is `<source>-dart`, so its cdylib is
/// `lib<source>_dart.dylib`. build.rs embeds a copy of the loader prologue whose candidate
/// filenames are baked in at generation time; passing the *source* crate name as the stem made it
/// search for a library that is never built.
#[test]
fn build_rs_loader_searches_for_the_dart_bridge_cdylib_stem() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let build = find_file(&files, "packages/dart/rust/build.rs").expect("build.rs not found");

    assert!(
        build.contains("'libdemo_crate_dart.dylib'"),
        "build.rs loader must search the _dart-suffixed cdylib: {build}"
    );
    assert!(
        !build.contains("'libdemo_crate.dylib'"),
        "build.rs loader must not search the source crate stem: {build}"
    );
}

#[test]
fn frb_yaml_is_emitted_with_module_name() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let yaml =
        find_file(&files, "packages/dart/rust/flutter_rust_bridge.yaml").expect("flutter_rust_bridge.yaml not found");

    assert!(yaml.contains("rust_root: ."), "missing rust_root: {yaml}");
    assert!(yaml.contains("rust_input: crate"), "missing rust_input: crate: {yaml}");
    assert!(
        yaml.contains("demo_crate_bridge_generated"),
        "missing dart output path with module name: {yaml}"
    );
    assert!(
        !yaml.contains("rust_output:"),
        "v1 rust_output key should not be emitted: {yaml}"
    );
}

#[test]
fn generate_bindings_returns_dart_file_plus_rust_crate_files() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();

    assert_eq!(files.len(), 9, "expected 9 generated files, got {}", files.len());

    let has_dart = files.iter().any(|f| {
        let p = f.path.to_string_lossy().replace('\\', "/");
        p.ends_with(".dart") && !p.contains("rust/")
    });
    assert!(has_dart, "missing Dart wrapper file");

    let has_download_script = files.iter().any(|f| {
        let p = f.path.to_string_lossy().replace('\\', "/");
        p.ends_with("packages/dart/bin/download_libs.dart")
    });
    assert!(has_download_script, "missing Dart native library download script");

    let has_native_loader = files.iter().any(|f| {
        let p = f.path.to_string_lossy().replace('\\', "/");
        p.ends_with("packages/dart/lib/src/native_loader.dart")
    });
    assert!(has_native_loader, "missing shared native-loader helper");
}

fn make_method(name: &str, params: Vec<ParamDef>, return_type: TypeRef, is_async: bool) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async,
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

fn make_trait(name: &str, rust_path: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: rust_path.to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods,
        is_opaque: true,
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

fn make_config_with_bridge(bridge_trait_name: &str) -> ResolvedCrateConfig {
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: bridge_trait_name.to_string(),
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
    config
}

/// A trait with a single synchronous unit-returning method should produce an opaque struct,
/// a trait impl that block_on's the DartFnFuture callback, and a factory function.
#[test]
fn lib_rs_emits_frb_trait_bridge_for_sync_method_trait() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(lib.contains("#[frb(opaque)]"), "missing #[frb(opaque)]: {lib}");
    assert!(
        lib.contains("pub struct ValidatorDartImpl"),
        "missing opaque struct: {lib}"
    );
    assert!(
        lib.contains("DartFnFuture"),
        "missing DartFnFuture callback type: {lib}"
    );
    assert!(lib.contains("validate:"), "missing validate field: {lib}");

    assert!(
        lib.contains("impl demo_crate::Validator for ValidatorDartCallbacks"),
        "missing trait impl: {lib}"
    );
    assert!(lib.contains("fn validate("), "missing validate method: {lib}");
    assert!(lib.contains("block_on"), "missing block_on for async bridging: {lib}");

    assert!(
        lib.contains("pub fn create_validator_dart_impl("),
        "missing factory fn: {lib}"
    );

    assert!(
        !lib.contains("#[frb(mirror(Validator))]"),
        "trait should not be emitted as mirror struct: {lib}"
    );
}

/// A Rust-defaulted trait method must be optional on the Dart side: the callback is
/// nullable in the factory, and an omitted callback reaches the trait's Rust default body.
#[test]
fn lib_rs_trait_bridge_makes_defaulted_method_optional_and_delegates_to_default() {
    let mut capabilities = make_method(
        "capabilities",
        vec![],
        TypeRef::Named("RendererCapabilities".to_string()),
        false,
    );
    capabilities.has_default_impl = true;
    let render_result = make_method(
        "render_result",
        vec![make_param("result", TypeRef::String)],
        TypeRef::String,
        false,
    );
    let trait_def = make_trait("Renderer", "demo_crate::Renderer", vec![render_result, capabilities]);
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
    let config = make_config_with_bridge("Renderer");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains(
            "capabilities: Option<std::sync::Arc<dyn Fn() -> DartFnFuture<RendererCapabilities> + Send + Sync>>,"
        ),
        "defaulted callback field must be optional: {lib}"
    );
    assert!(
        lib.contains("capabilities: Option<impl Fn() -> DartFnFuture<RendererCapabilities> + Send + Sync + 'static>,"),
        "defaulted factory callback must be an optional named callback: {lib}"
    );
    assert!(
        lib.contains("capabilities: capabilities.map(|__cb| std::sync::Arc::new(__cb) as std::sync::Arc<dyn Fn() -> DartFnFuture<RendererCapabilities> + Send + Sync>),"),
        "optional callback must be wrapped only when supplied: {lib}"
    );
    assert!(
        lib.contains("render_result: std::sync::Arc<dyn Fn(String) -> DartFnFuture<String> + Send + Sync>,"),
        "required callback field must stay required: {lib}"
    );
    assert!(
        lib.contains("render_result: impl Fn(String) -> DartFnFuture<String> + Send + Sync + 'static,"),
        "required factory callback must stay required: {lib}"
    );
    assert!(
        lib.contains("let Some(__callback) = self.capabilities.as_ref() else {"),
        "bridge impl must guard the missing optional callback: {lib}"
    );
    assert!(
        lib.contains("return RendererDartCallbacksDefaultCapabilities(Clone::clone(self)).capabilities();"),
        "missing callback must reach the trait's Rust default body through the delegate: {lib}"
    );
    assert!(
        lib.contains("struct RendererDartCallbacksDefaultCapabilities(RendererDartCallbacks);"),
        "default delegate struct missing: {lib}"
    );
    let delegate_impl_start = lib
        .find("impl demo_crate::Renderer for RendererDartCallbacksDefaultCapabilities")
        .expect("default delegate trait impl missing");
    let delegate_impl = &lib[delegate_impl_start..];
    assert!(
        delegate_impl.contains("fn render_result("),
        "delegate must forward required methods through the bridge: {delegate_impl}"
    );
    assert!(
        !delegate_impl.contains("fn capabilities("),
        "delegate must omit the defaulted method so the Rust default body runs: {delegate_impl}"
    );
}

#[test]
fn lib_rs_default_delegate_forwards_mut_owned_and_static_required_methods_safely() {
    let mut capabilities = make_method(
        "capabilities",
        vec![],
        TypeRef::Named("RendererCapabilities".to_string()),
        false,
    );
    capabilities.has_default_impl = true;
    let mut bump = make_method("bump", vec![make_param("delta", TypeRef::String)], TypeRef::Unit, false);
    bump.receiver = Some(ReceiverKind::RefMut);
    let mut consume = make_method("consume", vec![], TypeRef::String, false);
    consume.receiver = Some(ReceiverKind::Owned);
    let mut static_version = make_method("version", vec![], TypeRef::String, false);
    static_version.is_static = true;
    static_version.receiver = None;
    let trait_def = make_trait(
        "Renderer",
        "demo_crate::Renderer",
        vec![
            make_method(
                "render_result",
                vec![make_param("result", TypeRef::String)],
                TypeRef::String,
                false,
            ),
            capabilities,
            bump,
            consume,
            static_version,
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
    let files = DartBackend
        .generate_bindings(&api, &make_config_with_bridge("Renderer"))
        .unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");
    syn::parse_file(lib).expect("generated delegate lib.rs must be syntactically valid Rust");

    let delegate_start = lib
        .find("impl demo_crate::Renderer for RendererDartCallbacksDefaultCapabilities")
        .expect("default delegate trait impl missing");
    let delegate_impl = &lib[delegate_start..];
    assert!(
        delegate_impl.contains("fn bump(&mut self") && delegate_impl.contains("(self.0.bump)("),
        "delegate must dispatch required &mut self methods through the shared wrapper: {delegate_impl}"
    );
    assert!(
        delegate_impl.contains("fn consume(self") && delegate_impl.contains("(self.0.consume)("),
        "delegate must dispatch required owned-self methods through the shared wrapper: {delegate_impl}"
    );
    assert!(
        delegate_impl.contains("fn version() -> String")
            && delegate_impl.contains("<RendererDartCallbacks as demo_crate::Renderer>::version()"),
        "delegate static forwarder must not pass self.0 as an argument: {delegate_impl}"
    );
    assert!(
        lib.contains("fn version() -> String {\n        unimplemented!("),
        "required static trait function must have a receiver-free stub instead of &self: {lib}"
    );
    assert!(
        !lib.contains("version: Option<")
            && !lib.contains("version: std::sync::Arc<dyn Fn")
            && !lib.contains("version: impl Fn"),
        "static trait methods must stay out of the callback factory surface: {lib}"
    );
}

#[test]
fn lib_rs_trait_bridge_supports_defaulted_methods_of_every_receiver_and_shape() {
    let mut async_default = make_method("async_default", vec![], TypeRef::String, true);
    async_default.has_default_impl = true;
    let mut fallible_default = make_method("fallible_default", vec![], TypeRef::String, true);
    fallible_default.has_default_impl = true;
    fallible_default.error_type = Some("Error".to_string());

    let mut mut_default = make_method("mut_default", vec![], TypeRef::String, false);
    mut_default.has_default_impl = true;
    mut_default.receiver = Some(ReceiverKind::RefMut);
    let mut owned_default = make_method("owned_default", vec![], TypeRef::String, false);
    owned_default.has_default_impl = true;
    owned_default.receiver = Some(ReceiverKind::Owned);
    let mut static_default = make_method("static_default", vec![], TypeRef::String, false);
    static_default.has_default_impl = true;
    static_default.is_static = true;
    static_default.receiver = None;
    let mut borrowed_default = make_method(
        "borrowed_default",
        vec![],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
    );
    borrowed_default.has_default_impl = true;
    borrowed_default.returns_ref = true;

    let trait_def = make_trait(
        "Renderer",
        "demo_crate::Renderer",
        vec![
            make_method(
                "render_result",
                vec![make_param("result", TypeRef::String)],
                TypeRef::String,
                false,
            ),
            async_default,
            fallible_default,
            mut_default,
            owned_default,
            static_default,
            borrowed_default,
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
    let files = DartBackend
        .generate_bindings(&api, &make_config_with_bridge("Renderer"))
        .unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");
    syn::parse_file(lib).expect("generated shape lib.rs must be syntactically valid Rust");

    assert!(
        lib.contains("async_default: Option<std::sync::Arc<dyn Fn() -> DartFnFuture<String> + Send + Sync>>,"),
        "async defaulted method must be an optional callback: {lib}"
    );
    assert!(
        lib.contains("fallible_default: Option<std::sync::Arc<dyn Fn() -> DartFnFuture<String> + Send + Sync>>,"),
        "fallible defaulted method must be an optional callback: {lib}"
    );
    assert!(
        lib.contains("async_default: Option<impl Fn() -> DartFnFuture<String> + Send + Sync + 'static>,"),
        "async defaulted factory parameter must be optional: {lib}"
    );
    assert!(
        lib.contains("let Some(__callback) = self.async_default.as_ref() else {")
            && lib
                .contains("return RendererDartCallbacksDefaultAsyncDefault(Clone::clone(self)).async_default().await;"),
        "async defaulted method must guard and await the optional fallback: {lib}"
    );
    assert!(
        lib.contains("async fn async_default(&self) -> String {")
            && lib.contains("fallible_default(&self) -> demo_crate::Result<String>"),
        "async and fallible defaulted methods must keep their trait shapes: {lib}"
    );
    for name in ["mut_default", "owned_default"] {
        assert!(
            lib.contains(&format!("{name}: Option<std::sync::Arc<dyn Fn"))
                && lib.contains(&format!("{name}: Option<impl Fn")),
            "defaulted method `{name}` must be an optional callback and factory parameter: {lib}"
        );
    }
    assert!(
        lib.contains("fn mut_default(&mut self) -> String {")
            && lib.contains("return RendererDartCallbacksDefaultMutDefault(Clone::clone(self)).mut_default();"),
        "`&mut self` default must be overridable and fall back to the Rust default: {lib}"
    );
    assert!(
        lib.contains("fn owned_default(self) -> String {")
            && lib.contains("return RendererDartCallbacksDefaultOwnedDefault(self).owned_default();"),
        "owned-`self` default must be overridable and fall back to the Rust default: {lib}"
    );
    for name in ["static_default", "borrowed_default"] {
        assert!(
            !lib.contains(&format!("{name}: Option<")) && !lib.contains(&format!("fn {name}(")),
            "unbridgeable defaulted method `{name}` must be omitted so the Rust default runs: {lib}"
        );
    }
    assert!(
        lib.contains("DefaultAsyncDefault") && lib.contains("DefaultFallibleDefault"),
        "delegates for every supported defaulted shape must be emitted: {lib}"
    );
}

#[test]
fn lib_rs_type_alias_and_plugin_bridges_support_defaulted_optional_callbacks() {
    let mut capabilities = make_method("capabilities", vec![], TypeRef::String, false);
    capabilities.has_default_impl = true;
    let required = make_method(
        "render_result",
        vec![make_param("result", TypeRef::String)],
        TypeRef::String,
        false,
    );
    let mut trait_def = make_trait("Renderer", "demo_crate::Renderer", vec![required, capabilities]);
    trait_def.super_traits = vec!["Plugin".to_string()];
    let plugin_def = make_trait("Plugin", "demo_crate::plugins::Plugin", vec![]);
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def, plugin_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Renderer".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: None,
        register_fn: None,
        unregister_fn: None,
        clear_fn: None,
        type_alias: Some("RendererHandle".to_string()),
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
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");
    syn::parse_file(lib).expect("generated type_alias/plugin lib.rs must be syntactically valid Rust");

    assert!(
        lib.contains("capabilities: Option<impl Fn() -> DartFnFuture<String> + Send + Sync + 'static>,"),
        "type_alias factory optional callback must use Option<impl Fn>: {lib}"
    );
    assert!(
        lib.contains("capabilities: capabilities.map(|__cb| std::sync::Arc::new(__cb) as std::sync::Arc<dyn Fn() -> DartFnFuture<String> + Send + Sync>),"),
        "type_alias factory must box optional callback when supplied: {lib}"
    );
    assert!(
        lib.contains("impl demo_crate::plugins::Plugin for RendererDartImplDefaultCapabilities")
            || lib.contains("impl demo_crate::plugins::Plugin for RendererDartCallbacksDefaultCapabilities"),
        "default delegate for a Plugin super-trait must forward plugin lifecycle: {lib}"
    );
    assert!(
        lib.contains("RendererDartCallbacksDefaultCapabilities") || lib.contains("RendererDartImplDefaultCapabilities"),
        "default delegate must exist for type_alias/plugin bridge: {lib}"
    );
}

/// Sync trait methods wait on Dart callback futures runtime-safely instead of calling
/// `Runtime::block_on` inside whichever Tokio runtime invoked the core.
#[test]
fn lib_rs_trait_bridge_waits_on_callbacks_runtime_safely() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("fn alef_dart_block_on<F>(future: F) -> F::Output"),
        "runtime-safe wait helper missing: {lib}"
    );
    assert!(
        lib.contains("tokio::runtime::Handle::try_current()")
            && lib.contains("handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread"),
        "helper must detect the current runtime flavor: {lib}"
    );
    assert!(
        lib.contains("tokio::task::block_in_place(||")
            && lib.contains("alef_dart_wait_on_widened_stack(move || alef_dart_runtime().block_on(future))"),
        "multi-thread and current-thread waits must run on a widened scoped thread: {lib}"
    );
    assert!(
        lib.contains("std::thread::Builder::new()\n            .stack_size(DART_RUNTIME_STACK_SIZE_BYTES)\n            .spawn_scoped(scope, f)"),
        "scoped wait thread must carry the widened stack size: {lib}"
    );
    assert!(
        lib.contains("Err(_) => alef_dart_runtime().block_on(future)"),
        "no-runtime wait must drive the shared runtime directly: {lib}"
    );
    assert!(
        lib.contains("alef_dart_block_on(__fut)"),
        "generated sync trait method must call the runtime-safe wait: {lib}"
    );
    assert!(
        !lib.contains("alef_dart_runtime().block_on(__fut)"),
        "generated sync trait method must not call Runtime::block_on directly: {lib}"
    );
}

/// A trait with an async method should still produce the same structure (async-to-sync via block_on).
#[test]
fn lib_rs_emits_frb_trait_bridge_for_async_method_trait() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "extract_text",
            vec![make_param("data", TypeRef::Bytes)],
            TypeRef::String,
            true,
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
    let config = make_config_with_bridge("OcrBackend");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(lib.contains("#[frb(opaque)]"), "missing #[frb(opaque)]: {lib}");
    assert!(
        lib.contains("pub struct OcrBackendDartImpl"),
        "missing opaque struct: {lib}"
    );
    assert!(
        lib.contains("DartFnFuture<String>"),
        "missing DartFnFuture<String>: {lib}"
    );
    assert!(lib.contains("extract_text:"), "missing extract_text field: {lib}");

    assert!(
        lib.contains("pub fn create_ocr_backend_dart_impl("),
        "missing factory fn: {lib}"
    );

    assert!(
        lib.contains("impl demo_crate::OcrBackend for OcrBackendDartCallbacks"),
        "missing trait impl: {lib}"
    );
    assert!(
        lib.contains("#[async_trait::async_trait]"),
        "async trait must use async_trait macro: {lib}"
    );
    assert!(
        lib.contains(".await"),
        "async method must await the DartFnFuture: {lib}"
    );
    assert!(lib.contains("fn extract_text("), "missing extract_text impl: {lib}");
}

#[test]
fn lib_rs_trait_bridge_preserves_excluded_named_type_contract_via_json_bridge() {
    let mut extract = make_method(
        "extract_bytes",
        vec![make_param("content", TypeRef::Bytes)],
        TypeRef::Named("HiddenDocument".to_string()),
        true,
    );
    extract.error_type = Some("Error".to_string());
    let render = make_method(
        "render",
        vec![make_param("doc", TypeRef::Named("HiddenDocument".to_string()))],
        TypeRef::String,
        true,
    );
    let trait_def = make_trait(
        "DocumentExtractor",
        "demo_crate::DocumentExtractor",
        vec![extract, render],
    );
    let mut excluded_type_paths = ::std::collections::BTreeMap::new();
    excluded_type_paths.insert(
        "HiddenDocument".to_string(),
        "demo_crate::types::hidden::HiddenDocument".to_string(),
    );
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths,
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("DocumentExtractor");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub struct HiddenDocumentBridge"),
        "missing opaque JSON carrier for excluded type: {lib}"
    );
    assert!(
        lib.contains("extract_bytes: std::sync::Arc<dyn Fn(Vec<u8>) -> DartFnFuture<HiddenDocumentBridge>"),
        "excluded return must use its bridge carrier: {lib}"
    );
    assert!(
        lib.contains("render: std::sync::Arc<dyn Fn(HiddenDocumentBridge) -> DartFnFuture<String>"),
        "excluded param must use its bridge carrier: {lib}"
    );
    assert!(
        lib.contains("serde_json::from_str(&__ret_bridge.json)"),
        "excluded return must deserialize explicitly: {lib}"
    );
    assert!(
        lib.contains("HiddenDocumentBridge { json: serde_json::to_string(&doc)"),
        "excluded param must serialize explicitly: {lib}"
    );
    assert!(
        !lib.contains("DartFnFuture<ExtractionResult>"),
        "excluded bridge must not substitute another DTO: {lib}"
    );
}

/// When the bridge config sets `register_fn` + `registry_getter`, the codegen
/// must emit a `pub fn register_<trait>(...) -> Result<(), String>` forwarder
/// that wraps the user's `{Trait}DartImpl` in `Arc::new(...)` and inserts it
/// into the configured registry. FRB auto-bridges this `pub fn` for Dart.
#[test]
fn lib_rs_emits_register_forwarder_when_register_fn_configured() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "supports_language",
            vec![make_param("lang", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("demo_crate::plugins::registry::get_ocr_backend_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),
        unregister_fn: Some("unregister_ocr_backend".to_string()),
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
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub fn register_ocr_backend(impl_: OcrBackendDartImpl) -> Result<(), String>"),
        "missing register forwarder signature: {lib}"
    );
    assert!(
        lib.contains("pub field0: std::sync::Arc<dyn OcrBackend + Send + Sync>"),
        "opaque wrapper must hold Arc<dyn Trait>: {lib}"
    );
    assert!(
        lib.contains("demo_crate::plugins::registry::get_ocr_backend_registry()"),
        "register forwarder must call the configured registry getter: {lib}"
    );
    assert!(
        lib.contains("registry.register(impl_.field0).map_err(|e| e.to_string())"),
        "register forwarder must register the Arc and stringify errors: {lib}"
    );

    assert!(
        lib.contains("pub fn unregister_ocr_backend(name: String) -> Result<(), String>"),
        "missing unregister forwarder signature: {lib}"
    );
    assert!(
        lib.contains("registry.remove(&name).map_err(|e| e.to_string())"),
        "unregister forwarder must call registry.remove(&name) and stringify errors: {lib}"
    );
}

#[test]
fn lib_rs_skips_ordinary_lifecycle_functions_when_trait_bridge_manages_them() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "supports_language",
            vec![make_param("lang", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let register_fn = FunctionDef {
        name: "register_ocr_backend".to_string(),
        rust_path: "demo_crate::register_ocr_backend".to_string(),
        original_rust_path: String::new(),
        params: vec![make_param("backend", TypeRef::Named("OcrBackend".to_string()))],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        error_type: Some("Error".to_string()),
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
    };
    let unregister_fn = FunctionDef {
        name: "unregister_ocr_backend".to_string(),
        rust_path: "demo_crate::unregister_ocr_backend".to_string(),
        original_rust_path: String::new(),
        params: vec![make_param("name", TypeRef::String)],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        error_type: Some("Error".to_string()),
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
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![register_fn, unregister_fn],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("demo_crate::plugins::registry::get_ocr_backend_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),
        unregister_fn: Some("unregister_ocr_backend".to_string()),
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

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub fn register_ocr_backend(impl_: OcrBackendDartImpl) -> Result<(), String>"),
        "trait bridge register forwarder must remain visible: {lib}"
    );
    assert!(
        !lib.contains("pub fn register_ocr_backend(backend: OcrBackend)"),
        "ordinary wrapper must not expose a bare trait parameter: {lib}"
    );
    assert_eq!(
        lib.match_indices("pub fn register_ocr_backend(").count(),
        1,
        "register lifecycle function must be emitted only by the trait bridge: {lib}"
    );
    assert_eq!(
        lib.match_indices("pub fn unregister_ocr_backend(").count(),
        1,
        "unregister lifecycle function must be emitted only by the trait bridge: {lib}"
    );
}

/// When `register_fn` is unset, no forwarder is emitted — the bridge keeps
/// only the wrapper struct, trait impl, and factory.
#[test]
fn lib_rs_does_not_emit_register_forwarder_without_register_fn() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        !lib.contains("pub fn register_"),
        "no register forwarder should be emitted when register_fn is unset: {lib}"
    );
    assert!(
        !lib.contains("pub fn unregister_"),
        "no unregister forwarder should be emitted when unregister_fn is unset: {lib}"
    );
}

/// `register_extra_args` must be appended to the `registry.register(arc)` call.
#[test]
fn lib_rs_register_forwarder_appends_register_extra_args() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Validator".to_string(),
        super_trait: None,
        registry_getter: Some("demo_crate::plugins::registry::get_validator_registry".to_string()),
        register_fn: Some("register_validator".to_string()),
        unregister_fn: None,
        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: Some("0".to_string()),
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("registry.register(impl_.field0, 0)"),
        "register forwarder must append register_extra_args: {lib}"
    );
}

/// When `clear_fn` and `registry_getter` are both set, the codegen must emit a
/// `pub fn clear_*() -> Result<(), String>` Rust-side forwarder.  FRB auto-bridges
/// it so Dart sees it as `Future<void> clearXxxs()`.
#[test]
fn lib_rs_emits_clear_forwarder_when_clear_fn_configured() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "supports_language",
            vec![make_param("lang", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("demo_crate::plugins::registry::get_ocr_backend_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),
        unregister_fn: Some("unregister_ocr_backend".to_string()),
        clear_fn: Some("clear_ocr_backends".to_string()),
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
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub fn clear_ocr_backends() -> Result<(), String>"),
        "missing clear forwarder signature: {lib}"
    );
    assert!(
        lib.contains("demo_crate::plugins::ocr_backend::clear_ocr_backends().map_err(|e| e.to_string())"),
        "clear forwarder must call the configured public host function: {lib}"
    );
    assert!(
        !lib.contains("registry.clear()"),
        "clear forwarder must not bypass host recovery semantics: {lib}"
    );
}

/// When `clear_fn` is unset, no clear forwarder is emitted.
#[test]
fn lib_rs_does_not_emit_clear_forwarder_without_clear_fn() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        !lib.contains("pub fn clear_"),
        "no clear forwarder should be emitted when clear_fn is unset: {lib}"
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
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        cargo.contains("license = \"Apache-2.0\""),
        "Cargo.toml must include license field; got:\n{cargo}"
    );
}

#[test]
fn cargo_toml_license_defaults_to_mit_when_scaffold_absent() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        cargo.contains("license = \"MIT\""),
        "Cargo.toml must default license to MIT when scaffold config is absent; got:\n{cargo}"
    );
}

#[test]
fn cargo_toml_does_not_include_anyhow_without_trait_bridges() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        !cargo.contains("anyhow"),
        "Cargo.toml must not list anyhow when no trait bridges are configured (unused dep); got:\n{cargo}"
    );
}

#[test]
fn cargo_toml_does_not_include_anyhow_with_trait_bridges() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "extract_text",
            vec![make_param("data", TypeRef::Bytes)],
            TypeRef::String,
            false,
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
    let config = make_config_with_bridge("OcrBackend");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        !cargo.contains("anyhow"),
        "Cargo.toml must not list anyhow even with trait bridges (lib.rs never uses it); got:\n{cargo}"
    );
    assert!(
        cargo.contains("tokio"),
        "Cargo.toml must list tokio for trait bridges: {cargo}"
    );
    assert!(
        cargo.contains("async-trait"),
        "Cargo.toml must list async-trait for trait bridges: {cargo}"
    );
}

#[test]
fn cargo_toml_does_not_include_serde_json() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        !cargo.contains("serde_json"),
        "Cargo.toml must not list serde_json (unused dep); got:\n{cargo}"
    );
}

/// When a function name appears in `[crates.dart].stub_methods`, the generated
/// bridge fn body must be replaced with `unimplemented!()` rather than attempting
/// argument conversion. The function signature (params + return type) must still
/// be emitted so the FRB codegen can see the function.
#[test]
fn lib_rs_stub_methods_emits_unimplemented_body() {
    let toml = r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.dart]
stub_methods = ["process_bytes_batch"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![
            FunctionDef {
                name: "process_bytes_batch".into(),
                rust_path: "demo::process_bytes_batch".into(),
                original_rust_path: String::new(),
                params: vec![make_param("items", TypeRef::Vec(Box::new(TypeRef::Bytes)))],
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
            },
            FunctionDef {
                name: "greet".into(),
                rust_path: "demo::greet".into(),
                original_rust_path: String::new(),
                params: vec![make_param("name", TypeRef::String)],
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
            },
        ],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub fn process_bytes_batch"),
        "stub fn must still be emitted: {lib}"
    );
    assert!(
        lib.contains("unimplemented!"),
        "stub fn body must contain unimplemented!(): {lib}"
    );
    assert!(
        !lib.contains("demo::process_bytes_batch("),
        "stub fn must NOT call the core fn: {lib}"
    );

    assert!(lib.contains("pub fn greet"), "non-stub fn must still be emitted: {lib}");
    assert!(lib.contains("demo::greet("), "non-stub fn must call core fn: {lib}");
}

/// Opaque method param: `Named` with `is_ref = true` must borrow the converted value
/// so the core method signature `fn process(&self, config: &ProcessConfig)` is satisfied.
#[test]
fn opaque_method_named_param_with_is_ref_passes_by_reference() {
    let mut config_param = make_param("config", TypeRef::Named("ProcessConfig".to_string()));
    config_param.is_ref = true;

    let mut process = make_method(
        "process",
        vec![config_param],
        TypeRef::Named("ProcessResult".to_string()),
        false,
    );
    process.error_type = Some("Error".to_string());

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type("ProcessConfig", vec![make_field("language", TypeRef::String, false)]),
            make_type("ProcessResult", vec![make_field("output", TypeRef::String, false)]),
            make_opaque_type("LanguageRegistry", vec![process]),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("transmute::<&ProcessConfig, &demo::ProcessConfig>(&config)"),
        "is_ref Named param must be passed by reference (transmute &ref) to the core call: {lib}"
    );
    assert!(
        !lib.contains("transmute::<ProcessConfig, demo::ProcessConfig>(config)"),
        "is_ref Named param must NOT be passed by owned transmute: {lib}"
    );
}

/// A struct field that is `sanitized: true` with `ty: TypeRef::String` and `core_wrapper:
/// CoreWrapper::Cow` (i.e. a `Cow<'static, str>` field sanitized because the type resolver
/// resolved `str` → `Named("str")` before sanitize_unknown_types replaced it with `String`) must
/// emit `v.<field>.into()` in the `From<Mirror> for Core` impl — NOT `Default::default()`.
///
/// Regression test for: `ProcessConfig::language` silently dropped converting mirror to core.
#[test]
fn sanitized_string_cow_field_roundtrips_in_from_mirror_to_core_impl() {
    let mut language_field = make_field("language", TypeRef::String, false);
    language_field.sanitized = true;
    language_field.core_wrapper = CoreWrapper::Cow;

    let config_type = TypeDef {
        name: "ProcessConfig".to_string(),
        rust_path: "demo_crate::ProcessConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![language_field],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: false,
        has_default: true,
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

    let process_fn = FunctionDef {
        name: "process".to_string(),
        params: vec![make_param("config", TypeRef::Named("ProcessConfig".to_string()))],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        error_type: None,
        doc: String::new(),
        sanitized: false,
        return_sanitized: false,
        rust_path: "demo_crate::process".to_string(),
        original_rust_path: String::new(),
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![config_type],
        functions: vec![process_fn],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("language: v.language.into()"),
        "sanitized String+Cow field must emit v.language.into() in From<Mirror> for Core, got:\n{lib}"
    );
    assert!(
        !lib.contains("language: Default::default()"),
        "sanitized String+Cow field must NOT emit Default::default() for language:\n{lib}"
    );
}

/// Opaque method param: `Vec<String>` with `is_ref = true` must be bridged to `&[&str]`
/// (collect to `Vec<&str>` then auto-coerce at the call site).
#[test]
fn opaque_method_vec_string_param_with_is_ref_bridges_to_str_slice() {
    let mut names_param = make_param("names", TypeRef::Vec(Box::new(TypeRef::String)));
    names_param.is_ref = true;
    names_param.vec_inner_is_ref = true;

    let ensure = make_method("ensure_languages", vec![names_param], TypeRef::Unit, false);
    let mut ensure_with_error = ensure;
    ensure_with_error.error_type = Some("Error".to_string());

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("DownloadManager", vec![ensure_with_error])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("names.iter().map(|s| s.as_str()).collect::<Vec<_>>()"),
        "is_ref Vec<String> param must be bridged to &[&str] via iter().map(as_str).collect: {lib}"
    );
    assert!(
        !lib.contains("ensure_languages(names)"),
        "is_ref Vec<String> param must not be passed as raw Vec<String>: {lib}"
    );
}

/// A trait surfaced via `trait_bridges` whose methods return another trait by name must NOT
/// produce a `From<Trait> for SourceTrait` mirror-to-core impl. Trait types cannot be constructed
/// with `{}`, so the emitted block would fail to compile (E0574 "expected struct, variant or
/// union type, found trait"). The dart backend iterates `types_needing_from_impl` to emit those
/// impls and must filter out `is_trait`/`is_opaque` entries — the seed set includes trait-bridge
/// return-type names so a bare membership check is insufficient.
#[test]
fn trait_bridge_return_type_does_not_emit_from_impl_for_trait() {
    let factory = make_method("make_visitor", vec![], TypeRef::Named("MyVisitor".to_string()), false);
    let trait_def = make_trait("MyFactory", "demo_crate::MyFactory", vec![factory]);
    let visitor_trait = make_trait("MyVisitor", "demo_crate::MyVisitor", vec![]);

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def, visitor_trait],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("MyFactory");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        !lib.contains("impl From<MyVisitor>"),
        "must not emit `impl From<MyVisitor>` for a trait type: {lib}"
    );
    assert!(
        !lib.contains("demo_crate::MyVisitor {}"),
        "must not construct a trait with `{{}}` literal: {lib}"
    );
}

/// A field that is sanitized down to `TypeRef::String` because its real core type is
/// not in the API surface (e.g. `Option<BoundingBox>` mirrored as `Option<String>`,
/// `core_wrapper = None`) must use `Default::default()` in the From<Mirror> for Core
/// impl. Only the `core_wrapper == Cow` case is safely round-trippable via `.into()`,
/// because that's the genuine `Cow<'static, str>`-extracted-as-String case.
#[test]
fn sanitized_string_non_cow_field_falls_back_to_default_in_from_mirror_to_core_impl() {
    let mut bounding_box_field = make_field("bounding_box", TypeRef::String, true);
    bounding_box_field.sanitized = true;
    bounding_box_field.core_wrapper = CoreWrapper::None;

    let annotation_type = TypeDef {
        name: "PdfAnnotation".to_string(),
        rust_path: "demo_crate::PdfAnnotation".to_string(),
        original_rust_path: String::new(),
        fields: vec![bounding_box_field],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: false,
        has_default: true,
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

    let process_fn = FunctionDef {
        name: "process".to_string(),
        params: vec![make_param("annotation", TypeRef::Named("PdfAnnotation".to_string()))],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        error_type: None,
        doc: String::new(),
        sanitized: false,
        return_sanitized: false,
        rust_path: "demo_crate::process".to_string(),
        original_rust_path: String::new(),
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![annotation_type],
        functions: vec![process_fn],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("bounding_box: Default::default()"),
        "sanitized String field with core_wrapper=None must emit Default::default(): {lib}"
    );
    assert!(
        !lib.contains("bounding_box: v.bounding_box.map(Into::into)"),
        "sanitized String field with core_wrapper=None must NOT emit .map(Into::into): {lib}"
    );
    assert!(
        !lib.contains("bounding_box: v.bounding_box.into()"),
        "sanitized String field with core_wrapper=None must NOT emit .into(): {lib}"
    );
}

fn make_field_with_doc(name: &str, ty: TypeRef, optional: bool, doc: &str) -> FieldDef {
    let mut f = make_field(name, ty, optional);
    f.doc = doc.to_string();
    f
}

#[test]
fn mirror_struct_field_with_rustdoc_emits_triple_slash_above_field() {
    let mut ty = make_type(
        "Article",
        vec![make_field_with_doc(
            "title",
            TypeRef::String,
            false,
            "Headline of the article.",
        )],
    );
    ty.doc = String::new();

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("    /// Headline of the article.\n    pub title:"),
        "field rustdoc must sit directly above its `pub title:` line: {lib}"
    );
}

#[test]
fn mirror_struct_with_rustdoc_emits_triple_slash_above_attribute() {
    let mut ty = make_type("Article", vec![make_field("title", TypeRef::String, false)]);
    ty.doc = "Top-level news article.\nUsed by the article extractor.".to_string();

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("/// Top-level news article.\n/// Used by the article extractor.\n#[frb(mirror(Article))]"),
        "type-level rustdoc must precede #[frb(mirror(...))] attribute, one line per source line: {lib}"
    );
}

#[test]
fn mirror_struct_without_rustdoc_omits_doc_comments() {
    let ty = make_type("Plain", vec![make_field("value", TypeRef::String, false)]);

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    let mirror_start = lib.find("#[frb(mirror(Plain))]").expect("mirror attr missing");
    let mirror_end = lib[mirror_start..].find('}').unwrap() + mirror_start;
    let mirror_block = &lib[mirror_start..mirror_end];
    assert!(
        !mirror_block.contains("///"),
        "Plain mirror block must contain no `///` lines when no rustdoc is present: {mirror_block}"
    );
}

#[test]
fn mirror_enum_unit_variants_emit_rustdoc_per_variant() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "AssetCategory".into(),
            rust_path: "demo::AssetCategory".into(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Document".into(),
                    fields: vec![],
                    doc: "PDF, Word, and similar document files.".to_string(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
                EnumVariant {
                    serde_untagged: false,
                    name: "Image".into(),
                    fields: vec![],
                    doc: "Raster or vector image files.".to_string(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
            ],
            methods: vec![],
            doc: "Classification of downloaded assets.".to_string(),
            cfg: None,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("/// Classification of downloaded assets.\n#[frb(mirror(AssetCategory), unignore)]"),
        "enum-level rustdoc must precede #[frb(mirror(AssetCategory))]: {lib}"
    );
    assert!(
        lib.contains("    /// PDF, Word, and similar document files.\n    Document,"),
        "unit-variant rustdoc must sit directly above the variant: {lib}"
    );
    assert!(
        lib.contains("    /// Raster or vector image files.\n    Image,"),
        "unit-variant rustdoc must sit directly above the variant: {lib}"
    );
}

#[test]
fn mirror_enum_data_variant_field_emits_rustdoc() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "AuthConfig".into(),
            rust_path: "demo::AuthConfig".into(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                serde_untagged: false,
                name: "Bearer".into(),
                fields: vec![make_field_with_doc(
                    "token",
                    TypeRef::String,
                    false,
                    "OAuth bearer token.",
                )],
                doc: "Bearer-token authentication.".to_string(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            }],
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
            has_default: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("    /// Bearer-token authentication.\n    Bearer {"),
        "data-variant rustdoc must sit directly above the variant header: {lib}"
    );
    assert!(
        lib.contains("        /// OAuth bearer token.\n        token:"),
        "data-variant field rustdoc must sit directly above the field: {lib}"
    );
}

#[test]
fn mirror_multi_line_rustdoc_emits_one_triple_slash_per_line() {
    let mut ty = make_type("MultiDoc", vec![make_field("v", TypeRef::String, false)]);
    ty.doc = "First line.\n\nSecond line after a blank.".to_string();

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("/// First line.\n///\n/// Second line after a blank.\n#[frb(mirror(MultiDoc))]"),
        "blank lines in rustdoc must round-trip as `///` (no trailing space): {lib}"
    );
}

/// Regression test: a sanitized `Vec<Vec<String>>` enum variant field (emitted when the core
/// type is `Vec<(String, String)>` — homogeneous tuple pairs) must use the tuple-pair form
/// `vec![a.to_string(), b.to_string()]`, NOT `serde_json::to_string(&e)`.
///
/// Surfaced in sample_markup's `NodeContent::MetadataBlock { entries: Vec<Vec<String>> }` after alef
/// v0.18.2 introduced the same fix for the Java backend but left the Dart backend broken.
#[test]
fn sanitized_vec_vec_string_enum_field_uses_tuple_pair_conversion() {
    let mut entries_field = make_field(
        "entries",
        TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(TypeRef::String)))),
        false,
    );
    entries_field.sanitized = true;

    let enum_def = EnumDef {
        is_non_exhaustive: false,
        name: "NodeContent".into(),
        rust_path: "demo_crate::NodeContent".into(),
        original_rust_path: String::new(),
        variants: vec![EnumVariant {
            serde_untagged: false,
            name: "MetadataBlock".into(),
            fields: vec![entries_field],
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
        }],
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
        has_default: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        ..Default::default()
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![enum_def],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("vec![a.to_string(), b.to_string()]"),
        "Vec<Vec<String>> sanitized field must use tuple-pair conversion, got:\n{lib}"
    );
    assert!(
        !lib.contains("serde_json::to_string(&e)"),
        "Vec<Vec<String>> sanitized field must NOT fall back to JSON serialization, got:\n{lib}"
    );
}

/// An opaque wrapper whose core re-export is gated out on the Android x86_64
/// emulator (via `not(all(target_os = "android", target_arch = "x86_64"))`)
/// must still emit the wrapper on that triple: the core crate provides a
/// crate-root stub there, and FRB's `frb_generated.rs` references the wrapper
/// (`crate::LlmBackend`) unconditionally. Inheriting the exclusion verbatim
/// made the wrapper vanish on Android x86_64 → `E0433`/`E0412`.
#[test]
fn opaque_wrapper_cfg_widens_to_include_android_x86_64() {
    let new_method = make_method("new", vec![], TypeRef::Unit, false);
    let mut llm = make_opaque_type("LlmBackend", vec![new_method]);
    llm.cfg = Some(
        r#"all(feature = "ner-llm", not(target_arch = "wasm32"), not(all(target_os = "android", target_arch = "x86_64")))"#
            .to_string(),
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![llm],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        !lib.contains(r#"not(all(target_os = "android", target_arch = "x86_64"))"#),
        "opaque wrapper cfg must drop the android-x86_64 exclusion so the wrapper \
         exists on that triple (core provides a stub there), got:\n{lib}"
    );
    assert!(
        lib.contains(r#"#[cfg(all(feature = "ner-llm", not(target_arch = "wasm32")))]"#),
        "widened wrapper cfg must keep the feature and wasm32 gates, got:\n{lib}"
    );
    assert!(
        lib.contains("#[frb(opaque)]"),
        "wrapper struct must still be emitted: {lib}"
    );
}

/// Every synchronous trait callback used to spawn a 32 MiB OS thread and build a fresh Tokio
/// runtime per call. One process-wide runtime with the 16 MiB worker stack replaces it, the same
/// way the Rustler bridge does (issue #1046).
#[test]
fn trait_callbacks_share_one_process_wide_runtime() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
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
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("fn alef_dart_runtime() -> &'static tokio::runtime::Runtime"),
        "the generated crate must expose the shared runtime helper:\n{lib}"
    );
    assert_eq!(
        lib.matches("tokio::runtime::Builder::new_multi_thread()").count(),
        1,
        "the shared runtime must be built exactly once:\n{lib}"
    );
    assert!(
        lib.contains(".thread_stack_size(DART_RUNTIME_STACK_SIZE_BYTES)"),
        "the shared runtime must keep the widened worker stack:\n{lib}"
    );
    assert!(
        lib.contains("alef_dart_block_on(__fut)"),
        "a sync trait callback must drive the shared runtime helper:\n{lib}"
    );
    assert!(
        !lib.contains("Builder::new_current_thread()"),
        "a trait callback must not build a runtime per call:\n{lib}"
    );
    assert_eq!(
        lib.matches("std::thread::Builder::new()").count(),
        1,
        "only the shared widened wait helper may spawn a scoped thread, not each callback:\n{lib}"
    );
    assert!(
        lib.contains(".stack_size(DART_RUNTIME_STACK_SIZE_BYTES)"),
        "the scoped wait thread must reuse the widened stack constant:\n{lib}"
    );
    assert!(
        !lib.contains("VISITOR_BLOCK_ON_STACK_SIZE_BYTES"),
        "the per-call widened thread must be gone:\n{lib}"
    );
}
