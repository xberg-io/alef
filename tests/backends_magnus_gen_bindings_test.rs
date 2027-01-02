// Test module: diagnostic output to stdout/stderr is expected here. ~keep
#![allow(clippy::print_stdout, clippy::print_stderr)]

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
        name: name.to_string(),
        ty,
        optional,
        ..FieldDef::default()
    }
}

/// Helper to create a basic ResolvedCrateConfig with Ruby enabled.
fn make_config() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"
"#,
    )
}

#[test]
fn excluded_ruby_function_param_bridge_emits_no_wrapper_reference() {
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Listener".to_string(),
            rust_path: "test_lib::Listener".to_string(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "on_event".to_string(),
                return_type: TypeRef::Unit,
                receiver: Some(ReceiverKind::Ref),
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![FunctionDef {
            name: "run".to_string(),
            rust_path: "test_lib::run".to_string(),
            params: vec![ParamDef {
                name: "listener".to_string(),
                ty: TypeRef::Named("ListenerHandle".to_string()),
                ..Default::default()
            }],
            return_type: TypeRef::Unit,
            ..Default::default()
        }],
        ..Default::default()
    };
    let mut bridge = alef::core::config::TraitBridgeConfig {
        trait_name: "Listener".to_string(),
        type_alias: Some("ListenerHandle".to_string()),
        param_name: Some("listener".to_string()),
        ..Default::default()
    };
    let generate = |bridge: alef::core::config::TraitBridgeConfig| {
        let mut config = make_config();
        config.replace_trait_bridges(vec![bridge]);
        MagnusBackend
            .generate_bindings(&api, &config)
            .expect("generate magnus bindings")
            .into_iter()
            .find(|file| file.path.ends_with("lib.rs"))
            .expect("generated magnus lib.rs")
            .content
    };

    let active = generate(bridge.clone());
    assert!(
        active.contains("RbListenerBridge") && active.contains("fn run"),
        "the control must exercise the function-param wrapper emitter:\n{active}"
    );

    bridge.exclude_languages = vec!["magnus".to_string()];
    let excluded = generate(bridge);
    assert!(
        !excluded.contains("RbListenerBridge"),
        "an excluded bridge must leave no Ruby wrapper reference behind:\n{excluded}"
    );
}

#[test]
fn test_basic_generation() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), true),
                make_field("backend", TypeRef::String, false),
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
            doc: "Extraction configuration".to_string(),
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
            name: "process".to_string(),
            rust_path: "test_lib::process".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "input".to_string(),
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
                },
                ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("Config".to_string()),
                    optional: true,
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
                },
            ],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: Some("ProcessError".to_string()),
            doc: "Process input with config".to_string(),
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Backend".to_string(),
            rust_path: "test_lib::Backend".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Tesseract".to_string(),
                    fields: vec![],
                    doc: "Tesseract OCR".to_string(),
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
                    name: "PaddleOcr".to_string(),
                    fields: vec![],
                    doc: "PaddleOCR backend".to_string(),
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
            doc: "Available backends".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");

    let files = result.unwrap();
    assert!(!files.is_empty(), "Should generate at least one file");

    let file_names: Vec<String> = files.iter().map(|f| f.path.to_string_lossy().to_string()).collect();
    assert!(
        file_names.iter().any(|f| f.contains("lib.rs")),
        "Should generate lib.rs file"
    );

    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        content.contains("magnus::wrap") || content.contains("magnus::TypedData"),
        "Should contain the TypedData wrapping attribute"
    );
    assert!(
        content.contains("IntoValue"),
        "Should contain IntoValue trait implementation"
    );
    assert!(
        content.contains("TryConvert"),
        "Should contain TryConvert trait implementation"
    );
    assert!(
        content.contains("TryConvertOwned"),
        "Should contain TryConvertOwned marker trait"
    );

    assert!(content.contains("struct Config"), "Should generate Config struct");

    assert!(content.contains("enum Backend"), "Should generate Backend enum");
    assert!(content.contains("Tesseract"), "Should contain Tesseract variant");
    assert!(content.contains("PaddleOcr"), "Should contain PaddleOcr variant");

    assert!(content.contains("process"), "Should contain process function");
}

#[test]
fn test_type_mapping() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Numbers".to_string(),
            rust_path: "test_lib::Numbers".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("u32_val", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("i64_val", TypeRef::Primitive(PrimitiveType::I64), false),
                make_field("string_val", TypeRef::String, true),
                make_field("vec_val", TypeRef::Vec(Box::new(TypeRef::String)), false),
                make_field("option_val", TypeRef::Optional(Box::new(TypeRef::String)), true),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(content.contains("struct Numbers"), "Should generate Numbers struct");

    assert!(
        content.contains("magnus::wrap") || content.contains("magnus::TypedData"),
        "Should have the TypedData wrapping attribute"
    );
}

#[test]
fn test_enum_generation() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Status".to_string(),
            rust_path: "test_lib::Status".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Pending".to_string(),
                    fields: vec![],
                    doc: "Pending status".to_string(),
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
                    name: "Processing".to_string(),
                    fields: vec![],
                    doc: "Processing status".to_string(),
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
                    name: "Complete".to_string(),
                    fields: vec![],
                    doc: "Complete status".to_string(),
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
            doc: "Processing status".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(content.contains("enum Status"), "Should generate Status enum");
    assert!(content.contains("Pending"), "Should contain Pending variant");
    assert!(content.contains("Processing"), "Should contain Processing variant");
    assert!(content.contains("Complete"), "Should contain Complete variant");

    assert!(
        content.contains("impl magnus::IntoValue for Status"),
        "Should implement IntoValue for enum"
    );
    assert!(
        content.contains("impl magnus::TryConvert for Status"),
        "Should implement TryConvert for enum"
    );

    assert!(content.contains("to_symbol"), "Should convert to Ruby symbols");
}

/// Regression: a Ruby caller passing a bare variant name for an internally-tagged enum
/// (e.g. `"disabled"`) must round-trip. The previous fallback chain only tried the raw
/// string and a quoted JSON string, both of which a `#[serde(tag = ...)]` enum rejects.
/// The constructor must also try the tagged form `{"<tag>": name}`.
#[test]
fn test_internally_tagged_enum_constructor_wraps_bare_string() {
    let backend = MagnusBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "VlmFallbackPolicy".to_string(),
            rust_path: "test_lib::VlmFallbackPolicy".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Disabled".to_string(),
                    fields: vec![],
                    doc: String::new(),
                    is_default: true,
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
                    name: "OnLowQuality".to_string(),
                    fields: vec![make_field(
                        "quality_threshold",
                        TypeRef::Primitive(PrimitiveType::F64),
                        false,
                    )],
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
                },
            ],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: true,
            has_default: true,
            serde_tag: Some("mode".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: Some("snake_case".to_string()),
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings failed");
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .expect("lib.rs generated");

    assert!(
        lib.content.contains(r#"serde_json::json!({ "mode": json_str })"#),
        "internally-tagged enum constructor must try the tagged form {{\"mode\": json_str}};\ncontent:\n{}",
        lib.content
    );
}

#[test]
fn test_generated_header() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Simple".to_string(),
            rust_path: "test_lib::Simple".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::String, false)],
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());

    let files = result.unwrap();

    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();

    assert!(
        lib_file.content.contains("Code generated")
            || lib_file.content.contains("auto-generated")
            || lib_file.content.contains("DO NOT EDIT"),
        "Generated file should have an auto-generated header comment"
    );
}

#[test]
fn test_methods_generation() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Store".to_string(),
            rust_path: "test_lib::Store".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("name", TypeRef::String, false),
                make_field("count", TypeRef::Primitive(PrimitiveType::U32), false),
            ],
            methods: vec![
                MethodDef {
                    name: "get_name".to_string(),
                    params: vec![],
                    return_type: TypeRef::String,
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: None,
                    doc: "Get store name".to_string(),
                    receiver: Some(ReceiverKind::Ref),
                    cfg: None,
                    sanitized: false,
                    returns_ref: false,
                    returns_cow: false,
                    return_newtype_wrapper: None,
                    has_default_impl: false,
                    trait_source: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    version: Default::default(),
                },
                MethodDef {
                    name: "increment".to_string(),
                    params: vec![ParamDef {
                        name: "amount".to_string(),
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
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: None,
                    doc: "Increment counter".to_string(),
                    receiver: Some(ReceiverKind::RefMut),
                    cfg: None,
                    sanitized: false,
                    returns_ref: false,
                    returns_cow: false,
                    return_newtype_wrapper: None,
                    has_default_impl: false,
                    trait_source: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    version: Default::default(),
                },
            ],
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
            doc: "A data store".to_string(),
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
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(content.contains("struct Store"), "Should generate Store struct");

    assert!(
        content.contains("method!("),
        "Should contain method! macro for instance methods"
    );

    assert!(content.contains("get_name"), "Should contain get_name method");
    assert!(content.contains("increment"), "Should contain increment method");

    assert!(
        content.contains("define_method") || content.contains("method!"),
        "Should use Magnus method macros"
    );
}

#[test]
fn test_error_types() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "validate".to_string(),
            rust_path: "test_lib::validate".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "input".to_string(),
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
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
            original_return_type: None,
            is_async: false,
            error_type: Some("ValidationError".to_string()),
            doc: "Validate input".to_string(),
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
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ValidationError".to_string(),
            rust_path: "test_lib::ValidationError".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "InvalidFormat".to_string(),
                    error_code: None,
                    fields: vec![],
                    doc: "Invalid format".to_string(),
                    message_template: Some("invalid format provided".to_string()),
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
                    doc: "Out of range".to_string(),
                    message_template: Some("value out of range".to_string()),
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                },
            ],
            doc: "Validation error type".to_string(),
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

    assert!(result.is_ok(), "Generation should succeed");

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        content.contains("ValidationError"),
        "Should contain ValidationError type reference"
    );

    assert!(content.contains("validate"), "Should contain validate function");
}

#[test]
fn test_async_function() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "process_async".to_string(),
            rust_path: "test_lib::process_async".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "data".to_string(),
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
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
            error_type: None,
            doc: "Process data asynchronously".to_string(),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        content.contains("process_async"),
        "Should contain process_async function"
    );

    assert!(
        content.contains("tokio") || content.contains("async") || content.contains("block_on"),
        "Should contain async/tokio runtime handling"
    );

    assert_eq!(
        content.matches("rb_sys::rb_thread_call_without_gvl(").count(),
        1,
        "Should emit one shared without-GVL helper"
    );
    assert_eq!(
        content.matches("alef_magnus_block_on(move ||").count(),
        2,
        "Both generated Ruby entrypoints should release the GVL through the async helper"
    );
    assert!(
        content.contains("alef_runtime.block_on(async"),
        "Should poll the future on the shared runtime"
    );
    assert_eq!(
        content.matches("tokio::runtime::Builder::new_multi_thread()").count(),
        1,
        "exactly one runtime may be built, inside the shared helper:\n{content}"
    );
    assert!(
        content.contains("fn alef_magnus_runtime() -> Result<&'static tokio::runtime::Runtime, magnus::Error>"),
        "an async wrapper must use the shared runtime helper"
    );
    assert!(
        !content.contains("tokio::runtime::Runtime::new()"),
        "Async free-function wrappers must not build a default-stack runtime"
    );

    assert!(
        content.contains("function!("),
        "Should use function! macro for free functions"
    );
}

/// The issue #1046 shape: an async free function and an async instance method must both drive the
/// one process-wide runtime, and the shared helper may be emitted exactly once. ~keep
#[test]
fn async_free_function_and_async_method_share_one_runtime_helper() {
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Client".to_string(),
            rust_path: "test_lib::Client".to_string(),
            is_opaque: true,
            is_clone: true,
            methods: vec![MethodDef {
                name: "fetch".to_string(),
                receiver: Some(ReceiverKind::Ref),
                return_type: TypeRef::String,
                error_type: Some("Error".to_string()),
                is_async: true,
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        }],
        functions: vec![FunctionDef {
            name: "extract".to_string(),
            rust_path: "test_lib::extract".to_string(),
            return_type: TypeRef::String,
            is_async: true,
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = MagnusBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap()
        .content;

    assert_eq!(
        content
            .matches("fn alef_magnus_runtime() -> Result<&'static tokio::runtime::Runtime, magnus::Error>")
            .count(),
        1,
        "the shared runtime helper must be emitted exactly once:\n{content}"
    );
    assert_eq!(
        content.matches("tokio::runtime::Builder::new_multi_thread()").count(),
        1,
        "only the shared helper may build a runtime:\n{content}"
    );
    assert_eq!(
        content.matches("alef_runtime.block_on(").count(),
        3,
        "the free function's sync alias and async wrapper, plus the async method, must all \
         drive the shared runtime:\n{content}"
    );
}

#[test]
fn test_async_helper_registers_under_original_public_name() {
    let backend = MagnusBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "extract_async".to_string(),
            rust_path: "test_lib::extract_async".to_string(),
            original_rust_path: "test_lib::extract".to_string(),
            params: vec![ParamDef {
                name: "input".to_string(),
                ty: TypeRef::String,
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            is_async: true,
            ..FunctionDef::default()
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config();
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        content.contains(r#"module.define_module_function("extract", function!(extract_async, 1))?;"#),
        "async helper must be registered under the original public name:\n{content}"
    );
    assert!(
        !content.contains(r#"module.define_module_function("extract_async", function!(extract_async, 1))?;"#),
        "async helper name must not be exposed as the public Ruby method:\n{content}"
    );
}

#[test]
fn test_opaque_type() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Processor".to_string(),
            rust_path: "test_lib::Processor".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "process".to_string(),
                params: vec![ParamDef {
                    name: "input".to_string(),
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
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: "Process input".to_string(),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                trait_source: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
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
            doc: "Opaque processor type".to_string(),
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
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(content.contains("struct Processor"), "Should generate Processor struct");
    assert!(content.contains("Arc<"), "Opaque types should wrap inner with Arc");

    assert!(
        content.contains("magnus::wrap"),
        "Should use magnus::wrap for opaque types"
    );

    assert!(
        content.contains("impl magnus::TryConvert for Processor"),
        "Should implement TryConvert for opaque type"
    );
    assert!(
        content.contains("IntoValueFromNative"),
        "Should implement IntoValueFromNative for opaque type"
    );
}

/// Regression: a `&mut self` method on an opaque type must be registered (it delegates through the
/// `Arc<Mutex<T>>` wrapper), and a `Bytes` param must decode from a Ruby `String` (matching the
/// `.rbs` contract) via `magnus::RString` + an `as_slice().to_vec()` preamble — not the default
/// `Vec<u8>` (Ruby Array). Covers tslp `Parser::parse_bytes(&mut self, &[u8])`.
#[test]
fn test_opaque_ref_mut_bytes_param_binds_and_decodes_string() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Parser".to_string(),
            rust_path: "test_lib::Parser".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "parse_bytes".to_string(),
                params: vec![ParamDef {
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
                return_type: TypeRef::Primitive(PrimitiveType::Bool),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: "Parse bytes".to_string(),
                receiver: Some(ReceiverKind::RefMut),
                cfg: None,
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                trait_source: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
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
            doc: "Opaque parser type".to_string(),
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
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        content.contains(r#"method!(Parser::parse_bytes"#),
        "opaque `&mut self` method must be registered:\n{content}"
    );
    assert!(
        content.contains("fn parse_bytes(&self, source: magnus::RString)"),
        "Bytes param must take `magnus::RString`:\n{content}"
    );
    assert!(
        content.contains("let source = unsafe { source.as_slice().to_vec() };"),
        "Bytes param must be copied into a `Vec<u8>` before the core call:\n{content}"
    );
    assert!(
        !content.contains("fn parse_bytes(&self, source: Vec<u8>)"),
        "Bytes param must not be emitted as `Vec<u8>` (Ruby Array):\n{content}"
    );
}

#[test]
fn test_default_config() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout_ms", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("retries", TypeRef::Primitive(PrimitiveType::U32), true),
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
            doc: "Configuration with default".to_string(),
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
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(content.contains("struct Config"), "Should generate Config struct");

    assert!(
        content.contains("impl Default for Config"),
        "Should generate Default implementation for types with has_default: true"
    );
    assert!(
        content.contains("test_lib::Config::default().into()"),
        "Default implementation must delegate to the core default; content:\n{content}"
    );

    assert!(content.contains("magnus::wrap"), "Should have magnus::wrap");
}

/// Verify that a function with an `Option<Named>` parameter emits `magnus::Value` in its
/// signature and uses `funcall("to_json", ())` + `serde_json::from_str` in the body, so
/// callers can pass a plain Ruby Hash without manually serializing it to JSON first.
#[test]
fn test_named_option_param_emits_magnus_value_with_to_json() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ConversionOptions".to_string(),
            rust_path: "test_lib::ConversionOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("debug", TypeRef::Primitive(PrimitiveType::Bool), true)],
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
        }],
        functions: vec![FunctionDef {
            name: "convert".to_string(),
            rust_path: "test_lib::convert".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "input".to_string(),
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
                },
                ParamDef {
                    name: "options".to_string(),
                    ty: TypeRef::Named("ConversionOptions".to_string()),
                    optional: true,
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
                },
            ],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: Some("ConversionError".to_string()),
            doc: "Convert input".to_string(),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "Generation should succeed");

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        content.contains("(Option<magnus::Value>,)"),
        "scan_args optional tuple must use Option<magnus::Value>, got:\n{content}"
    );

    assert!(
        content.contains("ConversionOptions::try_convert"),
        "Binding body must use TryConvert for has_default struct params, got:\n{content}"
    );
    assert!(
        content.contains("binding_val.into()"),
        "Binding body must convert binding struct via Into, got:\n{content}"
    );

    assert!(
        !content.contains("options.as_deref()"),
        "Must not use as_deref on options — options is now magnus::Value, got:\n{content}"
    );
}

mod trait_bridge {
    use alef::backends::magnus::trait_bridge::gen_trait_bridge;
    use alef::core::config::TraitBridgeConfig;
    use alef::core::ir::*;

    fn make_api() -> ApiSurface {
        ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "my-lib".to_string(),
            version: "1.0.0".to_string(),
            types: vec![TypeDef {
                name: "NodeContext".to_string(),
                rust_path: "my_lib::NodeContext".to_string(),
                original_rust_path: String::new(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "depth".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::U32),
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
                is_clone: false,
                is_copy: false,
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
            enums: vec![EnumDef {
                is_non_exhaustive: false,
                name: "VisitResult".to_string(),
                rust_path: "my_lib::VisitResult".to_string(),
                original_rust_path: String::new(),
                variants: vec![EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Continue".to_string(),
                    fields: vec![],
                    doc: String::new(),
                    is_default: true,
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
                has_serde: true,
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
        }
    }

    fn make_trait_def(name: &str, methods: Vec<MethodDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: format!("my_lib::{name}"),
            original_rust_path: String::new(),
            fields: vec![],
            methods,
            is_opaque: false,
            is_clone: false,
            is_copy: false,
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
            doc: String::new(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }
    }

    fn make_method(name: &str, return_type: TypeRef, has_error: bool, has_default: bool) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![],
            return_type,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: if has_error {
                Some("Box<dyn std::error::Error + Send + Sync>".to_string())
            } else {
                None
            },
            doc: String::new(),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: has_default,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    fn make_visitor_method(name: &str) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![ParamDef {
                name: "context".to_string(),
                ty: TypeRef::Named("NodeContext".to_string()),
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
            return_type: TypeRef::Named("VisitResult".to_string()),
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
            has_default_impl: true,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    fn make_visitor_bridge_cfg(trait_name: &str) -> TraitBridgeConfig {
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: trait_name.to_string(),
            super_trait: None,
            registry_getter: None,
            register_fn: None,

            unregister_fn: None,

            clear_fn: None,
            type_alias: Some(format!("{trait_name}Handle")),
            param_name: None,
            register_extra_args: None,
            exclude_languages: Vec::new(),
            ffi_skip_methods: Vec::new(),
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: Some("NodeContext".to_string()),
            result_type: Some("VisitResult".to_string()),
        }
    }

    #[test]
    fn test_visitor_bridge_generates_rb_bridge_struct() {
        let trait_def = make_trait_def("HtmlVisitor", vec![make_visitor_method("visit_node")]);
        let cfg = make_visitor_bridge_cfg("HtmlVisitor");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "my_lib",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("pub struct RbHtmlVisitorBridge"),
            "visitor bridge must produce RbHtmlVisitorBridge struct"
        );
    }

    #[test]
    fn test_visitor_bridge_does_not_generate_registration_fn() {
        let trait_def = make_trait_def("HtmlVisitor", vec![make_visitor_method("visit_node")]);
        let cfg = make_visitor_bridge_cfg("HtmlVisitor");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "my_lib",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            !code.contains("#[magnus::init]"),
            "visitor bridge must not generate a registration function"
        );
    }

    #[test]
    fn test_visitor_bridge_generates_trait_impl() {
        let trait_def = make_trait_def("HtmlVisitor", vec![make_visitor_method("visit_node")]);
        let cfg = make_visitor_bridge_cfg("HtmlVisitor");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "my_lib",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("impl my_lib::HtmlVisitor for RbHtmlVisitorBridge"),
            "visitor bridge must implement the trait"
        );
    }

    fn make_plugin_bridge_cfg(trait_name: &str) -> TraitBridgeConfig {
        let register_fn_name = trait_name.chars().fold(String::new(), |mut acc, c| {
            if c.is_uppercase() && !acc.is_empty() {
                acc.push('_');
                acc.push(c.to_lowercase().next().unwrap());
            } else {
                acc.push(c.to_lowercase().next().unwrap());
            }
            acc
        });
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: trait_name.to_string(),
            super_trait: Some("Plugin".to_string()),
            registry_getter: Some("get_registry".to_string()),
            register_fn: Some(format!("register_{}", register_fn_name)),
            unregister_fn: None,
            clear_fn: None,
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: Vec::new(),
            ffi_skip_methods: Vec::new(),
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        }
    }

    #[test]
    fn test_plugin_bridge_bytes_preserve_binary_strings_in_both_directions() {
        let mut round_trip = make_method("round_trip", TypeRef::Bytes, true, false);
        round_trip.params.push(ParamDef {
            name: "payload".to_string(),
            ty: TypeRef::Bytes,
            ..ParamDef::default()
        });
        let trait_def = make_trait_def("BinaryBackend", vec![round_trip]);
        let cfg = make_plugin_bridge_cfg("BinaryBackend");

        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("ruby.str_from_slice(AsRef::<[u8]>::as_ref(&payload)).as_value()"),
            "byte params must become binary Ruby strings without transcoding:\n{code}"
        );
        assert!(
            !code.contains("String::from_utf8_lossy"),
            "byte params must not use lossy UTF-8 conversion:\n{code}"
        );
        assert!(
            code.contains("<magnus::RString as magnus::TryConvert>::try_convert(val)"),
            "byte returns must decode from a Ruby string:\n{code}"
        );
        assert!(
            code.contains(".map(|bytes| unsafe { bytes.as_slice() }.to_vec())"),
            "byte returns must copy the Ruby string's exact bytes:\n{code}"
        );
        assert!(
            !code.contains("<Vec<u8> as magnus::TryConvert>::try_convert(val)"),
            "byte returns must not require a Ruby array of integers:\n{code}"
        );
    }

    #[test]
    fn test_plugin_bridge_emits_struct_when_register_fn_configured() {
        let trait_def = make_trait_def(
            "OcrBackend",
            vec![make_method("recognize", TypeRef::String, true, false)],
        );
        let cfg = make_plugin_bridge_cfg("OcrBackend");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            !code.is_empty(),
            "plugin bridge must emit non-empty code when register_fn is set"
        );
        assert!(
            code.contains("pub struct RbOcrBackendBridge"),
            "plugin bridge must define RbOcrBackendBridge struct"
        );
    }

    /// `NodeContext` is a serde struct in the API, so it is native-marshalled. A method returning
    /// it must route the host return through the binding struct's `TryConvert` (which accepts the
    /// host's native wrapped object as well as a Hash/JSON via `to_json`) and `Into::into` for the
    /// core type — not `serde_json::from_str` into core directly. Return-side counterpart to the
    /// native-arg marshalling. See issue #153.
    #[test]
    fn test_plugin_bridge_native_struct_return_routes_through_binding_tryconvert() {
        let trait_def = make_trait_def(
            "OcrBackend",
            vec![make_method(
                "build",
                TypeRef::Named("NodeContext".to_string()),
                true,
                false,
            )],
        );
        let cfg = make_plugin_bridge_cfg("OcrBackend");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("<NodeContext as magnus::TryConvert>::try_convert(val)") && code.contains(".map(Into::into)"),
            "native struct return must route through the binding TryConvert + Into::into:\n{code}"
        );
        assert!(
            !code.contains("serde_json::from_str::<sample_crate::NodeContext>"),
            "native struct return must not deserialize JSON into core directly:\n{code}"
        );
    }

    #[test]
    fn test_plugin_bridge_emits_registration_fn() {
        let trait_def = make_trait_def(
            "EmbeddingBackend",
            vec![make_method(
                "embed",
                TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F64))),
                true,
                false,
            )],
        );
        let cfg = make_plugin_bridge_cfg("EmbeddingBackend");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("register_embedding_backend"),
            "plugin bridge must emit register_embedding_backend function"
        );
    }

    #[test]
    fn test_plugin_bridge_can_register_through_core_host_function() {
        let trait_def = make_trait_def(
            "EmbeddingBackend",
            vec![make_method(
                "embed",
                TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F64))),
                true,
                false,
            )],
        );
        let mut cfg = make_plugin_bridge_cfg("EmbeddingBackend");
        cfg.registry_getter = None;

        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("sample_crate::plugins::register_embedding_backend(arc).map_err"),
            "registration without a registry getter must delegate locking and lifecycle to the core host function:\n{code}"
        );
        assert!(
            !code.contains(".write().register(arc)"),
            "direct core registration must not acquire a generated registry lock:\n{code}"
        );
    }

    #[test]
    fn test_plugin_bridge_emits_plugin_impl() {
        let trait_def = make_trait_def(
            "PostProcessor",
            vec![make_method("process", TypeRef::String, true, false)],
        );
        let cfg = make_plugin_bridge_cfg("PostProcessor");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("impl sample_crate::Plugin for RbPostProcessorBridge"),
            "plugin bridge must implement Plugin super-trait"
        );
    }

    #[test]
    fn test_plugin_bridge_preserves_fallible_version_from_super_trait() {
        let trait_def = make_trait_def(
            "PostProcessor",
            vec![make_method("process", TypeRef::String, true, false)],
        );
        let cfg = make_plugin_bridge_cfg("PostProcessor");
        let mut api = make_api();
        api.types.push(make_trait_def(
            "Plugin",
            vec![make_method("version", TypeRef::String, true, false)],
        ));

        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "my_lib",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &api,
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("fn version(&self) -> std::result::Result<String, my_lib::MyError>"),
            "fallible plugin version signature must match the source trait:\n{code}"
        );
        assert!(
            code.contains("Ruby method 'version' failed") && !code.contains("method = \"version\""),
            "Ruby version failures must propagate instead of returning a default:\n{code}"
        );
    }

    #[test]
    fn test_plugin_bridge_emits_trait_impl() {
        let trait_def = make_trait_def(
            "Validator",
            vec![make_method(
                "validate",
                TypeRef::Primitive(PrimitiveType::Bool),
                true,
                false,
            )],
        );
        let cfg = make_plugin_bridge_cfg("Validator");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("impl my_lib::Validator for RbValidatorBridge"),
            "plugin bridge must implement the target trait (uses trait_def.rust_path)"
        );
    }

    #[test]
    fn test_plugin_bridge_dispatches_native_worker_calls_on_a_ruby_thread() {
        let trait_def = make_trait_def(
            "Validator",
            vec![make_method(
                "validate",
                TypeRef::Primitive(PrimitiveType::Bool),
                true,
                false,
            )],
        );
        let cfg = make_plugin_bridge_cfg("Validator");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("const QUEUE_CAPACITY: usize = 64;"),
            "queue must be bounded:\n{code}"
        );
        assert!(
            code.contains("recv_timeout(std::time::Duration::from_millis(50))")
                && code.contains("rb_sys::rb_thread_call_without_gvl2(")
                && code.contains("ruby.thread_check_ints().is_err()")
                && !code.contains("state.receiver.recv()"),
            "idle dispatcher must service VM interrupts without unwinding through Rust:\n{code}"
        );
        assert!(
            code.contains("ruby.thread_create_from_fn")
                && code.contains("rb_sys::rb_thread_call_without_gvl")
                && code.contains("__alef_trait_bridge_host"),
            "dispatcher must be Ruby-created, wait without the GVL, and root its host:\n{code}"
        );
        assert!(
            code.contains("match magnus::Ruby::get()") && code.contains("self.runtime_dispatcher.dispatch(callback)"),
            "sync calls must use a proven GVL or runtime-affine dispatch:\n{code}"
        );
    }

    #[test]
    fn test_async_plugin_bridge_dispatches_instead_of_using_ruby_on_spawn_blocking_worker() {
        let mut method = make_method("validate", TypeRef::Primitive(PrimitiveType::Bool), true, false);
        method.is_async = true;
        let trait_def = make_trait_def("Validator", vec![method]);
        let cfg = make_plugin_bridge_cfg("Validator");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("spawn_blocking(move || dispatcher.dispatch(callback))"),
            "async worker must send through the Ruby dispatcher:\n{code}"
        );
        assert!(
            !code.contains("spawn_blocking(move || ->") && !code.contains("spawn_blocking thread acquires GVL"),
            "async worker must not call Ruby directly:\n{code}"
        );
    }

    #[test]
    fn test_plugin_bridge_skip_when_excluded() {
        let trait_def = make_trait_def(
            "SomeBackend",
            vec![make_method("execute", TypeRef::String, false, false)],
        );
        let mut cfg = make_plugin_bridge_cfg("SomeBackend");
        cfg.exclude_languages = vec!["ruby".to_string()];
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.is_empty(),
            "plugin bridge must emit empty code when 'ruby' is in exclude_languages"
        );
    }

    #[test]
    fn test_plugin_bridge_validates_required_methods_in_constructor() {
        let trait_def = make_trait_def(
            "OcrBackend",
            vec![
                make_method("recognize", TypeRef::String, true, false),
                make_method("shutdown", TypeRef::Unit, false, true),
            ],
        );
        let cfg = make_plugin_bridge_cfg("OcrBackend");
        let code = gen_trait_bridge(
            &trait_def,
            &cfg,
            "sample_crate",
            "MyError",
            "MyError::Plugin {{ message: {msg}, plugin_name: String::new() }}",
            &make_api(),
        )
        .expect("trait bridge generation should succeed");

        assert!(
            code.contains("respond_to"),
            "constructor must check respond_to? for required methods"
        );
    }
}

#[test]
fn test_tagged_union_enum_vec_field_serde_marshalling() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Item".to_string(),
            rust_path: "test_lib::Item".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::String, false)],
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Result".to_string(),
            rust_path: "test_lib::Result".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Success".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "items".to_string(),
                        ty: TypeRef::Vec(Box::new(TypeRef::Named("Item".to_string()))),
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
                    doc: "Success with items".to_string(),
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
                    name: "Error".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "message".to_string(),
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
                    }],
                    doc: "Error with message".to_string(),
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
            doc: "Tagged union result type".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("type".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    eprintln!("---generated lib.rs (Result enum context)---");
    if let Some(idx) = content.find("enum Result") {
        eprintln!("{}", &content[idx..idx.saturating_add(500).min(content.len())]);
    }

    assert!(
        content.contains("items: Vec<Item>"),
        "Tagged-union enum variant with Vec<Named> field should map to Vec<Named> for JSON array round-trip"
    );

    assert!(content.contains("enum Result"), "Should generate Result enum");
    assert!(content.contains("Success"), "Should contain Success variant");
    assert!(content.contains("Error"), "Should contain Error variant");

    assert!(content.contains("tag = \"type\""), "Should have serde tag attribute");

    assert!(
        !content.contains("pub fn _factory_success"),
        "tagged data enum must not emit per-variant factory constructors: {content}"
    );
    assert!(
        !content.contains("pub fn _factory_error"),
        "tagged data enum must not emit per-variant factory constructors: {content}"
    );
    assert!(
        !content.contains(r#"module.define_class("Result""#),
        "tagged data enum must not register a Rust factory class: {content}"
    );
    assert!(
        !content.contains(r#"define_singleton_method("success""#),
        "tagged data enum must not register per-variant singleton constructors: {content}"
    );
    assert!(
        !content.contains(r#"define_singleton_method("error""#),
        "tagged data enum must not register per-variant singleton constructors: {content}"
    );
}

/// Bug A regression — tuple variant Foo(Vec<u8>) should keep Vec<u8>, not collapse to String.
/// The conversion code must use direct assignment, not serde_json round-trip.
#[test]
fn test_tuple_variant_vec_primitive_stays_as_vec() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "BytePayload".to_string(),
            rust_path: "test_lib::BytePayload".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Data".to_string(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "_0".to_string(),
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
                is_tuple: true,
                sensitive: false,
                doc: String::new(),
                is_default: true,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            }],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib.content;

    assert!(
        content.contains("Data(Vec<u8>)"),
        "Vec<u8> tuple variant field must stay as Vec<u8>, got:\n{content}"
    );
    assert!(
        !content.contains("serde_json::from_str(&_0)"),
        "Vec<u8> must not use serde_json::from_str; got:\n{content}"
    );
    assert!(
        !content.contains("serde_json::to_string(&_0)"),
        "Vec<u8> must not use serde_json::to_string; got:\n{content}"
    );
}

#[test]
fn test_tuple_variant_bytes_stays_as_vec() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "SocketMessage".to_string(),
            rust_path: "test_lib::SocketMessage".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Binary".to_string(),
                fields: vec![make_field("_0", TypeRef::Bytes, false)],
                is_tuple: true,
                sensitive: false,
                doc: String::new(),
                is_default: true,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            }],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib.content;

    assert!(
        content.contains("Binary(Vec<u8>)"),
        "TypeRef::Bytes tuple variant field must stay as Vec<u8>, got:\n{content}"
    );
    assert!(
        !content.contains("_0: String"),
        "TypeRef::Bytes tuple variant field must not collapse to String, got:\n{content}"
    );
}

#[test]
fn test_optional_ref_string_method_returns_owned_option() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Response".to_string(),
            rust_path: "test_lib::Response".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "header".to_string(),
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
                return_type: TypeRef::Optional(Box::new(TypeRef::String)),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: String::new(),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                sanitized: false,
                trait_source: None,
                returns_ref: true,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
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

    let config = make_config();
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib.content;

    assert!(
        content.contains("fn header(&self, name: String) -> Option<String>"),
        "Ruby method wrapper must expose owned Option<String>, got:\n{content}"
    );
    assert!(
        content.contains("core_self.header(&name).map(|v| v.to_owned())"),
        "Ruby method wrapper must convert Option<&str> to Option<String>, got:\n{content}"
    );
}

#[test]
fn test_opaque_owned_builder_return_rewraps_arc() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "GraphQlRouteConfig".to_string(),
            rust_path: "test_lib::GraphQlRouteConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "path".to_string(),
                params: vec![ParamDef {
                    name: "path".to_string(),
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
                return_type: TypeRef::Named("GraphQlRouteConfig".to_string()),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: String::new(),
                receiver: Some(ReceiverKind::Owned),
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
            }],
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
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib.content;

    assert!(
        content.contains("Self { inner: Arc::new(alef_magnus_run_without_gvl(move || inner.path(path))) }"),
        "Owned opaque builder return must wrap the detached core call in Arc, got:\n{content}"
    );
    assert!(
        !content.contains("Self { inner: alef_magnus_run_without_gvl(move || inner.path(path)) }"),
        "Owned opaque builder return must not treat the detached call result as an existing Arc, got:\n{content}"
    );
}

/// Bug A regression — tuple variant Foo(Vec<Bar>) where Bar is a Named type should keep
/// Vec<Bar> in the binding enum and use .into() conversions, not serde_json.
#[test]
fn test_tuple_variant_vec_named_stays_as_vec_and_uses_into() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Bar".to_string(),
            rust_path: "test_lib::Bar".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::String, false)],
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
            doc: String::new(),
            cfg: None,
            super_traits: vec![],
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Payload".to_string(),
            rust_path: "test_lib::Payload".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Multi".to_string(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "_0".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::Named("Bar".to_string()))),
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
                is_tuple: true,
                sensitive: false,
                doc: String::new(),
                is_default: true,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            }],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib.content;

    assert!(
        content.contains("Multi(Vec<Bar>)"),
        "Vec<Named> tuple variant field must stay as Vec<Bar>, got:\n{content}"
    );
    assert!(
        !content.contains("serde_json::from_str(&_0)"),
        "Vec<Named> must not use serde_json::from_str; got:\n{content}"
    );
    assert!(
        !content.contains("serde_json::to_string(&_0)"),
        "Vec<Named> must not use serde_json::to_string; got:\n{content}"
    );
    assert!(
        content.contains("into_iter().map(Into::into).collect()"),
        "Vec<Named> conversion must use .into_iter().map(Into::into).collect(); got:\n{content}"
    );
}

/// Bug B regression — a struct with field (ty=Optional(Usize), optional=true) must produce
/// a getter returning Option<usize>, not Option<Option<usize>>.
#[test]
fn test_field_accessor_no_double_option_when_ty_is_optional() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "UpdateConfig".to_string(),
            rust_path: "test_lib::UpdateConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![FieldDef {
                version: Default::default(),
                name: "max_depth".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::Usize))),
                optional: true,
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
            is_trait: false,
            has_default: true,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            doc: String::new(),
            cfg: None,
            super_traits: vec![],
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
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib.content;

    assert!(
        !content.contains("Option<Option<usize>>"),
        "field accessor must not emit Option<Option<usize>>:\n{content}"
    );
    assert!(
        content.contains("fn max_depth(&self) -> Option<usize>"),
        "field accessor must return Option<usize>:\n{content}"
    );
}

#[test]
fn test_visitor_bridge_debug_not_duplicated() {
    use alef::backends::magnus::trait_bridge::gen_trait_bridge;
    use alef::core::config::{BridgeBinding, TraitBridgeConfig};
    use alef::core::ir::*;

    let make_method_with_default = |name: &str| MethodDef {
        name: name.to_string(),
        params: vec![ParamDef {
            name: "context".to_string(),
            ty: TypeRef::Named("NodeContext".to_string()),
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
        return_type: TypeRef::Named("VisitResult".to_string()),
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: Some(ReceiverKind::RefMut),
        cfg: None,
        sanitized: false,
        trait_source: None,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        has_default_impl: true,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };

    let trait_def = TypeDef {
        name: "HtmlVisitor".to_string(),
        rust_path: "sample_markdown_rs::visitor::HtmlVisitor".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: (0..40)
            .map(|i| make_method_with_default(&format!("visit_method_{i}")))
            .collect(),
        is_opaque: false,
        is_clone: false,
        is_copy: false,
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
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "HtmlVisitor".to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,
        unregister_fn: None,
        clear_fn: None,
        type_alias: Some("VisitorHandle".to_string()),
        param_name: Some("visitor".to_string()),
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: BridgeBinding::OptionsField,
        options_type: Some("ConversionOptions".to_string()),
        options_field: None,
        context_type: Some("NodeContext".to_string()),
        result_type: Some("VisitResult".to_string()),
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "sample_markdown_rs".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "NodeContext".to_string(),
            rust_path: "sample_markdown_rs::visitor::NodeContext".to_string(),
            original_rust_path: String::new(),
            fields: vec![FieldDef {
                version: Default::default(),
                name: "depth".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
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
            is_clone: false,
            is_copy: false,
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "VisitResult".to_string(),
            rust_path: "sample_markdown_rs::visitor::VisitResult".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Continue".to_string(),
                fields: vec![],
                doc: String::new(),
                is_default: true,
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
            has_serde: true,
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

    let code = gen_trait_bridge(
        &trait_def,
        &cfg,
        "sample_markdown_rs",
        "ConversionError",
        "ConversionError::new({msg})",
        &api,
    )
    .expect("trait bridge generation should succeed");

    let debug_count = code.matches("impl std::fmt::Debug for RbHtmlVisitorBridge").count();
    assert_eq!(
        debug_count,
        1,
        "Expected 1 Debug impl, got {}:\n{}",
        debug_count,
        &code[..code.len().min(2000)]
    );
}

#[test]
fn test_module_init_requires_json_stdlib() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        content.contains("require") && content.contains("json"),
        "Module init must emit require \"json\" to load JSON stdlib for Hash#to_json"
    );
    assert!(content.contains("ruby.eval"), "Must use ruby.eval to load JSON library");
}

#[test]
fn test_trait_bridge_options_field_error_propagation_in_generated_code() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ConversionOptions".to_string(),
            rust_path: "test_lib::ConversionOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("debug", TypeRef::Primitive(PrimitiveType::Bool), true)],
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

    assert!(result.is_ok(), "Generation should succeed");

    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(
        !content.contains(".unwrap_or_default()") || !content.contains("funcall::<_, _, String>(\"to_json\""),
        "Generated trait bridge code must not use unwrap_or_default() for JSON serialization"
    );
}

/// Regression: `method_missing` must never appear in the public Ruby API.
///
/// The Hash monkey-patch that previously lived in `native.rb` was a global-state
/// leak that broke IDE autocomplete and could interfere with any Ruby code that
/// uses Hash. The replacement class hierarchy must not resort to `method_missing`.
#[test]
fn tagged_enum_public_api_does_not_emit_method_missing() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "test_lib::Message".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "System".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "content".to_string(),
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
                    }],
                    doc: String::new(),
                    is_default: true,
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
                    name: "User".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "content".to_string(),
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
                    }],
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
            doc: "Chat message role".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("role".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_public_api(&api, &config).unwrap();
    let native_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap();
    let content = &native_file.content;

    assert!(
        !content.contains("method_missing"),
        "native.rb must not emit Hash#method_missing — use class-based tagged enums instead:\n{content}"
    );
}

/// Regression: Sorbet `sig {` blocks must appear in the public Ruby API for tagged enum subclass
/// methods. Every generated accessor and predicate must carry a Sorbet-compatible `sig { }`
/// annotation so that Sorbet users get type-checked attribute access without manual annotations.
#[test]
fn tagged_enum_public_api_emits_sorbet_sig_blocks() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "test_lib::Message".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "System".to_string(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "content".to_string(),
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
                }],
                doc: String::new(),
                is_default: true,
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
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("role".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_public_api(&api, &config).unwrap();
    let native_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap();
    let content = &native_file.content;

    assert!(
        content.contains("sig {"),
        "native.rb must emit Sorbet sig {{ }} blocks on tagged enum methods:\n{content}"
    );
}

/// Regression: the tagged-enum marker module must be RuboCop-clean — single-quoted
/// string literals (`Style/StringLiterals`), a blank line after the module-inclusion
/// group (`Layout/EmptyLinesAfterModuleInclusion`), and no blank line at a module
/// body end (`Layout/EmptyLinesAroundModuleBody`). Generated Ruby lives under `lib/**`
/// which the gem's `.rubocop.yml` excludes, so alef's own `rubocop -A` pass never
/// touches it — but a pre-commit `rubocop` hook that passes the file explicitly
/// overrides that exclusion and reformats it, invalidating alef's file hash and
/// tripping `alef verify`. Emitting clean code up front keeps the file stable.
#[test]
fn tagged_enum_dispatcher_emits_rubocop_clean_ruby() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "test_lib::Message".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "System".to_string(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "content".to_string(),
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
                }],
                doc: String::new(),
                is_default: true,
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
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("role".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_public_api(&api, &config).unwrap();
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap()
        .content;

    assert!(
        content.contains("hash[:role] || hash[\"role\"]"),
        "discriminator read must use double quotes:\n{content}"
    );
    assert!(
        content.contains("when \"System\" then MessageSystem.from_hash(hash)"),
        "no rename_all declared, so the wire value is verbatim, and the dispatcher `when` arm must use double quotes:\n{content}"
    );
    assert!(
        content.contains("hash.key?(:content) ? hash[:content] : hash[\"content\"]"),
        "variant field read must use double quotes:\n{content}"
    );
    assert!(
        !content.contains("hash['role']") && !content.contains("when 'System'"),
        "no single-quoted literals expected in dispatcher:\n{content}"
    );
    assert!(
        content.contains("raise \"Unknown discriminator: #{discriminator}\""),
        "interpolated raise must remain double-quoted:\n{content}"
    );

    assert!(
        content.contains("    extend T::Sig\n\n    interface!"),
        "must emit a blank line after the module-inclusion group:\n{content}"
    );
    assert!(
        content.contains("    end\n  end\n"),
        "marker module body must not end with a blank line:\n{content}"
    );
    assert!(
        content.contains("  end\nend\n") && !content.contains("  end\n\nend"),
        "outer module body must not end with a blank line:\n{content}"
    );
}

#[test]
fn tagged_enum_dispatcher_uses_serde_wire_names() {
    let backend = MagnusBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Action".to_string(),
            rust_path: "test_lib::Action".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "OpenURL".to_string(),
                    fields: vec![make_field("url", TypeRef::String, false)],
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
                    name: "ReadText".to_string(),
                    fields: vec![make_field("value", TypeRef::String, false)],
                    doc: String::new(),
                    is_default: false,
                    serde_rename: Some("read-text".to_string()),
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
            is_copy: false,
            has_serde: true,
            has_default: false,
            serde_tag: Some("kind".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: Some("kebab-case".to_string()),
            rename_all_fields: None,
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

    let files = backend.generate_public_api(&api, &make_config()).unwrap();
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap()
        .content;

    assert!(
        content.contains("when \"open-url\" then ActionOpenURL.from_hash(hash)"),
        "rename_all must define Ruby dispatcher wire names:\n{content}"
    );
    assert!(
        content.contains("when \"read-text\" then ActionReadText.from_hash(hash)"),
        "serde(rename) must override rename_all:\n{content}"
    );
}

/// Regression: tagged enum must emit a base class and per-variant subclasses.
///
/// The base `Message` class provides predicate methods that return `false` by default.
/// Each variant subclass (`MessageSystem`, `MessageUser`, etc.) overrides its predicate
/// to return `true` and carries typed `attr_reader` accessors for the variant's fields.
#[test]
fn tagged_enum_public_api_emits_class_hierarchy() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "test_lib::Message".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "System".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "content".to_string(),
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
                    }],
                    doc: String::new(),
                    is_default: true,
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
                    name: "User".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "content".to_string(),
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
                    }],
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
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("role".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_public_api(&api, &config).unwrap();
    let native_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap();
    let content = &native_file.content;

    assert!(
        content.contains("module Message"),
        "must emit a Message marker module:\n{content}"
    );

    assert!(
        content.contains("MessageSystem = Data.define(:content) do"),
        "must emit MessageSystem as Data.define with symbol args:\n{content}"
    );
    assert!(
        content.contains("MessageUser = Data.define(:content) do"),
        "must emit MessageUser as Data.define with symbol args:\n{content}"
    );
    assert!(
        content.contains("    include Message"),
        "variant must include the marker module:\n{content}"
    );

    assert!(
        content.contains("def system? = true"),
        "MessageSystem must override system? to true:\n{content}"
    );
    assert!(
        content.contains("def user? = true"),
        "MessageUser must override user? to true:\n{content}"
    );
    assert!(
        content.contains("def system? = false"),
        "non-system variants must define system? as false:\n{content}"
    );

    assert!(
        content.contains("def content = Data.instance_method(:to_h).bind_call(self).fetch(:content)"),
        "variant accessor must read the stored Data member:\n{content}"
    );
    assert!(
        !content.contains("rubocop:disable Lint/UselessMethodDefinition"),
        "a real payload reader must not need a useless-method lint exemption:\n{content}"
    );
}

#[test]
fn test_enum_yard_doc_emission() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Status".to_string(),
            rust_path: "test_lib::Status".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Active".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "reason".to_string(),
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
                    }],
                    doc: "Represents an active status.\n\n# Returns\n\nBoolean indicating activity.".to_string(),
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
                    name: "Inactive".to_string(),
                    fields: vec![],
                    doc: "Represents an inactive status.".to_string(),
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
            doc: "Tagged enum for various status states.\n\n# Returns\n\nA Status variant instance.".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("type".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_public_api(&api, &config).unwrap();
    let native_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap();
    let content = &native_file.content;

    assert!(
        content.contains("# Tagged enum for various status states."),
        "base class should have YARD doc from enum.doc:\n{content}"
    );
    assert!(
        content.contains("# @return A Status variant instance."),
        "base class should translate Returns section to @return tag:\n{content}"
    );

    assert!(
        content.contains("# Represents an active status."),
        "variant subclass should have YARD doc from variant.doc:\n{content}"
    );
    assert!(
        content.contains("# @return Boolean indicating activity."),
        "variant should translate Returns section to @return tag:\n{content}"
    );
    assert!(
        content.contains("# Represents an inactive status."),
        "second variant should also have YARD doc:\n{content}"
    );
}

#[test]
fn test_enum_variant_method_yard_docs() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Result".to_string(),
            rust_path: "test_lib::Result".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Ok".to_string(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "value".to_string(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    doc: "The success value.".to_string(),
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
                doc: "A successful result.".to_string(),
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
            doc: "A result enum.".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("type".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend.generate_public_api(&api, &config).unwrap();
    let native_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap();
    let content = &native_file.content;

    assert!(
        content.contains("# The success value."),
        "field accessor with doc must emit YARD comment:\n{content}"
    );

    assert!(
        content.contains("sig { returns(T::Boolean) }"),
        "predicate method must have Sorbet boolean return sig:\n{content}"
    );

    // from_hash must have @param and @return [self]
    assert!(
        content.contains("# @param hash"),
        "from_hash must have @param hash YARD tag:\n{content}"
    );
    assert!(
        content.contains("@return [self]") || content.contains("returns(T.attached_class)"),
        "from_hash must declare a self return:\n{content}"
    );
}

#[test]
fn test_explicit_re_export_list_filters_internal_types() {
    let backend = MagnusBackend;

    let types = vec![
        TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::String, false)],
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
        },
        TypeDef {
            name: "ConfigUpdate".to_string(),
            rust_path: "test_lib::ConfigUpdate".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::String, true)],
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
        },
        TypeDef {
            name: "ConfigBuilder".to_string(),
            rust_path: "test_lib::ConfigBuilder".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::String, true)],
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
        },
    ];

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-lib-rs".to_string(),
        version: "0.1.0".to_string(),
        types,
        functions: vec![FunctionDef {
            name: "process".to_string(),
            rust_path: "test_lib_rs::process".to_string(),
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Status".to_string(),
            rust_path: "test_lib::Status".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Active".to_string(),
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
            }],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib-rs"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"
exclude_types = ["ExcludedType"]
"#,
    );

    let files = backend.generate_public_api(&api, &config).unwrap();
    let native_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("native.rb"))
        .unwrap();
    let content = &native_file.content;

    assert!(
        !content.contains(".methods(false).each"),
        "native.rb must NOT use dynamic .methods(false).each pattern:\n{content}"
    );
    assert!(
        !content.contains(".constants.each"),
        "native.rb must NOT use dynamic .constants.each pattern:\n{content}"
    );

    assert!(
        content.contains("Config = TestLibRs.const_get(:Config)"),
        "valid type Config should be explicitly re-exported:\n{content}"
    );
    assert!(
        !content.contains("Status = TestLibRs.const_get(:Status)"),
        "enum Status must NOT be re-exported — Magnus does not register enums as module constants:\n{content}"
    );

    assert!(
        !content.contains("ConfigUpdate"),
        "Update-type ConfigUpdate must NOT be re-exported:\n{content}"
    );
    assert!(
        !content.contains("ConfigBuilder"),
        "Builder-type ConfigBuilder must NOT be re-exported:\n{content}"
    );

    assert!(
        content.contains("define_singleton_method(:process)"),
        "function process should be explicitly re-exported:\n{content}"
    );

    assert!(
        !content.contains(".methods(false).each") && !content.contains(".constants.each"),
        "must not use dynamic .methods or .constants patterns:\n{content}"
    );
}

/// Verify that RegistrationVariantStyle is honored via semantic equivalence:
/// All three styles (Builder, VerbDecorator, Hybrid) emit the same block-form
/// method in Ruby since blocks are the idiomatic closure mechanism.
/// This test confirms the IR field is acknowledged and no branching is needed.
#[test]
fn test_registration_variant_styles_emit_unified_block_form() {
    use alef::core::ir::*;

    let backend = MagnusBackend;

    let make_service_with_style = |style: RegistrationVariantStyle| -> ApiSurface {
        let method = |name: &str, is_static: bool, receiver: Option<ReceiverKind>| MethodDef {
            name: name.to_string(),
            params: vec![],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static,
            error_type: None,
            doc: String::new(),
            receiver,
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
        let string_param = |name: &str| ParamDef {
            name: name.to_string(),
            ty: TypeRef::String,
            optional: false,
            default: None,
            ..ParamDef::default()
        };

        ApiSurface {
            docs_only: Default::default(),
            unresolved_modules: Vec::new(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![ServiceDef {
                name: "TestApp".to_string(),
                rust_path: "test_lib::TestApp".to_string(),
                constructor: method("new", true, None),
                configurators: vec![],
                registrations: vec![RegistrationDef {
                    method: "route".to_string(),
                    callback_param: "handler".to_string(),
                    callback_contract: "Handler".to_string(),
                    metadata_params: vec![string_param("method"), string_param("path")],
                    receiver: Some(ReceiverKind::RefMut),
                    return_type: TypeRef::Unit,
                    error_type: None,
                    doc: String::new(),
                    variants: vec![RegistrationVariant {
                        name: "get".to_string(),
                        overrides: vec![RegistrationVariantOverride {
                            param_name: "method".to_string(),
                            value_expr: "\"GET\"".to_string(),
                        }],
                        wrapper_call: None,
                        signature_params: vec![string_param("path")],
                        doc: None,
                        style,
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                entrypoints: vec![],
                doc: "Test service".to_string(),
                cfg: None,
            }],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        }
    };

    let config = make_config();

    for style in [
        RegistrationVariantStyle::Builder,
        RegistrationVariantStyle::VerbDecorator,
        RegistrationVariantStyle::Hybrid,
    ] {
        let api = make_service_with_style(style);
        let result = backend.generate_service_api(&api, &config);
        assert!(result.is_ok(), "Generation should succeed for style {:?}", style);

        let files = result.unwrap();
        let service_file = files
            .iter()
            .find(|f| f.path.to_string_lossy().contains("service.rb"))
            .unwrap();
        let content = &service_file.content;

        assert!(
            content.contains("def get(path, &block)"),
            "style {:?} must emit block-form method def get(path, &block):\n{}",
            style,
            content
        );

        assert!(
            !content.contains(&format!("RegistrationVariantStyle::{:?}", style)),
            "Generated code must not mention RegistrationVariantStyle in output for {:?}",
            style
        );
    }
}

#[test]
fn test_async_function_with_vec_named_params() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Category".to_string(),
            rust_path: "test_lib::Category".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "TypeA".to_string(),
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
                    name: "TypeB".to_string(),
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
            doc: "Category enumeration".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        functions: vec![FunctionDef {
            name: "detect_async".to_string(),
            rust_path: "test_lib::detect_async".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "text".to_string(),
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
                },
                ParamDef {
                    name: "categories".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::Named("Category".to_string()))),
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
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
            error_type: None,
            doc: "Detect with async".to_string(),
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
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(content.contains("detect_async"), "Should contain detect_async function");

    for fn_decl in ["fn detect_async(", "fn detect_async_async("] {
        let start = content
            .find(fn_decl)
            .unwrap_or_else(|| panic!("Should contain {fn_decl}"));
        let remaining = &content[start + fn_decl.len()..];
        let next_pub_fn = remaining.find("\npub fn ");
        let next_private_fn = remaining.find("\nfn ");
        let next_fn = [next_pub_fn, next_private_fn]
            .into_iter()
            .flatten()
            .min()
            .unwrap_or(remaining.len());
        let body = &content[start..start + fn_decl.len() + next_fn];
        let body_count = body.matches("let categories_core:").count();
        assert_eq!(
            body_count, 1,
            "{fn_decl}...) body should emit categories_core let binding exactly once, got {body_count}"
        );
    }

    assert!(
        content.contains("&categories_core"),
        "Should pass &categories_core to inner function (not &categories)"
    );

    let detect_async_start = content.find("fn detect_async").unwrap();
    let next_fn = content[detect_async_start..]
        .find("\n    fn ")
        .unwrap_or(content.len() - detect_async_start);
    let detect_async_body = &content[detect_async_start..detect_async_start + next_fn];

    let categories_core_binding_pos = detect_async_body.find("let categories_core:").unwrap_or(0);
    let categories_core_usage_pos = detect_async_body.find("&categories_core").unwrap_or(0);

    assert!(
        categories_core_binding_pos > 0
            && categories_core_usage_pos > 0
            && categories_core_binding_pos < categories_core_usage_pos,
        "categories_core must be bound before use"
    );
}

#[test]
fn test_opaque_async_method_with_vec_named_ref_param() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Analyzer".to_string(),
            rust_path: "test_lib::Analyzer".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "detect".to_string(),
                params: vec![
                    ParamDef {
                        name: "text".to_string(),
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
                    },
                    ParamDef {
                        name: "labels".to_string(),
                        ty: TypeRef::Vec(Box::new(TypeRef::Named("Label".to_string()))),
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
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: Some("Error".to_string()),
                doc: "Detect with labels".to_string(),
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                trait_source: None,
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
            is_return_type: true,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: "Text analyzer".to_string(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Label".to_string(),
            rust_path: "test_lib::Label".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Foo".to_string(),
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
                    name: "Bar".to_string(),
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
            doc: "Label enumeration".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        functions: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "Error".to_string(),
            rust_path: "test_lib::Error".to_string(),
            original_rust_path: String::new(),
            variants: vec![],
            doc: String::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
            methods: vec![],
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
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib_file.content;

    assert!(content.contains("detect_async"), "Should contain detect_async method");

    let detect_async_fn = content
        .find("fn detect_async(&self")
        .expect("Should find detect_async method");
    let next_fn = content[detect_async_fn..]
        .find("\n    fn ")
        .unwrap_or(content.len() - detect_async_fn);
    let method_body = &content[detect_async_fn..detect_async_fn + next_fn];

    assert!(
        method_body.contains("let labels_core:"),
        "Method body should emit let labels_core binding"
    );

    assert!(
        method_body.contains("&labels_core"),
        "Method body should use &labels_core (not &labels) in core call"
    );

    let binding_pos = method_body.find("let labels_core:").unwrap_or(0);
    let usage_pos = method_body.find("&labels_core").unwrap_or(0);

    assert!(
        binding_pos > 0 && usage_pos > 0 && binding_pos < usage_pos,
        "labels_core must be bound before use"
    );
}

/// Build a no-param free `FunctionDef` returning `String`, with the given name and optional cfg.
fn free_fn(name: &str, cfg: Option<&str>) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        params: vec![],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        error_type: None,
        doc: String::new(),
        cfg: cfg.map(ToString::to_string),
        sanitized: false,
        return_sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

/// Regression: same-named free functions reaching the surface under disjoint cfgs — including an
/// ungated variant — must collapse to exactly one top-level `fn` in the Magnus Rust glue.
///
/// Mirrors kreuzberg's `text::ner::download_model`, which surfaces three entries
/// (`#[cfg(feature = "ner-onnx")]`, `#[cfg(not(feature = "ner-onnx"))]`, and an unconditional stub
/// from a `#[cfg(not(feature = "ner"))]` parent module whose gate did not propagate). Emitting all
/// three verbatim produced two simultaneously-active definitions → `error[E0428]`.
#[test]
fn same_named_free_functions_with_ungated_variant_dedup_to_one() {
    let backend = MagnusBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![
            free_fn("download_model", Some("feature = \"ner-onnx\"")),
            free_fn("download_model", Some("not(feature = \"ner-onnx\")")),
            free_fn("download_model", None),
        ],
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
        .expect("generation should succeed");
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .expect("lib.rs must be generated")
        .content;

    let definition_count = content.matches("fn download_model(").count();
    assert_eq!(
        definition_count, 1,
        "expected exactly one `fn download_model` definition, found {definition_count} (E0428 regression)"
    );

    // no `#[cfg(...)]` should gate the surviving `download_model`.
    let def_pos = content
        .find("fn download_model(")
        .expect("download_model must be emitted");
    let preamble_start = content[..def_pos].rfind("\n\n").map(|i| i + 2).unwrap_or(0);
    let preamble = &content[preamble_start..def_pos];
    assert!(
        !preamble.contains("#[cfg("),
        "the deduped download_model wrapper must be unconditional (an ungated variant exists), got preamble:\n{preamble}"
    );
}

/// #132: an internally-tagged enum must keep the `TryConvert` fallback that wraps a bare Ruby
/// string as `{"<tag>": json_str}` so serde resolves a unit-variant name. Verify it stays after
/// the `string_shorthand` removal.
#[test]
fn test_internally_tagged_unit_variant_wraps_bare_string() {
    let backend = MagnusBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Greeting".to_string(),
            rust_path: "test_lib::Greeting".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Default".to_string(),
                    fields: vec![],
                    doc: String::new(),
                    is_default: true,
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
                    name: "Preset".to_string(),
                    fields: vec![make_field("name", TypeRef::String, false)],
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
                },
            ],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: true,
            has_default: true,
            serde_tag: Some("type".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: Some("snake_case".to_string()),
            rename_all_fields: None,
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

    let config = make_config();
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings failed");
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .expect("lib.rs generated");

    assert!(
        lib.content.contains(r#"serde_json::json!({ "type": json_str })"#),
        "internally-tagged enum must keep the {{\"type\": json_str}} fallback;\ncontent:\n{}",
        lib.content
    );
}

/// Build a callback `ParamDef` (by-ref) with all the structural defaults.
fn cb_param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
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
    }
}

/// A plain (non-opaque) serde struct `TypeDef`.
fn serde_struct(name: &str) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        has_serde: true,
        ..TypeDef::default()
    }
}

/// Build a neutral `Greeter` plugin bridge: a trait, its callback param/return structs, and a
/// `TraitBridgeConfig` with a `register_*` fn (so the plugin — not visitor — path is taken).
fn neutral_plugin_fixture(is_async: bool) -> (ApiSurface, TypeDef, alef::core::config::TraitBridgeConfig) {
    let method = MethodDef {
        name: "process".to_string(),
        params: vec![
            cb_param("opts", TypeRef::Named("Opts".to_string())),
            cb_param("mood", TypeRef::Named("Mood".to_string())),
            cb_param("handle", TypeRef::Named("Handle".to_string())),
            cb_param("widget", TypeRef::Named("Widget".to_string())),
        ],
        return_type: TypeRef::Named("Doc".to_string()),
        is_async,
        error_type: Some("Error".to_string()),
        receiver: Some(ReceiverKind::Ref),
        cfg: None,
        ..MethodDef::default()
    };
    let trait_def = TypeDef {
        name: "Greeter".to_string(),
        rust_path: "test_lib::Greeter".to_string(),
        is_trait: true,
        methods: vec![method],
        ..TypeDef::default()
    };

    let mut handle = serde_struct("Handle");
    handle.is_opaque = true;

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![trait_def.clone(), serde_struct("Opts"), handle, serde_struct("Doc")],
        enums: vec![EnumDef {
            name: "Mood".to_string(),
            rust_path: "test_lib::Mood".to_string(),
            ..EnumDef::default()
        }],
        ..Default::default()
    };

    let bridge = alef::core::config::TraitBridgeConfig {
        trait_name: "Greeter".to_string(),
        register_fn: Some("register_greeter".to_string()),
        registry_getter: Some("test_lib::registry::get".to_string()),
        super_trait: Some("Plugin".to_string()),
        ..Default::default()
    };

    (api, trait_def, bridge)
}

#[test]
fn test_magnus_sync_struct_param_marshalled_as_native_ruby_value() {
    let (api, trait_def, bridge) = neutral_plugin_fixture(false);
    let code = alef::backends::magnus::trait_bridge::gen_trait_bridge(
        &trait_def,
        &bridge,
        "test_lib",
        "Error",
        "Error::Message {{ message: {msg} }}",
        &api,
    )
    .expect("plugin bridge should generate");

    assert!(
        code.contains("Opts::from(opts.clone()).into_value_with(&ruby)"),
        "struct param must be marshalled as the native Ruby value, not a JSON string:\n{code}"
    );
    assert!(
        !code.contains("serde_json::to_string(&opts)"),
        "struct param must NOT be JSON-serialized:\n{code}"
    );

    for other in ["mood", "handle", "widget"] {
        assert!(
            code.contains(&format!("serde_json::to_string(&{other})")),
            "non-struct param `{other}` must keep the JSON-string representation:\n{code}"
        );
        assert!(
            !code.contains(&format!("from({other}.clone()).into_value_with")),
            "non-struct param `{other}` must NOT be marshalled as a native value:\n{code}"
        );
    }
}

#[test]
fn test_magnus_async_struct_param_marshalled_as_native_ruby_value() {
    let (api, trait_def, bridge) = neutral_plugin_fixture(true);
    let code = alef::backends::magnus::trait_bridge::gen_trait_bridge(
        &trait_def,
        &bridge,
        "test_lib",
        "Error",
        "Error::Message {{ message: {msg} }}",
        &api,
    )
    .expect("async plugin bridge should generate");

    assert!(
        code.contains("let opts_owned = opts.clone();"),
        "async preamble must clone the core struct value:\n{code}"
    );
    assert!(
        code.contains("Opts::from(opts_owned.clone()).into_value_with(&ruby)"),
        "async struct param must be marshalled as the native Ruby value:\n{code}"
    );
    assert!(
        !code.contains("serde_json::to_string(&opts_owned)"),
        "async struct param must NOT be JSON-serialized:\n{code}"
    );
    assert!(
        code.contains("serde_json::to_string(&mood_owned)") && code.contains("serde_json::to_string(&widget_owned)"),
        "non-struct async params must keep the JSON-string representation:\n{code}"
    );
}

#[test]
fn magnus_function_param_bridge_caches_companion_name() {
    let (mut api, _trait_def, mut bridge) = neutral_plugin_fixture(false);
    bridge.param_name = Some("provider".to_string());
    api.functions.push(FunctionDef {
        name: "replace_greeter".to_string(),
        rust_path: "test_lib::replace_greeter".to_string(),
        params: vec![
            ParamDef {
                name: "provider".to_string(),
                ty: TypeRef::Named("Greeter".to_string()),
                core_wrapper: CoreWrapper::Arc,
                ..ParamDef::default()
            },
            ParamDef {
                name: "name".to_string(),
                ty: TypeRef::String,
                ..ParamDef::default()
            },
        ],
        return_type: TypeRef::Unit,
        error_type: Some("Error".to_string()),
        ..FunctionDef::default()
    });
    api.functions.push(FunctionDef {
        name: "visit_with_greeter".to_string(),
        rust_path: "test_lib::visit_with_greeter".to_string(),
        params: vec![ParamDef {
            name: "provider".to_string(),
            ty: TypeRef::Named("Greeter".to_string()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        error_type: Some("Error".to_string()),
        ..FunctionDef::default()
    });
    let mut config = make_config();
    config.replace_trait_bridges(vec![bridge]);

    let files = MagnusBackend
        .generate_bindings(&api, &config)
        .expect("generation should succeed");
    let content = &files
        .iter()
        .find(|file| file.path.to_string_lossy().contains("lib.rs"))
        .expect("lib.rs must be generated")
        .content;

    assert!(content.contains("provider: magnus::Value, name: String"));
    assert!(content.contains("RbGreeterBridge::new(provider, name.clone())?"));
    assert!(content.contains("Arc::new(bridge) as std::sync::Arc<dyn test_lib::Greeter>"));
    assert!(content.contains("test_lib::replace_greeter(provider, name)"));
    assert!(content.contains("RbGreeterBridge::new(provider, String::new())?"));
}

/// Magnus is the two-sided case: a gated method needs `#[cfg]` on the wrapper `fn` **and** on the
/// `class.define_method(...)` statement in `ruby_init`. `method!(Type::name, n)` resolves
/// `Type::name` as a path, so gating only the `fn` turns a feature-off build into an E0599 rather
/// than a Ruby method that is merely absent — the "registration disagrees with emission" failure
/// this gate exists to prevent. The count assertion carries the ungated control: exactly two
/// occurrences of the gate means the gated method got both sites and the ungated got neither. ~keep
#[test]
fn magnus_gates_the_wrapper_fn_and_its_define_method_registration_together() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "StreamClient".to_string(),
            rust_path: "test_lib::StreamClient".to_string(),
            is_opaque: true,
            methods: vec![
                MethodDef {
                    name: "ungated_ping".to_string(),
                    receiver: Some(ReceiverKind::Ref),
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    cfg: None,
                    ..MethodDef::default()
                },
                MethodDef {
                    name: "gated_stream".to_string(),
                    receiver: Some(ReceiverKind::Ref),
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    cfg: Some("feature = \"streaming\"".to_string()),
                    ..MethodDef::default()
                },
            ],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generation should succeed");
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .expect("lib.rs must be generated")
        .content;

    const GATE: &str = "#[cfg(feature = \"streaming\")]";

    assert_eq!(
        content.matches(GATE).count(),
        2,
        "expected exactly two gates -- the wrapper fn and its registration -- and none on the \
         ungated control, got:\n{content}"
    );

    assert!(
        content.contains(&format!("{GATE}\n    fn gated_stream")),
        "the wrapper fn must carry the gate:\n{content}"
    );

    let registration = content
        .find("class.define_method(\"gated_stream\"")
        .expect("the gated method must still be registered under its gate");
    let gate_before = content[..registration]
        .rfind(GATE)
        .expect("the registration statement must be preceded by the gate");
    assert!(
        content[gate_before + GATE.len()..registration].trim().is_empty(),
        "only whitespace may sit between the gate and the define_method it guards:\n{content}"
    );

    assert!(
        content.contains("fn ungated_ping"),
        "the ungated control must still be emitted:\n{content}"
    );
    assert!(
        content.contains("class.define_method(\"ungated_ping\""),
        "the ungated control must still be registered:\n{content}"
    );
}

/// A `Vec<u8>` field used to reach Ruby as an `Array` of integers. Byte payloads
/// (`TypeRef::Bytes`, optional, and `Vec<Vec<u8>>`) must cross as binary Ruby `Strings`, in
/// accessors, method returns and params (issue #1043).
#[test]
fn test_bytes_fields_and_methods_cross_as_ruby_strings() {
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Payload".to_string(),
            rust_path: "test_lib::Payload".to_string(),
            fields: vec![
                make_field("data", TypeRef::Bytes, false),
                make_field("thumbnail", TypeRef::Optional(Box::new(TypeRef::Bytes)), false),
                make_field("pages", TypeRef::Vec(Box::new(TypeRef::Bytes)), false),
            ],
            methods: vec![MethodDef {
                name: "round_trip".to_string(),
                params: vec![ParamDef {
                    name: "payload".to_string(),
                    ty: TypeRef::Bytes,
                    ..ParamDef::default()
                }],
                return_type: TypeRef::Bytes,
                receiver: Some(ReceiverKind::Ref),
                ..MethodDef::default()
            }],
            is_opaque: false,
            is_clone: true,
            has_serde: true,
            ..TypeDef::default()
        }],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        ..ApiSurface::default()
    };

    let files = MagnusBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap();
    let content = &lib.content;

    assert!(
        content.contains("fn data(&self) -> magnus::RString")
            && content.contains("magnus::Ruby::str_from_slice(&unsafe { magnus::Ruby::get_unchecked() }, &self.data)"),
        "a Bytes field accessor must return a Ruby String built from the bytes:\n{content}"
    );
    assert!(
        content.contains("fn thumbnail(&self) -> Option<magnus::RString>")
            && content.contains("self.thumbnail.as_ref().map(|value| magnus::Ruby::str_from_slice(&unsafe { magnus::Ruby::get_unchecked() }, value))"),
        "an optional Bytes accessor must map the Option to a Ruby String:\n{content}"
    );
    assert!(
        // magnus has no `IntoValue` for `Vec<RString>`, so the list crosses as a Ruby `Array`.
        content.contains("fn pages(&self) -> magnus::RArray")
            && content.contains("magnus::Ruby::ary_from_iter(&unsafe { magnus::Ruby::get_unchecked() }, self.pages.iter().map(|value| magnus::Ruby::str_from_slice(&unsafe { magnus::Ruby::get_unchecked() }, value)))"),
        "a Vec<Bytes> accessor must return an Array of Ruby Strings:\n{content}"
    );
    assert!(
        content.contains("fn round_trip(&self, payload: magnus::RString) -> magnus::RString"),
        "a Bytes param and return must both be Ruby Strings:\n{content}"
    );
    assert!(
        content.contains("let payload = unsafe { payload.as_slice() }.to_vec();"),
        "a Bytes param must be copied into a Vec<u8> before the core call:\n{content}"
    );
    assert!(
        content.contains(
            "magnus::Ruby::str_from_slice(&unsafe { magnus::Ruby::get_unchecked() }, &(alef_magnus_run_without_gvl"
        ),
        "a Bytes return must be converted to a Ruby String after the core call:\n{content}"
    );
    assert!(
        !content.contains("fn data(&self) -> Vec<u8>"),
        "a Bytes accessor must not expose Vec<u8> (Ruby Array):\n{content}"
    );
    assert!(
        !content.contains("struct AlefRubyBytes"),
        "a crate with no byte-list parameter must not emit the parameter newtype:\n{content}"
    );
}

/// magnus refuses `Vec<RString>` in both directions: a Ruby object on the Rust heap is invisible
/// to the GC, so `Vec<T>` decodes only for `T: TryConvertOwned` and encodes only for
/// `T: IntoValueFromNative`. A `Vec<Vec<u8>>` parameter decodes through the owned
/// `AlefRubyBytes` newtype and a return crosses as a `magnus::RArray`.
#[test]
fn test_byte_list_params_and_returns_use_gc_safe_types() {
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![FunctionDef {
            name: "split_pages".to_string(),
            rust_path: "test_lib::split_pages".to_string(),
            params: vec![ParamDef {
                name: "pages".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::Bytes)),
                ..ParamDef::default()
            }],
            return_type: TypeRef::Vec(Box::new(TypeRef::Bytes)),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = MagnusBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("lib.rs"))
        .unwrap()
        .content;

    assert!(
        content.contains("fn split_pages(pages: Vec<AlefRubyBytes>) -> magnus::RArray"),
        "a byte list must decode through the owned newtype and return an RArray:\n{content}"
    );
    assert!(
        content.contains("let pages = pages.into_iter().map(|value| value.0).collect::<Vec<Vec<u8>>>();"),
        "the newtype must unwrap to the core's Vec<Vec<u8>>:\n{content}"
    );
    assert!(
        content.contains("struct AlefRubyBytes(Vec<u8>);")
            && content.contains("unsafe impl magnus::try_convert::TryConvertOwned for AlefRubyBytes {}"),
        "lib.rs must define the newtype it decodes through:\n{content}"
    );
    assert!(!content.contains("Vec<magnus::RString>"), "{content}");
}
