use super::*;

#[test]
fn cargo_toml_uses_dart_specific_extra_dependencies() {
    let api = ApiSurface {
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
                    is_non_exhaustive: false,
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
                    is_non_exhaustive: false,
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
    let resolver =
        find_file(&files, "packages/dart/lib/src/library_resolver_io.dart").expect("library resolver not found");

    assert!(
        resolver.contains("'libdemo_crate_dart.dylib'"),
        "the loader must search the _dart-suffixed cdylib: {resolver}"
    );
    assert!(
        !resolver.contains("'libdemo_crate.dylib'"),
        "the loader must not search the source crate stem: {resolver}"
    );
}

#[test]
fn frb_yaml_is_emitted_with_module_name() {
    let api = ApiSurface {
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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

    assert_eq!(files.len(), 11, "expected 11 generated files, got {}", files.len());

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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        delegate_impl.contains("fn bump(&mut self")
            && delegate_impl.contains("demo_crate::Renderer::bump(&mut self.0, "),
        "delegate must forward required &mut self methods to the wrapper: {delegate_impl}"
    );
    assert!(
        delegate_impl.contains("fn consume(self") && delegate_impl.contains("demo_crate::Renderer::consume(self.0"),
        "delegate must forward required owned-self methods to the wrapper: {delegate_impl}"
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

/// Carried and lossless storage copies every field with `Clone::clone`, `Copy` ones included, so
/// the generated crate must allow the lint that rejects that.
#[test]
fn lib_rs_allows_cloning_copy_fields() {
    let files = DartBackend
        .generate_bindings(&ApiSurface::default(), &make_config())
        .unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(lib.contains("    clippy::clone_on_copy,\n"), "{lib}");
}
