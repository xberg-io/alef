// Test module: diagnostic output to stdout/stderr is expected here. ~keep
#![allow(clippy::print_stdout, clippy::print_stderr)]

use super::*;

/// Regression test: struct fields with `Option<T>` must be emitted as `Option<T>` in constructor
/// signatures, not as bare `T`. This applies to any `T`: `Option<u64>`, `Option<String>`, etc.
#[test]
fn test_option_fields_in_constructor_signature() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "OptionalFieldsType".to_string(),
            rust_path: "test_lib::OptionalFieldsType".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("opt_u64", TypeRef::Primitive(PrimitiveType::U64), true),
                make_field("opt_string", TypeRef::String, true),
                make_field("opt_duration", TypeRef::Duration, true),
                make_field("required_u32", TypeRef::Primitive(PrimitiveType::U32), false),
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
            doc: "Type with optional fields".to_string(),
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
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings failed");

    let lib_rs = files
        .iter()
        .find(|f| f.path.ends_with("lib.rs"))
        .expect("lib.rs not generated");

    assert!(
        lib_rs.content.contains("pub fn new("),
        "Constructor should exist; content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("opt_u64: Option<u64>"),
        "Parameter opt_u64 must be Option<u64>, not bare u64; content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("opt_string: Option<String>"),
        "Parameter opt_string must be Option<String>, not bare String; content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("opt_duration: Option<u64>"),
        "Parameter opt_duration must be Option<u64>, not bare u64; content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("required_u32: u32"),
        "Parameter required_u32 must be u32 (not optional); content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("opt_u64=None") || lib_rs.content.contains("opt_u64 = None"),
        "Optional field opt_u64 should default to None; content:\n{}",
        lib_rs.content
    );
}

/// Test for Option fields on has_default types (the actual bug case in sample_crawler).
#[test]
fn test_option_fields_on_has_default_type() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ConfigWithDefaults".to_string(),
            rust_path: "test_lib::ConfigWithDefaults".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U64), true),
                make_field("request_timeout", TypeRef::Primitive(PrimitiveType::U64), true),
                make_field("name", TypeRef::String, false),
            ],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_default: true,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: "Config with defaults".to_string(),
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
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings failed");

    let lib_rs = files
        .iter()
        .find(|f| f.path.ends_with("lib.rs"))
        .expect("lib.rs not generated");

    println!("Generated lib.rs for has_default type:\n{}\n", lib_rs.content);

    assert!(
        lib_rs.content.contains("timeout: Option<u64>"),
        "Parameter timeout must be Option<u64> for has_default type; content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("request_timeout: Option<u64>"),
        "Parameter request_timeout must be Option<u64> for has_default type; content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("timeout=None") || lib_rs.content.contains("timeout = None"),
        "Optional field timeout should default to None; content:\n{}",
        lib_rs.content
    );
}

#[test]
fn test_has_default_struct_delegates_binding_default_to_core_default() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "CrawlConfig".to_string(),
                rust_path: "test_lib::CrawlConfig".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("max_depth", TypeRef::Primitive(PrimitiveType::U32), true)],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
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
                doc: "Crawl config".to_string(),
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
                name: "UrlExtractionConfig".to_string(),
                rust_path: "test_lib::UrlExtractionConfig".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("crawl", TypeRef::Named("CrawlConfig".to_string()), false)],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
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
                doc: "URL config".to_string(),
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

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generate_bindings failed");
    let lib_rs = files
        .iter()
        .find(|f| f.path.ends_with("lib.rs"))
        .expect("lib.rs not generated");
    let content = &lib_rs.content;

    let struct_start = content
        .find("pub struct UrlExtractionConfig")
        .expect("UrlExtractionConfig struct must be emitted");
    let derive_start = content[..struct_start]
        .rfind("#[derive")
        .expect("UrlExtractionConfig derive block must be emitted");
    let derive_window = &content[derive_start..struct_start];
    assert!(
        !derive_window.contains("Default"),
        "UrlExtractionConfig must not derive field-level Default; content:\n{content}"
    );
    assert!(
        content.contains("impl Default for UrlExtractionConfig"),
        "UrlExtractionConfig must emit a delegating Default impl; content:\n{content}"
    );
    assert!(
        content.contains("<test_lib::UrlExtractionConfig as Default>::default().into()"),
        "Default impl must delegate to the core type; content:\n{content}"
    );
}

/// Test for Option fields on has_default types WITH serde_rename.
#[test]
fn test_option_fields_with_serde_rename_on_has_default() {
    let backend = Pyo3Backend;

    let mut timeout_field = make_field("timeout", TypeRef::Primitive(PrimitiveType::U64), true);
    timeout_field.serde_rename = Some("timeout_ms".to_string());

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "RequestOptions".to_string(),
            rust_path: "test_lib::RequestOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![timeout_field, make_field("name", TypeRef::String, false)],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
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
            doc: "Request options".to_string(),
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
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings failed");

    let lib_rs = files
        .iter()
        .find(|f| f.path.ends_with("lib.rs"))
        .expect("lib.rs not generated");

    println!(
        "Generated lib.rs for has_default type with serde_rename:\n{}\n",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("timeout_ms: Option<u64>"),
        "Parameter timeout_ms must be Option<u64> even with serde_rename; content:\n{}",
        lib_rs.content
    );

    assert!(
        lib_rs.content.contains("timeout_ms=None") || lib_rs.content.contains("timeout_ms = None"),
        "Optional field timeout_ms should default to None; content:\n{}",
        lib_rs.content
    );
}

#[test]
fn test_has_default_struct_with_nested_struct_field_accepts_none() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "PreprocessingOptions".to_string(),
                rust_path: "test_lib::PreprocessingOptions".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("normalize", TypeRef::Primitive(PrimitiveType::Bool), false)],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
                has_stripped_cfg_fields: false,
                is_return_type: false,
                serde_rename_all: None,
                has_serde: false,
                serde_container_default: false,
                serde_deserialization: Default::default(),
                serde_container_conversion: Default::default(),
                super_traits: vec![],
                doc: "Preprocessing options".to_string(),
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
                name: "ParseOptions".to_string(),
                rust_path: "test_lib::ParseOptions".to_string(),
                original_rust_path: String::new(),
                fields: vec![
                    make_field(
                        "preprocessing",
                        TypeRef::Named("PreprocessingOptions".to_string()),
                        false,
                    ),
                    make_field("format", TypeRef::String, false),
                ],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
                has_stripped_cfg_fields: false,
                is_return_type: false,
                serde_rename_all: None,
                has_serde: false,
                serde_container_default: false,
                serde_deserialization: Default::default(),
                serde_container_conversion: Default::default(),
                super_traits: vec![],
                doc: "Conversion options".to_string(),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "Failed to generate bindings: {}", result.unwrap_err());

    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("preprocessing: Option<PreprocessingOptions>"),
        "Parameter 'preprocessing' must be Option<PreprocessingOptions> to accept None; content:\n{}",
        content
    );

    assert!(
        content.contains("preprocessing=None") || content.contains("preprocessing = None"),
        "Parameter 'preprocessing' should default to None; content:\n{}",
        content
    );

    assert!(
        content.contains("preprocessing.unwrap_or_else(|| Self::default().preprocessing)"),
        "Assignment must use unwrap_or_else fallback; content:\n{}",
        content
    );
}

#[test]
fn test_options_field_bridge_field_not_duplicated_when_cfg_force_restored() {
    let backend = Pyo3Backend;

    let mut visitor_field = make_field(
        "visitor",
        TypeRef::Optional(Box::new(TypeRef::Named("VisitorHandle".to_string()))),
        true,
    );
    visitor_field.cfg = Some("feature = \"visitor\"".to_string());

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "VisitorHandle".to_string(),
                rust_path: "test_lib::VisitorHandle".to_string(),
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
                doc: String::new(),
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
                name: "ParseOptions".to_string(),
                rust_path: "test_lib::ParseOptions".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("format", TypeRef::String, false), visitor_field],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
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
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "SyntaxWalker".to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,
        unregister_fn: None,
        clear_fn: None,
        type_alias: Some("VisitorHandle".to_string()),
        param_name: Some("visitor".to_string()),
        register_extra_args: None,
        exclude_languages: vec![],
        bind_via: alef::core::config::BridgeBinding::OptionsField,
        options_type: Some("ParseOptions".to_string()),
        options_field: Some("visitor".to_string()),
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    }]);

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "Failed to generate bindings: {}", result.unwrap_err());

    let files = result.unwrap();
    let content = &files[0].content;

    let conversion_options_block = content
        .split("impl ParseOptions")
        .nth(1)
        .expect("ParseOptions impl block must exist");
    let constructor_body = conversion_options_block
        .split("pub fn new(")
        .nth(1)
        .and_then(|s| s.split(") -> Self").next())
        .expect("ParseOptions::new param list must exist");

    let visitor_param_count = constructor_body.matches("visitor:").count();
    assert_eq!(
        visitor_param_count, 1,
        "ParseOptions::new must declare `visitor:` exactly once, found {} in:\n{}",
        visitor_param_count, constructor_body
    );
}
