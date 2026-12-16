// ! Tests for Ruby type stub (.rbs) generation via Magnus backend. !
//! These tests verify that the `generate_type_stubs` method correctly generates
//! RBS (Ruby Type Signatures) type stubs from API surfaces. The stubs define Ruby
// ! class and method signatures for use with the built native extension. !
// ! Test coverage: ! - Basic stub generation with types, functions, and enums
//! - Ruby type mapping (Integer, String, Float, Array, Hash, Optional, etc.)
//! - Enum variant generation
//! - Opaque type stubs (methods only, no fields)
//! - Type stubs with both fields and methods
//! - Module naming conventions (crate_name -> module name)
//! - Graceful handling when stubs config is not enabled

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

/// Helper to create a basic ResolvedCrateConfig with Ruby and stubs enabled.
fn make_config_with_stubs() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"

[crates.ruby.stubs]
output = "packages/ruby/sig/"
"#,
    )
}

/// Helper to create a ResolvedCrateConfig with Ruby, stubs, and emit_docstrings enabled.
fn make_config_with_stubs_and_docs() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"

[crates.ruby.stubs]
output = "packages/ruby/sig/"
emit_docstrings = true
"#,
    )
}

#[test]
fn test_basic_rbs_stubs() {
    let backend = MagnusBackend;

    let api = ApiSurface {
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
            error_type: None,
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

    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    assert!(!files.is_empty(), "Should generate at least one file");

    let file_names: Vec<String> = files.iter().map(|f| f.path.to_string_lossy().to_string()).collect();
    assert!(
        file_names.iter().any(|f| f.ends_with("types.rbs")),
        "Should generate types.rbs file"
    );

    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(
        content.contains("# This file is auto-generated by alef"),
        "Should contain auto-generated header"
    );
    assert!(
        content.contains("# To regenerate: alef generate"),
        "Should contain regeneration instruction"
    );

    assert!(content.contains("module TestLib"), "Should declare module TestLib");

    assert!(content.contains("class Config"), "Should contain Config class");
    assert!(
        content.contains("attr_reader timeout: Integer"),
        "Should have attr_reader for timeout field"
    );
    assert!(
        content.contains("attr_reader backend: String"),
        "Should have attr_reader for backend field"
    );
    assert!(
        content.contains("def initialize: (?timeout: Integer, backend: String) -> void"),
        "Should have initialize method with correct signature"
    );

    assert!(
        content.contains("def self.process: (String input, ?Config config) -> String"),
        "Should have process function stub with correct signature"
    );

    assert!(content.contains("type enum_Backend = :Tesseract | :PaddleOcr"));

    assert!(content.contains("end"), "Should have module closing");
}

#[test]
fn test_tagged_enum_stubs_mirror_module_and_variants() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "AnalyzePolicy".to_string(),
            rust_path: "test_lib::AnalyzePolicy".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("extra", TypeRef::String, true)],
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "OperationPolicy".to_string(),
            rust_path: "test_lib::OperationPolicy".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Analyze".to_string(),
                    fields: vec![make_field("_0", TypeRef::Named("AnalyzePolicy".to_string()), false)],
                    doc: String::new(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: true,
                    sensitive: false,
                    originally_had_data_fields: true,
                    cfg: None,
                    version: Default::default(),
                },
                EnumVariant {
                    serde_untagged: false,
                    name: "Merge3".to_string(),
                    fields: vec![make_field("_0", TypeRef::Named("AnalyzePolicy".to_string()), false)],
                    doc: String::new(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: true,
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
            has_default: false,
            serde_tag: Some("operation".to_string()),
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
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok(), "Stub generation should succeed");
    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .expect("types.rbs");
    let content = &rbs_file.content;

    // The marker is a module with from_hash dispatch, never a class, and the
    // removed per-variant constructors must not be stubbed.
    assert!(
        content.contains("module OperationPolicy"),
        "tagged enum marker must be stubbed as a module"
    );
    assert!(
        !content.contains("class OperationPolicy\n"),
        "tagged enum marker must not be stubbed as a class"
    );
    assert!(
        !content.contains("from_analyze"),
        "old from_<variant> constructor must not be stubbed"
    );
    assert!(content.contains("def self.from_hash: (untyped hash) -> untyped"));
    // Variant classes include the module and expose value + predicates + ctor.
    assert!(content.contains("class OperationPolicyAnalyze"));
    assert!(content.contains("include OperationPolicy"));
    assert!(content.contains("attr_reader value: AnalyzePolicy"));
    assert!(content.contains("def analyze?: () -> bool"));
    assert!(content.contains("def merge3?: () -> bool"));
    assert!(content.contains("def self.new: (value: AnalyzePolicy) -> OperationPolicyAnalyze"));
}

fn tagged_enum_stub(fields: Vec<FieldDef>) -> String {
    let api = ApiSurface {
        crate_name: "test_lib".into(),
        enums: vec![EnumDef {
            name: "Event".into(),
            rust_path: "test_lib::Event".into(),
            serde_tag: Some("kind".into()),
            variants: vec![EnumVariant {
                name: "Ready".into(),
                fields,
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![FunctionDef {
            name: "event".into(),
            return_type: TypeRef::Named("Event".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    MagnusBackend
        .generate_type_stubs(&api, &make_config_with_stubs())
        .unwrap()
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap()
        .content
}

#[test]
fn tagged_unit_enum_preserves_symbol_alias_and_references() {
    let stub = tagged_enum_stub(vec![]);
    assert!(stub.contains("type enum_Event = :Ready"), "{stub}");
    assert!(stub.contains("def self.event: () -> enum_Event"), "{stub}");
    assert!(!stub.contains("module Event"), "{stub}");
    assert!(!stub.contains("class EventReady"), "{stub}");
}

#[test]
fn tagged_data_enum_preserves_decoded_json_members() {
    let stub = tagged_enum_stub(vec![
        make_field("payload", TypeRef::Json, false),
        make_field("items", TypeRef::Vec(Box::new(TypeRef::Json)), false),
        make_field("extra", TypeRef::Optional(Box::new(TypeRef::Json)), true),
    ]);
    assert!(stub.contains("attr_reader payload: json_value"), "{stub}");
    assert!(stub.contains("attr_reader items: Array[json_value]"), "{stub}");
    assert!(stub.contains("attr_reader extra: json_value?"), "{stub}");
    assert!(
        stub.contains(
            "def self.new: (payload: json_value, items: Array[json_value], extra: json_value?) -> EventReady"
        ),
        "{stub}"
    );
}

#[test]
fn test_type_mapping_in_stubs() {
    let backend = MagnusBackend;

    let api = ApiSurface {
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
                make_field("f64_val", TypeRef::Primitive(PrimitiveType::F64), false),
                make_field("bool_val", TypeRef::Primitive(PrimitiveType::Bool), false),
                make_field("string_val", TypeRef::Optional(Box::new(TypeRef::String)), false),
                make_field("vec_val", TypeRef::Vec(Box::new(TypeRef::String)), false),
                make_field("option_val", TypeRef::Optional(Box::new(TypeRef::String)), false),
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

    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(
        content.contains("attr_reader u32_val: Integer"),
        "u32 should map to Integer"
    );
    assert!(
        content.contains("attr_reader i64_val: Integer"),
        "i64 should map to Integer"
    );
    assert!(
        content.contains("attr_reader f64_val: Float"),
        "f64 should map to Float"
    );
    assert!(
        content.contains("attr_reader bool_val: bool"),
        "bool should map to bool"
    );
    assert!(
        content.contains("attr_reader string_val: String?"),
        "Optional<String> should map to String?"
    );
    assert!(
        content.contains("attr_reader vec_val: Array[String]"),
        "Vec<String> should map to Array[String]"
    );
    assert!(
        content.contains("attr_reader option_val: String?"),
        "Option<String> should map to String?"
    );

    assert!(
        content.contains("def initialize: (u32_val: Integer, i64_val: Integer, f64_val: Float, bool_val: bool, string_val: String?, vec_val: Array[String], option_val: String?) -> void"),
        "Initialize should have all typed parameters"
    );
}

#[test]
fn test_enum_stubs() {
    let backend = MagnusBackend;

    let api = ApiSurface {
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
                EnumVariant {
                    serde_untagged: false,
                    name: "Failed".to_string(),
                    fields: vec![],
                    doc: "Failed status".to_string(),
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

    let config = make_config_with_stubs_and_docs();
    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(content.contains("type enum_Status = :Pending | :Processing | :Complete | :Failed"));

    assert!(
        content.contains("# Processing status"),
        "Should include enum documentation"
    );
}

#[test]
fn test_opaque_type_stubs() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Processor".to_string(),
            rust_path: "test_lib::Processor".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![
                MethodDef {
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
                },
                MethodDef {
                    name: "new".to_string(),
                    params: vec![ParamDef {
                        name: "config".to_string(),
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
                    return_type: TypeRef::Named("Processor".to_string()),
                    original_return_type: None,
                    is_async: false,
                    is_static: true,
                    error_type: None,
                    doc: "Create processor".to_string(),
                    receiver: None,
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

    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(content.contains("class Processor"), "Should contain Processor class");

    assert!(
        !content.contains("attr_reader") || !content[content.find("class Processor").unwrap()..].contains("attr_"),
        "Opaque types should not have field accessors"
    );

    assert!(
        content.contains("def process: (String input) -> String"),
        "Should have instance method process"
    );

    // A plain opaque type (not a variant wrapper) never gets a generated Ruby wrapper for its
    // static `new` — `gen_opaque_struct_methods` (classes/mod.rs) skips every `is_static` method
    // with no else branch, so `Processor.new` is never registered on the extension. Stubbing it
    // here would promise a method that raises `NoMethodError` at runtime; see `gen_opaque_type_stub`
    // (gen_stubs.rs) and its sibling unit test
    // `non_opaque_static_method_other_than_new_is_never_stubbed`. ~keep
    assert!(
        !content.contains("def self.new"),
        "A plain opaque type's static `new` has no runtime binding and must not be stubbed"
    );
}

#[test]
fn test_rbs_stubs_without_config() {
    let backend = MagnusBackend;

    let api = ApiSurface {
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

    let config = resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"
"#,
    );

    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok(), "Should handle missing stubs config gracefully");

    let files = result.unwrap();
    assert!(
        files.is_empty(),
        "Should return empty file list when stubs are not configured"
    );
}

#[test]
fn test_type_with_methods_and_fields() {
    let backend = MagnusBackend;

    let api = ApiSurface {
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

    let config = make_config_with_stubs_and_docs();
    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(content.contains("class Store"), "Should contain Store class");

    assert!(content.contains("# A data store"), "Should include class documentation");

    assert!(
        content.contains("attr_reader name: String"),
        "Should have attr_reader for name"
    );
    assert!(
        content.contains("attr_reader count: Integer"),
        "Should have attr_reader for count"
    );

    assert!(
        content.contains("def initialize: (name: String, count: Integer) -> void"),
        "Should have initialize with typed parameters"
    );

    assert!(
        content.contains("def get_name: () -> String"),
        "Should have get_name instance method"
    );
    assert!(
        content.contains("def increment: (Integer amount) -> Integer"),
        "Should have increment instance method"
    );
}

#[test]
fn test_multiline_doc_comment_is_valid_rbs() {
    let backend = MagnusBackend;

    let multiline_doc = "First line of the doc.\n\nSecond paragraph here.\nThird line.".to_string();

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Client".to_string(),
            rust_path: "test_lib::Client".to_string(),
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
            doc: multiline_doc,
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
            name: "Mode".to_string(),
            rust_path: "test_lib::Mode".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                serde_untagged: false,
                name: "Fast".to_string(),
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
            doc: "Multi-line enum doc.\nSecond line.".to_string(),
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

    let config = make_config_with_stubs_and_docs();
    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    let bare_prose_fragments = ["Second paragraph here.", "Third line.", "Second line."];
    for fragment in bare_prose_fragments {
        for line in content.lines() {
            let trimmed = line.trim();
            assert!(trimmed != fragment, "Bare prose leaked into RBS output: {line:?}");
        }
    }

    assert!(
        content.contains("    # First line of the doc."),
        "First doc line should be prefixed"
    );
    assert!(
        content.contains("    # Second paragraph here."),
        "Second doc line should be prefixed"
    );
    assert!(
        content.contains("    # Third line."),
        "Third doc line should be prefixed"
    );
    assert!(
        content.contains("    # Multi-line enum doc."),
        "Enum first doc line should be prefixed"
    );
    assert!(
        content.contains("    # Second line."),
        "Enum second doc line should be prefixed"
    );
}

#[test]
fn test_module_naming_from_crate_name() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my_awesome_lib".to_string(),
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

    let config = resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "my_awesome_lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "my_awesome_lib"

[crates.ruby.stubs]
output = "packages/ruby/sig/"
"#,
    );

    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok());

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(
        content.contains("module MyAwesomeLib"),
        "snake_case crate name should produce PascalCase module"
    );
}

#[test]
fn test_rbs_uses_original_public_name_for_suffixed_async_helper() {
    let backend = MagnusBackend;
    let api = ApiSurface {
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

    let content = backend.generate_type_stubs(&api, &make_config_with_stubs()).unwrap()[0]
        .content
        .clone();

    assert!(
        content.contains("def self.extract: (String input) -> String"),
        "RBS must expose the original public function name:\n{content}"
    );
    assert!(
        !content.contains("def self.extract_async:"),
        "RBS must not expose the generated helper name:\n{content}"
    );
}

/// Regression: `[crates.ruby].exclude_functions` must hide a function from `sig/types.rbs`,
/// not just from `lib.rs`.
///
/// `generate_bindings` and the module-init emitter both drop excluded functions, but
/// `generate_type_stubs` read `api.functions` unfiltered — so an excluded function was
/// absent from the built extension yet still declared in the RBS stub, leaving Steep
/// type-checking callers against a method that does not exist at runtime. xberg hit this
/// with `embed_sparse_async`, which was correctly absent from every `.rb` file and present
/// in `sig/types.rbs`.
#[test]
fn excluded_functions_are_absent_from_the_rbs_stub() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"
exclude_functions = ["embed_sparse_async"]

[crates.ruby.stubs]
output = "packages/ruby/sig/"
"#,
    );

    let make_fn = |name: &str| FunctionDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        return_type: TypeRef::String,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![make_fn("embed_sparse_async"), make_fn("other_func")],
        ..Default::default()
    };

    let files = MagnusBackend.generate_type_stubs(&api, &config).unwrap();
    let stub = files
        .iter()
        .find(|file| file.path.ends_with("types.rbs"))
        .expect("types.rbs must be emitted");

    assert!(
        !stub.content.contains("embed_sparse_async"),
        "an excluded function must not be declared in the RBS stub:\n{}",
        stub.content
    );
    assert!(
        stub.content.contains("other_func"),
        "a function not excluded must still be declared in the RBS stub:\n{}",
        stub.content
    );
}

#[path = "backends_magnus_gen_stubs/trait_bridge.rs"]
mod trait_bridge;
