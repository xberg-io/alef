use super::trait_bridge_methods::ocr_config_with_bulk_skipped_bytes;
use super::*;

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

#[test]
fn test_gen_trait_bridge_produces_non_empty_output_for_plugin_pattern() {
    let method = make_method_def("process", vec![], TypeRef::String, false, true, false);
    let trait_def = make_trait_def("TextBackend", "my_lib::TextBackend", vec![method]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "TextBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("my_lib::get_ocr_registry".to_string()),
        register_fn: Some("register_text_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = make_api_surface();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "my_lib",
        "Error",
        "Error::from({msg})",
        &api,
        &[],
    )
    .expect("trait bridge generation should succeed");

    assert!(!code.code.is_empty(), "gen_trait_bridge must produce non-empty output");
    assert!(
        code.code.contains("PyTextBackendBridge"),
        "output should define the bridge wrapper struct"
    );
    assert!(
        code.imports.iter().any(|i| i.contains("pyo3::prelude")),
        "output should import pyo3 prelude"
    );
    assert!(
        code.code.contains("fn process"),
        "output should include the trait method"
    );
}

#[test]
fn test_gen_trait_bridge_wrapper_struct_has_required_fields() {
    let method = make_method_def("run", vec![], TypeRef::Unit, false, true, false);
    let trait_def = make_trait_def("Worker", "my_lib::Worker", vec![method]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Worker".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_workers".to_string()),
        register_fn: Some("register_worker".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = make_api_surface();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "my_lib",
        "Error",
        "Error::from({msg})",
        &api,
        &[],
    )
    .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("inner: std::sync::Arc<Py<PyAny>>"),
        "wrapper struct must hold the Python handle behind an `Arc`, so an async method can move \
         it into `spawn_blocking` without taking the GIL on the runtime thread"
    );
    assert!(
        code.code.contains("cached_name: String"),
        "wrapper struct must hold cached_name"
    );
}

#[test]
fn test_gen_trait_bridge_generates_registration_fn_when_configured() {
    let method = make_method_def("infer", vec![], TypeRef::String, false, true, false);
    let trait_def = make_trait_def("InferenceBackend", "my_lib::InferenceBackend", vec![method]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "InferenceBackend".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_inference_registry".to_string()),
        register_fn: Some("register_inference_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = make_api_surface();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "my_lib",
        "Error",
        "Error::from({msg})",
        &api,
        &[],
    )
    .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("fn register_inference_backend"),
        "should generate registration function with configured name"
    );
    assert!(
        code.code.contains("#[pyfunction]"),
        "registration function should carry #[pyfunction] attribute"
    );
}

#[test]
fn test_gen_trait_bridge_with_sync_and_async_required_methods() {
    let sync_method = make_method_def(
        "validate",
        vec![],
        TypeRef::Primitive(PrimitiveType::Bool),
        false,
        false,
        false,
    );
    let async_method = make_method_def("process", vec![], TypeRef::String, true, true, false);
    let trait_def = make_trait_def(
        "HybridBackend",
        "my_lib::HybridBackend",
        vec![sync_method, async_method],
    );
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "HybridBackend".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_hybrid_registry".to_string()),
        register_fn: Some("register_hybrid_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = make_api_surface();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "my_lib",
        "Error",
        "Error::from({msg})",
        &api,
        &[],
    )
    .expect("trait bridge generation should succeed");

    assert!(!code.code.is_empty(), "output must not be empty");
    assert!(
        code.code.contains("fn validate"),
        "sync method should be present in trait impl"
    );
    assert!(
        code.code.contains("fn process"),
        "async method should be present in trait impl"
    );
    assert!(
        code.code.contains("spawn_blocking"),
        "async method body should use spawn_blocking"
    );
    assert!(
        code.code.contains("\"validate\"") || code.code.contains("\"process\""),
        "registration fn should validate required method names"
    );
}
/// A post-processor's `should_process` receives `ExtractionConfig`, whose bulk `tessdata_bytes`
/// lives in its nested `ocr: Option<OcrConfig>`. A direct-only helper would miss it and the whole
/// language payload would still be cloned per document; the bridge must compose the nested helper
/// into one for the outer config (#1050, #1052 item 3).
#[test]
fn pyo3_bridge_reaches_nested_bulk_bytes_when_rebuilding_a_host_config() {
    let mut api = make_api_surface();
    api.types.push(ocr_config_with_bulk_skipped_bytes());
    api.types.push(TypeDef {
        name: "ExtractionConfig".to_string(),
        rust_path: "my_lib::ExtractionConfig".to_string(),
        fields: vec![
            make_field("force_ocr", TypeRef::Primitive(PrimitiveType::Bool), false),
            make_field(
                "ocr",
                TypeRef::Optional(Box::new(TypeRef::Named("OcrConfig".to_string()))),
                false,
            ),
        ],
        has_serde: true,
        has_default: true,
        is_trait: false,
        ..make_trait_def("ExtractionConfig", "my_lib::ExtractionConfig", vec![])
    });
    let trait_def = make_trait_def(
        "PostProcessor",
        "my_lib::PostProcessor",
        vec![make_method_def(
            "should_process",
            vec![make_param_def(
                "config",
                TypeRef::Named("ExtractionConfig".to_string()),
                true,
            )],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
            false,
            true,
        )],
    );
    let bridge_cfg = make_bridge_cfg("PostProcessor");

    let output = alef::backends::pyo3::trait_bridge::gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "my_lib",
        "Error",
        "Error::from({msg})",
        &api,
        &[],
    )
    .expect("trait bridge generation should succeed");
    let code = &output.code;

    assert!(
        code.contains("fn __alef_py_post_processor_bridge_extraction_config_host_param"),
        "the outer config must get a host-facing helper:\n{code}"
    );
    assert!(
        code.contains("ocr: value.ocr.as_ref().map(|v| __alef_py_post_processor_bridge_ocr_config_host_param(v))"),
        "the nested config must go through its own helper:\n{code}"
    );
    assert!(
        code.contains("tessdata_bytes: Default::default(),"),
        "the nested bulk field must be defaulted:\n{code}"
    );
    assert!(
        code.contains("ExtractionConfig::from(__alef_py_post_processor_bridge_extraction_config_host_param(config))"),
        "the sync callback must use the outer helper:\n{code}"
    );
    assert!(
        !code.contains("ocr: value.ocr.clone()"),
        "the nested payload must not be cloned:\n{code}"
    );
}

fn wire_schema_bridge_api() -> ApiSurface {
    let doc = TypeDef {
        name: "Doc".to_string(),
        rust_path: "my_lib::Doc".to_string(),
        has_serde: true,
        has_default: true,
        serde_rename_all: Some("camelCase".to_string()),
        fields: vec![
            FieldDef {
                name: "model_id".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
            FieldDef {
                name: "global".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let trait_def = make_trait_def(
        "DocService",
        "my_lib::DocService",
        vec![
            make_method_def("build", vec![], TypeRef::Named("Doc".to_string()), false, true, false),
            make_method_def(
                "build_async",
                vec![],
                TypeRef::Named("Doc".to_string()),
                true,
                true,
                false,
            ),
        ],
    );
    let mut api = make_api_surface();
    api.types.push(trait_def);
    api.types.push(doc);
    api
}

fn wire_schema_bridge_config(output_dir: &std::path::Path) -> ResolvedCrateConfig {
    let mut config = make_config();
    config.replace_trait_bridges(vec![make_bridge_cfg("DocService")]);
    config
        .output_paths
        .insert("python".to_string(), output_dir.to_path_buf());
    config
}

fn generated_lib(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    Pyo3Backend
        .generate_bindings(api, config)
        .expect("generate pyo3 bindings")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("generated pyo3 lib.rs")
        .content
}

#[test]
fn dto_returning_bridge_uses_self_contained_module_wire_schema_symbols() {
    let temporary_directory = tempfile::tempdir().expect("tempdir");
    let binding_directory = temporary_directory.path().join("test-lib-py");
    std::fs::create_dir_all(binding_directory.join("src")).expect("create binding src");
    std::fs::write(
        binding_directory.join("Cargo.toml"),
        "[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    )
    .expect("write binding Cargo.toml");
    let config = wire_schema_bridge_config(&binding_directory.join("src"));
    let lib = generated_lib(&wire_schema_bridge_api(), &config);

    syn::parse_file(&lib).expect("generated bindings must parse as Rust");
    assert!(lib.contains("PyDocServiceBridge"), "{lib}");
    assert_eq!(
        lib.matches("struct __AlefAlias").count(),
        1,
        "the alias helper must be emitted exactly once:\n{lib}"
    );
    assert_eq!(
        lib.matches("fn __alef_apply_aliases(").count(),
        1,
        "the alias helper function must be emitted exactly once:\n{lib}"
    );
    assert_eq!(
        lib.matches("const __ALEF_WIRE_DOC:").count(),
        1,
        "the DTO wire schema const must be emitted exactly once:\n{lib}"
    );
    assert_eq!(
        lib.matches("__alef_apply_aliases(&mut json_value, __ALEF_WIRE_DOC);")
            .count(),
        2,
        "sync and async DTO returns must both call the emitted schema helper:\n{lib}"
    );
}

#[test]
fn dto_returning_bridge_without_crate_serde_emits_no_dangling_wire_schema_symbols() {
    let temporary_directory = tempfile::tempdir().expect("tempdir");
    let binding_directory = temporary_directory.path().join("test-lib-py");
    std::fs::create_dir_all(binding_directory.join("src")).expect("create binding src");
    std::fs::write(
        binding_directory.join("Cargo.toml"),
        "[dependencies]\npyo3 = \"0.29\"\n",
    )
    .expect("write binding Cargo.toml");
    let config = wire_schema_bridge_config(&binding_directory.join("src"));
    let lib = generated_lib(&wire_schema_bridge_api(), &config);

    syn::parse_file(&lib).expect("generated bindings must parse as Rust");
    assert!(lib.contains("PyDocServiceBridge"), "control: {lib}");
    assert!(
        !lib.contains("__ALEF_WIRE_DOC") && !lib.contains("__alef_apply_aliases"),
        "a crate without serde must not reference unemitted wire-schema symbols:\n{lib}"
    );
}

/// Regression (#1124): a mut-writeback bridge's `&mut` DTO parameter must seed the module-level
/// `__ALEF_WIRE_*` schema consts (and apply them in the writeback fallback) just like a callback
/// return DTO, so renamed fields survive the host's dataclass/mapping round-trip.
#[test]
fn mut_writeback_dto_bridge_emits_schema_in_module_output() {
    let temporary_directory = tempfile::tempdir().expect("tempdir");
    let binding_directory = temporary_directory.path().join("test-lib-py");
    std::fs::create_dir_all(binding_directory.join("src")).expect("create binding src");
    std::fs::write(
        binding_directory.join("Cargo.toml"),
        "[dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    )
    .expect("write binding Cargo.toml");

    let doc = TypeDef {
        name: "Document".to_string(),
        rust_path: "my_lib::Document".to_string(),
        has_serde: true,
        has_default: true,
        serde_rename_all: Some("camelCase".to_string()),
        fields: vec![FieldDef {
            name: "model_id".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut param = make_param_def("document", TypeRef::Named("Document".to_string()), true);
    param.is_mut = true;
    let trait_def = make_trait_def(
        "DocProcessor",
        "my_lib::DocProcessor",
        vec![make_method_def(
            "process",
            vec![param],
            TypeRef::Unit,
            true,
            true,
            false,
        )],
    );
    let mut api = make_api_surface();
    api.types.push(trait_def);
    api.types.push(doc);

    let mut config = make_config();
    config.replace_trait_bridges(vec![make_bridge_cfg("DocProcessor")]);
    config
        .output_paths
        .insert("python".to_string(), binding_directory.join("src"));
    let lib = generated_lib(&api, &config);

    syn::parse_file(&lib).expect("generated bindings must parse as Rust");
    assert!(
        lib.contains("fn __alef_py_to_json_ready"),
        "the recursive helper must be emitted for trait bridges:\n{lib}"
    );
    assert_eq!(
        lib.matches("const __ALEF_WIRE_DOCUMENT:").count(),
        1,
        "the writeback DTO schema const must be emitted once:\n{lib}"
    );
    assert!(
        lib.contains(r#"__AlefAlias { rust: "model_id", wire: "modelId", kind: __AlefKind::Leaf, nested: &[] }"#),
        "renamed writeback fields must be remapped:\n{lib}"
    );
    assert_eq!(
        lib.matches("__alef_apply_aliases(&mut json_value, __ALEF_WIRE_DOCUMENT);")
            .count(),
        1,
        "the module writeback fallback must apply the DTO schema:\n{lib}"
    );
    assert!(
        lib.contains("serde_json::from_value::<my_lib::Document>(json_value)"),
        "the writeback must deserialize the remapped value:\n{lib}"
    );
}
