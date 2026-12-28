use super::*;

#[test]
fn lib_rs_struct_with_tagged_enum_field_serializes_to_json() {
    let payload = EnumDef {
        is_non_exhaustive: false,
        name: "Payload".to_string(),
        rust_path: "demo::Payload".to_string(),
        original_rust_path: String::new(),
        variants: vec![EnumVariant {
            is_non_exhaustive: false,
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        publish: None,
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
