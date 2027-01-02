use super::*;

#[test]
fn test_error_types() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ValidationError".to_string(),
            rust_path: "test_lib::ValidationError".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "InvalidInput".to_string(),
                    error_code: None,
                    fields: vec![],
                    doc: "Invalid input provided".to_string(),
                    message_template: Some("invalid input".to_string()),
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "OutOfRange".to_string(),
                    error_code: None,
                    fields: vec![],
                    doc: "Value out of range".to_string(),
                    message_template: Some("value out of range".to_string()),
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                },
            ],
            doc: "Validation errors".to_string(),
            methods: vec![],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("ValidationError"),
        "the emitted bindings must name the declared error type; got:\n{content}"
    );
}

#[test]
fn test_opaque_type() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "OpaqueHandle".to_string(),
            rust_path: "test_lib::OpaqueHandle".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
            is_clone: true,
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
            doc: "An opaque handle".to_string(),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(content.contains("Arc"));
    assert!(content.contains("WasmOpaqueHandle"));
}

#[test]
fn test_opaque_type_configured_in_config() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Language".to_string(),
            rust_path: "test_lib::Language".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
            is_clone: true,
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
            doc: "Opaque language type".to_string(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![FunctionDef {
            name: "get_language".to_string(),
            rust_path: "test_lib::get_language".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "name".to_string(),
                ty: TypeRef::String,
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
            return_type: TypeRef::Named("Language".to_string()),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: "Get language by name".to_string(),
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

    let mut config = make_config();
    config
        .opaque_types
        .insert("Language".to_string(), "test_lib::Language".to_string());

    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("pub struct WasmLanguage"),
        "WasmLanguage struct must be emitted for opaque return type"
    );
    assert!(
        content.contains("pub(crate) inner: Arc"),
        "WasmLanguage must wrap Arc<core::Language>"
    );
    assert!(
        content.contains("pub fn get_language"),
        "get_language function must be present"
    );
    assert!(
        content.contains("WasmLanguage"),
        "get_language should return or work with WasmLanguage"
    );
}

#[test]
fn test_opaque_type_filter_simple_newtype_not_excluded() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Language".to_string(),
            rust_path: "test_lib::Language".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
            is_clone: true,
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
            doc: "Simple opaque language type".to_string(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![FunctionDef {
            name: "get_language".to_string(),
            rust_path: "test_lib::get_language".to_string(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::Named("Language".to_string()),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: "Get default language".to_string(),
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

    let mut config = make_config();
    config
        .opaque_types
        .insert("Language".to_string(), "test_lib::Language".to_string());

    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed for simple newtype opaque");
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("pub struct WasmLanguage"),
        "WasmLanguage wrapper struct must be emitted for simple newtype opaque (no generics in path)"
    );
}

#[test]
fn test_opaque_type_filter_generic_path_excluded() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Handler".to_string(),
            rust_path: "test_lib::Handler".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
            is_clone: true,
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
            doc: "Generic opaque handler".to_string(),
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

    let mut config = make_config();
    config.opaque_types.insert(
        "Handler".to_string(),
        "std::sync::Arc<std::sync::Mutex<dyn test_lib::Handler>>".to_string(),
    );

    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        !content.contains("pub struct WasmHandler"),
        "WasmHandler wrapper struct must NOT be emitted for generic-path opaque (contains '<')"
    );
}

#[test]
fn test_exclude_functions() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![
            FunctionDef {
                name: "public_func".to_string(),
                rust_path: "test_lib::public_func".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Public function".to_string(),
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
                name: "hidden_func".to_string(),
                rust_path: "test_lib::hidden_func".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Hidden function".to_string(),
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

    let mut config = make_config();
    if let Some(wasm_cfg) = &mut config.wasm {
        wasm_cfg.exclude_functions = vec!["hidden_func".to_string()];
    }

    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(content.contains("pub fn public_func"));

    assert!(
        !content.contains("pub fn hidden_func"),
        "excluded function should not be in output"
    );
}

#[test]
fn test_exclude_types() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "PublicType".to_string(),
                rust_path: "test_lib::PublicType".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("field", TypeRef::String, false)],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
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
                doc: "Public type".to_string(),
                cfg: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_variant_wrapper: false,
                has_lifetime_params: false,
                has_private_fields: false,
                private_fields: Vec::new(),
                version: Default::default(),
            },
            TypeDef {
                name: "HiddenType".to_string(),
                rust_path: "test_lib::HiddenType".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("secret", TypeRef::String, false)],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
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
                doc: "Hidden type".to_string(),
                cfg: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_variant_wrapper: false,
                has_lifetime_params: false,
                has_private_fields: false,
                private_fields: Vec::new(),
                version: Default::default(),
            },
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

    let mut config = make_config();
    if let Some(wasm_cfg) = &mut config.wasm {
        wasm_cfg.exclude_types = vec!["HiddenType".to_string()];
    }

    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(content.contains("pub struct WasmPublicType"));

    assert!(
        !content.contains("WasmHiddenType"),
        "excluded type should not be in output"
    );
}

#[test]
fn async_typed_config_omits_unused_input_dto_without_hiding_public_wrapper() {
    let backend = WasmBackend;
    let mut max_pages = make_field("max_pages", TypeRef::Primitive(PrimitiveType::U32), false);
    max_pages.serde_rename = Some("maxPages".to_string());
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ExtractionConfig".to_string(),
            rust_path: "test_lib::ExtractionConfig".to_string(),
            fields: vec![max_pages],
            is_clone: true,
            has_default: true,
            has_serde: true,
            ..TypeDef::default()
        }],
        functions: vec![FunctionDef {
            name: "extract".to_string(),
            rust_path: "test_lib::extract".to_string(),
            params: vec![ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("ExtractionConfig".to_string()),
                ..ParamDef::default()
            }],
            is_async: true,
            error_type: Some("TestError".to_string()),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generate_bindings failed");
    let content = &files[0].content;

    assert!(
        content.contains("pub struct WasmExtractionConfig"),
        "the public typed wrapper must remain exported:\n{content}"
    );
    assert!(
        content.contains("config: Option<AlefOptionalWasmExtractionConfig>"),
        "the async entry point must consume the public typed wrapper:\n{content}"
    );
    assert!(
        !content.contains("pub struct ExtractionConfigInput"),
        "an input DTO unused by the generated entry point must not be emitted:\n{content}"
    );
}

#[test]
fn test_exclude_fields_removes_wasm_struct_field() {
    let backend = WasmBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ServerConfig".to_string(),
            rust_path: "test_lib::ServerConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("host", TypeRef::String, false),
                make_field("enable_http_trace", TypeRef::Primitive(PrimitiveType::Bool), false),
            ],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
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

    let mut config = make_config();
    if let Some(wasm_cfg) = &mut config.wasm {
        wasm_cfg
            .exclude_fields
            .insert("ServerConfig".to_string(), vec!["enable_http_trace".to_string()]);
    }

    let files = backend.generate_bindings(&api, &config).unwrap();
    let content = &files[0].content;

    assert!(content.contains("pub struct WasmServerConfig"), "content: {content}");
    assert!(content.contains("host: String"), "content: {content}");
    assert!(
        !content.contains("enable_http_trace"),
        "excluded wasm field must be absent from struct and conversions: {content}"
    );
}

#[test]
fn test_cfg_gated_struct_field_omitted_when_wasm_feature_inactive() {
    let backend = WasmBackend;
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ServerConfig".to_string(),
            rust_path: "test_lib::ServerConfig".to_string(),
            fields: vec![
                make_field("host", TypeRef::String, false),
                make_cfg_field(
                    "telemetry",
                    TypeRef::Primitive(PrimitiveType::Bool),
                    false,
                    r#"feature = "telemetry""#,
                ),
            ],
            is_clone: true,
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = backend
        .generate_bindings(&api, &make_config_with_wasm_features(&[]))
        .expect("generate_bindings failed");
    let content = &files[0].content;

    assert!(content.contains("pub struct WasmServerConfig"), "content: {content}");
    assert!(content.contains("host: String"), "content: {content}");
    assert!(
        !content.contains("telemetry"),
        "inactive cfg field must be omitted from WASM bindings: {content}"
    );
    assert!(
        !content.contains("..Default::default()"),
        "inactive cfg field must not force default-spread conversion when the core feature is inactive: {content}"
    );
}

#[test]
fn test_cfg_gated_struct_field_included_when_wasm_feature_active() {
    let backend = WasmBackend;
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ServerConfig".to_string(),
            rust_path: "test_lib::ServerConfig".to_string(),
            fields: vec![
                make_field("host", TypeRef::String, false),
                make_cfg_field(
                    "telemetry",
                    TypeRef::Primitive(PrimitiveType::Bool),
                    false,
                    r#"feature = "telemetry""#,
                ),
            ],
            is_clone: true,
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = backend
        .generate_bindings(&api, &make_config_with_wasm_features(&["telemetry"]))
        .expect("generate_bindings failed");
    let content = &files[0].content;

    assert!(content.contains("telemetry: bool"), "content: {content}");
    assert!(
        content.contains("pub fn new(host: String, telemetry: bool) -> WasmServerConfig"),
        "active cfg field must be included in the constructor: {content}"
    );
    assert!(
        content.contains("pub fn telemetry(&self) -> bool"),
        "active cfg field must get a getter: {content}"
    );
    assert!(
        content.contains("pub fn set_telemetry(&mut self, value: bool)"),
        "active cfg field must get a setter: {content}"
    );
    assert!(
        content.contains("telemetry: val.telemetry"),
        "active cfg field must be included in conversions: {content}"
    );
    assert!(
        !content.contains(r#"#[cfg(feature = "telemetry")]"#),
        "active cfg field must not depend on a separate binding-crate feature gate: {content}"
    );
}

#[test]
fn test_wasm_visitor_bridge_produces_visitor_struct() {
    use alef::backends::wasm::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_wasm(
        "SyntaxWalker",
        vec![make_method_wasm("visit_node", TypeRef::Unit, false, true)],
    );
    let bridge_cfg = make_visitor_bridge_cfg_wasm("SyntaxWalker", "SyntaxWalker");
    let api = make_api_wasm();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("WasmSyntaxWalkerBridge"),
        "WASM visitor bridge struct must be named Wasm{{TraitName}}Bridge"
    );
    assert!(
        code.code
            .contains("impl my_lib::SyntaxWalker for WasmSyntaxWalkerBridge"),
        "WASM visitor bridge must implement the trait"
    );
}
