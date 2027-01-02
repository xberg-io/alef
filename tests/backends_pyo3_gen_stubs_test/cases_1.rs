use super::*;

#[test]
fn test_basic_stubs() {
    let backend = Pyo3Backend;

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
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("name", TypeRef::String, false),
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
            doc: "Test configuration".to_string(),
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
            error_type: None,
            doc: "Process input".to_string(),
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
            name: "Mode".to_string(),
            rust_path: "test_lib::Mode".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Fast".to_string(),
                    fields: vec![],
                    doc: "Fast mode".to_string(),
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
                    name: "Accurate".to_string(),
                    fields: vec![],
                    doc: "Accurate mode".to_string(),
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
            doc: "Processing mode".to_string(),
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

    assert!(result.is_ok(), "Failed to generate type stubs");
    let files = result.unwrap();

    assert_eq!(files.len(), 1, "Expected 1 generated stub file");

    let stub_file = &files[0];
    assert!(stub_file.path.to_string_lossy().ends_with(".pyi"), "Expected .pyi file");

    let content = &stub_file.content;

    assert!(
        content.contains("# This file is auto-generated by alef"),
        "Should contain generated header"
    );
    assert!(
        !content.contains("from typing import"),
        "Should not import typing for a simple surface"
    );

    assert!(content.contains("class Config:"), "Should define Config class stub");
    assert!(
        content.contains("timeout: int"),
        "Should have timeout field with int type"
    );
    assert!(content.contains("name: str"), "Should have name field with str type");
    assert!(content.contains("def __init__(self"), "Should have __init__ signature");

    // Assert function stub — `input` shadows a builtin, so signature is multi-line with noqa
    assert!(
        content.contains("def process(\n    input: str,  # noqa: A002\n) -> str:"),
        "Should have process function stub with multi-line signature (input is a builtin)"
    );

    assert!(content.contains("class Mode:"), "Should define Mode enum class stub");
    assert!(
        content.contains("FAST: Mode = ..."),
        "Should have FAST variant typed as Mode (matches pyo3 runtime SHOUTY_SNAKE_CASE)"
    );
    assert!(
        content.contains("ACCURATE: Mode = ..."),
        "Should have ACCURATE variant typed as Mode (matches pyo3 runtime SHOUTY_SNAKE_CASE)"
    );
    assert!(
        content.contains("def __init__(self, value: int | str) -> None:"),
        "Enum should have __init__ with int | str type"
    );
}

#[test]
fn test_optional_field_stubs() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Request".to_string(),
            rust_path: "test_lib::Request".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("url", TypeRef::String, false),
                make_field("headers", TypeRef::Optional(Box::new(TypeRef::String)), true),
                make_field(
                    "timeout_ms",
                    TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
                    true,
                ),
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
            doc: "HTTP request".to_string(),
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
    assert!(result.is_ok());

    let files = result.unwrap();
    assert_eq!(files.len(), 1);

    let content = &files[0].content;

    assert!(content.contains("class Request:"), "Should define Request class stub");

    assert!(
        content.contains("url: str"),
        "Required field should have type without None"
    );

    assert!(
        (content.contains("headers: str | None") || content.contains("headers: Optional[str]")),
        "Optional str field should have Optional[str] or str | None"
    );

    assert!(
        (content.contains("timeout_ms: int | None") || content.contains("timeout_ms: Optional[int]")),
        "Optional int field should have Optional[int] or int | None"
    );

    assert!(content.contains("def __init__("), "Should have __init__ method");
    assert!(
        content.contains("= None"),
        "Optional parameters should have = None default"
    );
}

#[test]
fn test_enum_stubs() {
    let backend = Pyo3Backend;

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
                    name: "Active".to_string(),
                    fields: vec![],
                    doc: "Active status".to_string(),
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
                    doc: "Completed status".to_string(),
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
            doc: "Status enum".to_string(),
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
    assert!(result.is_ok());

    let files = result.unwrap();
    assert_eq!(files.len(), 1);

    let content = &files[0].content;

    assert!(content.contains("class Status:"), "Should define Status enum class");

    assert!(
        content.contains("PENDING: Status = ..."),
        "Should have PENDING variant typed as Status (SHOUTY_SNAKE_CASE matches pyo3 runtime)"
    );
    assert!(
        content.contains("ACTIVE: Status = ..."),
        "Should have ACTIVE variant typed as Status (SHOUTY_SNAKE_CASE matches pyo3 runtime)"
    );
    assert!(
        content.contains("COMPLETE: Status = ..."),
        "Should have COMPLETE variant typed as Status (SHOUTY_SNAKE_CASE matches pyo3 runtime)"
    );

    assert!(
        content.contains("def __init__(self, value: int | str) -> None: ..."),
        "Enum should have __init__(self, value: int | str) -> None"
    );
}

#[test]
fn test_exception_stubs() {
    let backend = Pyo3Backend;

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
            name: "LibError".to_string(),
            rust_path: "test_lib::LibError".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "Download".to_string(),
                    error_code: None,
                    message_template: None,
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: "Download error.".to_string(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "ParseFailed".to_string(),
                    error_code: None,
                    message_template: None,
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: "Parse failed.".to_string(),
                },
            ],
            doc: "Library errors.".to_string(),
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

    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok());
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("class LibError(Exception): ..."),
        "base error must derive from Exception:\n{content}"
    );
    assert!(
        content.contains("class DownloadError(LibError): ..."),
        "variant must derive from the base error:\n{content}"
    );
    assert!(
        content.contains("class ParseFailedError(LibError): ..."),
        "variant must derive from the base error:\n{content}"
    );
    assert!(
        content.find("class LibError(Exception)").unwrap() < content.find("class DownloadError(LibError)").unwrap(),
        "base must be declared before variants:\n{content}"
    );
}

#[test]
fn test_stubs_with_no_stubs_config() {
    let backend = Pyo3Backend;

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

    let mut config = make_config_with_stubs();
    config.python.as_mut().unwrap().stubs = None;

    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok());

    let files = result.unwrap();
    assert_eq!(files.len(), 0, "Should return empty when stubs config is None");
}

#[test]
fn test_type_stubs_with_vec_fields() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Collection".to_string(),
            rust_path: "test_lib::Collection".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("items", TypeRef::Vec(Box::new(TypeRef::String)), false),
                make_field(
                    "counts",
                    TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::I32))),
                    false,
                ),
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
            doc: "Collection type".to_string(),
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
    assert!(result.is_ok());

    let files = result.unwrap();
    assert_eq!(files.len(), 1);

    let content = &files[0].content;

    assert!(content.contains("class Collection:"), "Should define Collection class");

    assert!(
        content.contains("items: list[str]") || content.contains("items: List[str]"),
        "Vec<String> should map to list[str] or List[str]"
    );

    assert!(
        content.contains("counts: list[int]") || content.contains("counts: List[int]"),
        "Vec<i32> should map to list[int] or List[int]"
    );
}

#[test]
fn test_function_stubs_with_multiple_params() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "create_request".to_string(),
            rust_path: "test_lib::create_request".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "url".to_string(),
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
                    name: "method".to_string(),
                    ty: TypeRef::String,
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
                ParamDef {
                    name: "timeout".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::U32),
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
            doc: "Create request".to_string(),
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

    let config = make_config_with_stubs();

    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok());

    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("def create_request("),
        "Should define create_request function"
    );

    assert!(content.contains("url: str"), "Should have url parameter with str type");

    assert!(
        content.contains("method: str | None = None") || content.contains("method: Optional[str] = None"),
        "Optional method parameter should have = None"
    );

    assert!(
        content.contains("timeout: int | None = None") || content.contains("timeout: Optional[int] = None"),
        "Optional timeout parameter should have = None"
    );

    assert!(content.contains("-> str:"), "Function should return str");
}
