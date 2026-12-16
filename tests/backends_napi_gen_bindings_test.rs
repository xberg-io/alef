use alef::backends::napi::NapiBackend;
use alef::core::backend::{Backend, PostBuildStep};
use alef::core::config::{NewAlefConfig, NodeCapsuleTypeConfig, NodeConfig, ResolvedCrateConfig};
use alef::core::ir::*;
use std::collections::HashMap;

fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    make_field_with_doc(name, ty, optional, "")
}

fn make_field_with_doc(name: &str, ty: TypeRef, optional: bool, doc: &str) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional,
        default: None,
        doc: doc.to_string(),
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

fn make_config() -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["node"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.node]
package_name = "test-lib"
"#,
    )
    .unwrap();
    cfg.resolve().unwrap().remove(0)
}

#[test]
fn build_config_patches_const_enum_declarations() {
    let backend = NapiBackend;
    let build_config = backend.build_config().expect("NAPI backend should have build config");
    let enum_patch = build_config
        .post_build
        .iter()
        .find_map(|step| match step {
            PostBuildStep::PatchFile { path, find, replace }
                if *path == "index.d.ts" && *find == "export declare const enum" =>
            {
                Some(*replace)
            }
            _ => None,
        })
        .expect("index.d.ts const enum patch should be configured");

    assert_eq!(enum_patch, "export declare enum");
}

#[test]
fn test_basic_generation() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), true),
                make_field("backend", TypeRef::String, true),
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
            name: "extract_file".to_string(),
            rust_path: "test_lib::extract_file".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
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
            error_type: Some("Error".to_string()),
            doc: "Extract text from file".to_string(),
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

    let config = make_config();

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "Generation should succeed");

    let files = result.unwrap();
    assert!(!files.is_empty(), "Should generate files");

    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some(), "Should generate lib.rs");

    let lib_rs_content = lib_rs.unwrap().content.as_str();

    assert!(
        lib_rs_content.contains("#[napi("),
        "Should contain #[napi(...)] attributes"
    );
    assert!(
        lib_rs_content.contains("napi_derive::napi"),
        "Should import napi_derive::napi"
    );
    assert!(
        lib_rs_content.contains("JsConfig"),
        "Should contain JsConfig type (Js-prefixed)"
    );
    assert!(
        lib_rs_content.contains("JsMode"),
        "Should contain JsMode enum (Js-prefixed)"
    );
    assert!(
        lib_rs_content.contains("extractFile"),
        "Should contain extractFile function (camelCase)"
    );
    assert!(
        lib_rs_content.contains("napi(object, js_name"),
        "Non-opaque structs should use napi(object, js_name = ...) attribute"
    );
    assert!(
        lib_rs_content.contains("napi(string_enum, js_name"),
        "Enums should use napi(string_enum, js_name = ...) attribute"
    );
}

#[test]
fn test_bytes_struct_fields_use_jsbytes_and_modern_ts_types() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "UploadFile".to_string(),
            rust_path: "test_lib::UploadFile".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("content", TypeRef::Bytes, false),
                make_field("maybe_content", TypeRef::Optional(Box::new(TypeRef::Bytes)), true),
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
            has_serde: true,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: "Upload file.".to_string(),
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

    let files = backend.generate_bindings(&api, &make_config()).unwrap();
    let lib_rs = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .unwrap();
    let content = lib_rs.content.as_str();

    assert!(content.contains("pub struct JsBytes(pub Vec<u8>);"), "{content}");
    assert!(content.contains("pub content: JsBytes,"), "{content}");
    assert!(content.contains("pub maybe_content: Option<JsBytes>,"), "{content}");
    assert!(
        content.contains(r#"#[napi(ts_type = "Uint8Array | Buffer | Array<number>")]"#),
        "{content}"
    );
    assert!(
        content.contains(r#"ts_type = "Uint8Array | Buffer | Array<number> | null | undefined""#),
        "{content}"
    );
    assert!(
        !content.contains("serde_bytes"),
        "bare/optional bytes fields should use JsBytes, not serde_bytes attrs:\n{content}"
    );
    assert!(
        content.contains("napi::bindgen_prelude::Buffer::from(val.0)"),
        "a returned bytes field must cross as a Buffer, not a per-byte number array:\n{content}"
    );
}

#[test]
fn dts_preserves_native_argument_order_for_defaultable_config_param() {
    let backend = NapiBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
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
            name: "process_document".to_string(),
            rust_path: "test_lib::process_document".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "path".to_string(),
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
                },
                ParamDef {
                    name: "mime_type".to_string(),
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
                    name: "config".to_string(),
                    ty: TypeRef::Named("Config".to_string()),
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
            ],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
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
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let dts = backend.generate_type_stubs(&api, &make_config()).unwrap()[0]
        .content
        .clone();
    assert!(
        dts.contains(
            "processDocument(path: string, mimeType?: string | undefined | null, config?: Config | undefined | null)"
        ),
        "processDocument declaration must preserve native order from IR-derived defaultability:\n{dts}"
    );
    assert!(
        !dts.contains("mimeType?: string | undefined | null, config: Config"),
        "processDocument declaration must not emit TS1016-invalid optional-before-required params:\n{dts}"
    );
    assert!(
        !dts.contains("extractFile("),
        "test fixture must prove behavior without extract_file-specific naming:\n{dts}"
    );
}

#[test]
fn test_type_mapping() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Numbers".to_string(),
            rust_path: "test_lib::Numbers".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("u32_val", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("i64_val", TypeRef::Primitive(PrimitiveType::I64), false),
                make_field("string_val", TypeRef::String, true),
                make_field("string_list", TypeRef::Vec(Box::new(TypeRef::String)), false),
                make_field("opt_string", TypeRef::Optional(Box::new(TypeRef::String)), true),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    for expected in [
        "pub struct JsNumbers {",
        "pub u32_val: u32",
        "pub i64_val: AlefNapiInt64",
        "pub string_val: Option<String>",
        "pub string_list: Vec<String>",
        "pub opt_string: Option<String>",
    ] {
        assert!(
            content.contains(expected),
            "expected `{expected}` in the emitted bindings; got:\n{content}"
        );
    }
}

#[test]
fn test_enum_generation() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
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
            doc: "Task status".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(content.contains("Status"), "Should contain Status enum");
    assert!(content.contains("Pending"), "Should contain Pending variant");
    assert!(content.contains("Active"), "Should contain Active variant");
    assert!(content.contains("Complete"), "Should contain Complete variant");
    assert!(
        content.contains("napi(string_enum, js_name"),
        "Should use napi(string_enum, js_name = ...) attribute"
    );
}

#[test]
fn test_binding_excluded_field_is_hidden_from_napi_api() {
    let backend = NapiBackend;
    let mut hidden = make_field("cursor", TypeRef::String, false);
    hidden.binding_excluded = true;
    hidden.binding_exclusion_reason = Some("marked with #[alef(skip)]".to_string());

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "UploadFile".to_string(),
            rust_path: "test_lib::UploadFile".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("filename", TypeRef::String, false), hidden],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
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
        functions: vec![FunctionDef {
            name: "accept_upload".to_string(),
            rust_path: "test_lib::accept_upload".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "file".to_string(),
                ty: TypeRef::Named("UploadFile".to_string()),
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
    let rust = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .unwrap()
        .content
        .as_str();
    let stub_files = backend.generate_type_stubs(&api, &config).unwrap();
    let dts = stub_files[0].content.as_str();

    assert!(
        !rust.contains("pub cursor:"),
        "binding-excluded fields must not be public NAPI object fields"
    );
    assert!(
        !dts.contains("cursor"),
        "binding-excluded fields must not appear in TypeScript declarations"
    );
    assert!(
        rust.contains("cursor: Default::default()"),
        "binding→core conversion must default hidden core fields"
    );
}

#[test]
fn test_generated_header() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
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
    assert!(result.is_ok());

    let files = result.unwrap();

    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let lib_rs_file = lib_rs.unwrap();
    assert!(
        !lib_rs_file.generated_header,
        "lib.rs should have generated_header: false"
    );
}

#[test]
fn test_async_function() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "process_async".to_string(),
            rust_path: "test_lib::process_async".to_string(),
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
            is_async: true,
            error_type: Some("Error".to_string()),
            doc: "Async processor".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(
        content.contains("async fn process_async"),
        "Should contain async function"
    );
    assert!(
        content.contains("tokio") || content.contains("spawn_blocking"),
        "Should include tokio runtime support for async"
    );
    assert!(content.contains("#[napi"), "Async function should have napi attribute");
}

#[test]
fn test_methods_generation() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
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
                    is_async: false,
                    is_static: false,
                    error_type: Some("Error".to_string()),
                    doc: "Process data".to_string(),
                    receiver: Some(alef::core::ir::ReceiverKind::Ref),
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
                },
                MethodDef {
                    name: "create".to_string(),
                    params: vec![],
                    return_type: TypeRef::Named("Processor".to_string()),
                    original_return_type: None,
                    is_async: false,
                    is_static: true,
                    error_type: None,
                    doc: "Create processor".to_string(),
                    receiver: None,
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
            doc: "Text processor".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(
        content.contains("struct JsProcessor"),
        "Should contain opaque struct JsProcessor"
    );
    assert!(
        content.contains("impl JsProcessor"),
        "Should contain impl block for JsProcessor"
    );
    assert!(content.contains("fn process"), "Should contain instance method process");
    assert!(content.contains("fn create"), "Should contain static method create");
    assert!(content.contains("#[napi"), "Methods should have napi attributes");
    assert!(
        content.contains("Arc"),
        "Opaque types should use Arc for interior mutability"
    );
}

#[test]
fn test_error_types() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "risky_operation".to_string(),
            rust_path: "test_lib::risky_operation".to_string(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: Some("ProcessError".to_string()),
            doc: "Operation that can fail".to_string(),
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
            name: "ProcessError".to_string(),
            rust_path: "test_lib::ProcessError".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    name: "NotFound".to_string(),
                    error_code: None,
                    fields: vec![],
                    doc: "Item not found".to_string(),
                    message_template: Some("not found".to_string()),
                    has_source: false,
                    has_from: false,
                    is_unit: true,
                    is_tuple: false,
                },
                ErrorVariant {
                    name: "InvalidInput".to_string(),
                    error_code: None,
                    fields: vec![make_field("reason", TypeRef::String, false)],
                    doc: "Invalid input provided".to_string(),
                    message_template: Some("invalid: {0}".to_string()),
                    has_source: false,
                    has_from: false,
                    is_unit: false,
                    is_tuple: false,
                },
            ],
            doc: "Processing error".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(
        content.contains("ProcessError") || content.contains("map_err"),
        "Should contain error handling for ProcessError"
    );
    assert!(
        content.contains("napi::Error") || content.contains("GenericFailure"),
        "Should contain NAPI error conversion"
    );
    assert!(
        content.contains("NotFound") || content.contains("InvalidInput"),
        "Should contain error variant handling"
    );
}

#[test]
fn test_opaque_type() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Handle".to_string(),
            rust_path: "test_lib::Handle".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "get_value".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: "Get handle value".to_string(),
                receiver: Some(alef::core::ir::ReceiverKind::Ref),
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
            doc: "Opaque handle type".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(
        content.contains("struct JsHandle") && content.contains("Arc"),
        "Opaque type should be JsHandle wrapped in Arc"
    );
    assert!(
        content.contains("impl JsHandle"),
        "Should have impl block for opaque JsHandle"
    );
    assert!(
        content.contains("#[napi]") && content.contains("impl JsHandle"),
        "Opaque impl block should have napi attribute"
    );
    assert!(
        content.contains("self.inner") || content.contains("get_value"),
        "Opaque method should delegate to inner type"
    );
}

#[test]
fn test_optional_and_default_fields() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Options".to_string(),
            rust_path: "test_lib::Options".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), true),
                make_field("retries", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("max_size", TypeRef::Primitive(PrimitiveType::U64), true),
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
            doc: "Configuration with defaults".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(
        content.contains("struct JsOptions"),
        "Should contain Options struct with Js prefix"
    );
    assert!(
        content.contains("Option<") || content.contains("timeout"),
        "Fields should be wrapped in Option for types with defaults"
    );
    assert!(
        content.contains("napi(object, js_name"),
        "Non-opaque struct should use napi(object, js_name = ...)"
    );
    assert!(
        content.contains("impl Default for JsOptions") || content.contains("Default)]"),
        "Type with has_default should derive Default or have an impl; got:\n{content}"
    );
}

#[test]
fn test_async_method() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "AsyncWorker".to_string(),
            rust_path: "test_lib::AsyncWorker".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "process_async".to_string(),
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
                is_async: true,
                is_static: false,
                error_type: None,
                doc: "Async process".to_string(),
                receiver: Some(alef::core::ir::ReceiverKind::Ref),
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
            doc: "Async worker".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(
        content.contains("async fn process_async"),
        "Should contain async method"
    );
    assert!(
        content.contains("tokio") || content.contains("spawn_blocking"),
        "Should include tokio support for async methods"
    );
    assert!(
        content.contains("impl JsAsyncWorker"),
        "Should have impl block for opaque async worker"
    );
}

#[test]
fn test_static_method_with_error() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Factory".to_string(),
            rust_path: "test_lib::Factory".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "from_config".to_string(),
                params: vec![ParamDef {
                    name: "config_path".to_string(),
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
                return_type: TypeRef::Named("Factory".to_string()),
                original_return_type: None,
                is_async: false,
                is_static: true,
                error_type: Some("Error".to_string()),
                doc: "Create from config".to_string(),
                receiver: None,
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
            doc: "Factory type".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(content.contains("fn from_config"), "Should contain static method");
    assert!(
        content.contains("map_err") || content.contains("GenericFailure"),
        "Static method with error should have error conversion"
    );
    assert!(
        content.contains("JsFactory") || content.contains("Arc"),
        "Static method returning opaque type should wrap in Js and Arc"
    );
}

#[test]
fn test_map_types() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field(
                "settings",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                false,
            )],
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
            doc: "Config with map".to_string(),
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
    let lib_rs = files.iter().find(|f| f.path.to_string_lossy().ends_with("lib.rs"));
    assert!(lib_rs.is_some());

    let content = lib_rs.unwrap().content.as_str();

    assert!(content.contains("HashMap"), "Should import HashMap for Map types");
    assert!(content.contains("settings"), "Should contain settings field for map");
}

/// Regression test: tagged enum where each variant holds a different Named struct type
/// (all in the same positional field `_0`) must generate `.into()` conversions, not
/// `serde_json::from_str`. The binding struct stores `Option<JsXxx>`, not `Option<String>`.
#[test]
fn test_tagged_enum_different_named_types_per_variant_uses_into_not_serde_json() {
    let backend = NapiBackend;

    // #[serde(tag = "role")] #[serde(rename = "system")]  System(SystemMessage),
    //     #[serde(rename = "user")]    User(UserMessage),
    let make_variant = |name: &str, rename: &str, struct_name: &str| EnumVariant {
        serde_untagged: false,
        name: name.to_string(),
        fields: vec![FieldDef {
            version: Default::default(),
            name: "_0".to_string(),
            ty: TypeRef::Named(struct_name.to_string()),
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
        serde_rename: Some(rename.to_string()),
        binding_excluded: false,
        binding_exclusion_reason: None,
        // The extractor sets `is_tuple` and names the field `_0` TOGETHER for `Fields::Unnamed`.
        // With the flag left false this fixture modelled a named-fields variant whose field is
        // literally called `_0`, which serde does not flatten -- so the nested shape was emitted
        // and the `pub content: Option<String>` assertion below passed vacuously off the
        // `JsSystemMessage`/`JsUserMessage` structs' own fields rather than off any flattening.
        // ~keep
        is_tuple: true,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    };

    let make_type = |name: &str| TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        fields: vec![make_field("content", TypeRef::String, false)],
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
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![make_type("SystemMessage"), make_type("UserMessage")],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "test_lib::Message".to_string(),
            original_rust_path: String::new(),
            serde_tag: Some("role".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            methods: vec![],
            doc: String::new(),
            cfg: None,
            variants: vec![
                make_variant("System", "system", "SystemMessage"),
                make_variant("User", "user", "UserMessage"),
                // A struct variant, which serde never flattens. It keeps the enum only PARTIALLY
                // flattened, so it stays on the nominal `#[napi(object)]` path that emits the
                // `From` impls this test inspects. Without it every data variant would flatten,
                // the enum would route to the `serde_json::Value` passthrough, and there would be
                // no destructure left to assert a qualified path on. ~keep
                EnumVariant {
                    fields: vec![make_field("tool_name", TypeRef::String, false)],
                    name: "Tool".to_string(),
                    serde_rename: Some("tool".to_string()),
                    is_tuple: false,
                    ..make_variant("Tool", "tool", "ToolMessage")
                },
            ],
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

    let config = make_config();

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "generate_bindings should succeed");

    let files = result.unwrap();
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .unwrap()
        .content
        .as_str();

    assert!(
        !content.contains("serde_json::from_str"),
        "binding→core conversion should use typed .into() conversion for single-tuple Named variants"
    );
    assert!(
        !content.contains("serde_json::to_string"),
        "core→binding conversion should use typed .into() conversion for single-tuple Named variants"
    );
    // `Message` is internally tagged, so serde merges each payload's own fields as siblings of
    // the tag instead of nesting them under a per-variant key -- there is no `system:`/`user:`
    // field to assert any more. The property this test exists to protect is unchanged: the
    // payload reaches the binding as its CONCRETE type, never a `serde_json` round-trip. Assert
    // that on the flattened field and on both typed destructures. ~keep
    assert!(
        content.contains("pub content: Option<String>"),
        "flattened payload field must keep its concrete binding type\n--- GENERATED ---\n{content}"
    );
    // Both directions must name the payload by its QUALIFIED path, not its short name. The
    // binding crate has only `core_import` in scope, so a payload that is not re-exported at the
    // core crate's root (`xberg::pdf::metadata::PdfMetadata`) fails to resolve as a bare name --
    // E0422, 42 of them, the whole enum. Asserting the short name cannot catch that: it is a
    // substring of the qualified form and passes either way. ~keep
    for payload in ["SystemMessage", "UserMessage"] {
        assert!(
            content.contains(&format!("let test_lib::{payload} {{ content, .. }} =")),
            "core->binding destructure must use the qualified payload path\n--- GENERATED ---\n{content}"
        );
        assert!(
            content.contains(&format!("test_lib::{payload} {{ content:")),
            "binding->core struct literal must use the qualified payload path\n--- GENERATED ---\n{content}"
        );
    }
}

fn make_trait_def_napi(name: &str, methods: Vec<MethodDef>) -> TypeDef {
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

fn make_method_napi(name: &str, return_type: TypeRef, has_error: bool, has_default: bool) -> MethodDef {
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

fn make_async_method_napi(name: &str, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params: vec![],
        return_type,
        original_return_type: None,
        is_async: true,
        is_static: false,
        error_type: Some("Box<dyn std::error::Error + Send + Sync>".to_string()),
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

fn make_api_napi() -> ApiSurface {
    ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "NodeContext".to_string(),
            rust_path: "my_lib::NodeContext".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("depth", TypeRef::Primitive(PrimitiveType::U32), false)],
            methods: vec![],
            is_opaque: false,
            is_clone: false,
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
        }],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "VisitResult".to_string(),
            rust_path: "my_lib::VisitResult".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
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

fn make_visitor_method_napi(name: &str) -> MethodDef {
    let mut method = make_method_napi(name, TypeRef::Named("VisitResult".to_string()), false, true);
    method.params = vec![ParamDef {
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
    }];
    method
}

fn make_plugin_bridge_cfg(trait_name: &str) -> alef::core::config::TraitBridgeConfig {
    alef::core::config::TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("my_lib::get_registry".to_string()),
        register_fn: Some(format!("register_{}", trait_name.to_lowercase())),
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

fn make_visitor_bridge_cfg(trait_name: &str, type_alias: &str) -> alef::core::config::TraitBridgeConfig {
    alef::core::config::TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,

        unregister_fn: None,

        clear_fn: None,
        type_alias: Some(type_alias.to_string()),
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
fn test_napi_visitor_bridge_produces_visitor_struct() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("HtmlVisitor", vec![make_visitor_method_napi("visit_node")]);
    let bridge_cfg = make_visitor_bridge_cfg("HtmlVisitor", "HtmlVisitor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("JsHtmlVisitorBridge"),
        "visitor bridge struct must be named Js{{TraitName}}Bridge"
    );
    assert!(
        code.code.contains("impl my_lib::HtmlVisitor for JsHtmlVisitorBridge"),
        "visitor bridge must implement the trait"
    );
}

#[test]
fn test_napi_visitor_bridge_has_obj_field() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("HtmlVisitor", vec![make_visitor_method_napi("visit_node")]);
    let bridge_cfg = make_visitor_bridge_cfg("HtmlVisitor", "HtmlVisitor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code
            .contains("obj_ref: Option<napi::bindgen_prelude::ObjectRef<false>>"),
        "NAPI visitor bridge must store a persistent ObjectRef"
    );
}

#[test]
fn test_napi_sync_slow_path_waits_off_the_async_worker() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("crate::alef_run_off_worker(|| {"),
        "the non-JS-thread slow path must wait for the threadsafe call off the async worker:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("return crate::alef_run_off_worker"),
        "the helper call is the tail expression; a return would trip clippy::needless_return:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("\nlet __payload ="),
        "the send/recv body must sit inside the helper closure:\n{}",
        code.code
    );
    assert!(
        code.code
            .contains("match __rx.recv_timeout(std::time::Duration::from_millis(250))"),
        "the slow path must keep a bounded reply wait:\n{}",
        code.code
    );
    assert!(
        code.code.contains("if __tsfn.aborted() {"),
        "the bounded wait must observe an aborted threadsafe call:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("match __rx.recv() {"),
        "a plain recv() can hang when napi aborts a queued call without dropping its sender:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("return match"),
        "the settled reply match must be the closure tail, not a needless return:\n{}",
        code.code
    );
}

/// napi-rs can abort a queued threadsafe call during environment teardown without running the
/// callback, so its sender is never dropped. The slow path must therefore return from the
/// `aborted()` arm of a bounded wait instead of blocking a plain `recv()`. ~keep
#[test]
fn test_napi_sync_slow_path_returns_when_the_threadsafe_call_is_aborted() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    let aborted = code
        .code
        .find("if __tsfn.aborted() {")
        .expect("the slow path must check whether the threadsafe call was aborted");
    let branch_end = code.code[aborted..]
        .find('}')
        .map(|offset| aborted + offset)
        .unwrap_or(code.code.len());
    let branch = &code.code[aborted..branch_end];
    assert!(
        branch.contains("return "),
        "an aborted call must return the timeout error instead of waiting forever:\n{}",
        code.code
    );
}

/// A struct parameter that the bridge method takes by value is consumed into the owned payload;
/// cloning it there deep-copied the whole DTO for a value the method body never uses again. ~keep
#[test]
fn test_napi_by_value_struct_param_moves_into_the_payload() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let mut method = make_method_napi("apply", TypeRef::Unit, true, false);
    method.is_async = true;
    method.params = vec![ParamDef {
        name: "document".to_string(),
        ty: TypeRef::Named("NodeContext".to_string()),
        is_ref: false,
        ..Default::default()
    }];
    let trait_def = make_trait_def_napi("DocumentProcessor", vec![method]);
    let bridge_cfg = make_plugin_bridge_cfg("DocumentProcessor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("let __payload = (document,);"),
        "a by-value struct param must move into the payload:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("let __payload = (document.clone(),);"),
        "a by-value struct param must not be cloned into the payload:\n{}",
        code.code
    );
}

#[test]
fn test_napi_plugin_crate_emits_worker_offload_helper() {
    let mut api = make_api_napi();
    api.types.push(make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    ));
    let mut config = make_config();
    config.replace_trait_bridges(vec![make_plugin_bridge_cfg("OcrBackend")]);

    let lib = NapiBackend
        .generate_bindings(&api, &config)
        .expect("napi binding generation must succeed")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("napi backend must emit lib.rs")
        .content;

    assert!(
        lib.contains("fn alef_run_off_worker<F, R>"),
        "the sync bridge calls crate::alef_run_off_worker, so lib.rs must define it:\n{lib}"
    );
    assert!(
        lib.contains("crate::alef_run_off_worker(|| {"),
        "the generated sync bridge must route through the helper:\n{lib}"
    );
    assert!(
        !lib.contains("return crate::alef_run_off_worker"),
        "the helper call is the tail expression; a return would trip clippy::needless_return:\n{lib}"
    );
}

#[test]
fn test_napi_plugin_bridge_produces_wrapper_struct_with_obj_ref_and_cached_name() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("pub struct JsOcrBackendBridge"),
        "plugin bridge wrapper struct must be JsOcrBackendBridge"
    );
    assert!(
        code.code.contains("obj_ref:"),
        "plugin bridge wrapper must hold a persistent 'obj_ref' (ObjectRef), not a borrowed 'inner'"
    );
    assert!(
        !code.code.contains("Object<'static>"),
        "plugin bridge wrapper must NOT store a borrowed Object<'static> (pins the event loop)"
    );
    assert!(
        code.code.contains("cached_name: String"),
        "plugin bridge wrapper must have a 'cached_name: String' field"
    );
}

#[test]
fn napi_plugin_bridge_preserves_callback_errors_with_a_source_constructor() {
    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![
            make_method_napi("process_sync", TypeRef::String, true, false),
            make_async_method_napi("process_async", TypeRef::String),
        ],
    );
    let mut api = make_api_napi();
    api.types.push(trait_def);
    let mut config = make_config();
    let mut bridge = make_plugin_bridge_cfg("OcrBackend");
    bridge.super_trait = None;
    bridge.unregister_fn = Some("unregister_ocr_backend".to_owned());
    bridge.clear_fn = Some("clear_ocr_backends".to_owned());
    config.push_trait_bridge(bridge);
    config.error_type = Some("BackendError".to_owned());
    config.error_constructor = Some("test_lib::BackendError::new({msg}, {source})".to_owned());

    let files = NapiBackend.generate_bindings(&api, &config).unwrap();
    let lib = &files
        .iter()
        .find(|file| file.path.ends_with("src/lib.rs"))
        .unwrap()
        .content;
    assert!(!lib.contains("{source}"), "unexpanded source placeholder");
    assert_eq!(lib.matches("Some(Box::new(e)").count(), 4, "{lib}");
    assert!(lib.contains("downcast_ref::<test_lib::BackendError>()"), "{lib}");
    assert!(lib.contains("downcast_ref::<napi::Error>()"), "{lib}");
    assert!(lib.contains("std::error::Error::source"), "{lib}");
    assert!(
        lib.contains(r#"alef_napi_lifecycle_error(e, "Failed to register backend: ")"#),
        "{lib}"
    );
    assert_eq!(lib.matches(r#"alef_napi_lifecycle_error(e, "")"#).count(), 2, "{lib}");
}

#[test]
fn test_napi_plugin_bridge_generates_super_trait_impl() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("impl my_lib::Plugin for JsOcrBackendBridge"),
        "plugin bridge must implement Plugin super-trait"
    );
    assert!(code.code.contains("fn name("), "Plugin impl must contain name()");
    assert!(
        code.code.contains("fn initialize("),
        "Plugin impl must contain initialize()"
    );
    assert!(
        code.code.contains("fn shutdown("),
        "Plugin impl must contain shutdown()"
    );
}

#[test]
fn test_napi_plugin_bridge_generates_trait_impl_with_forwarded_methods() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("impl my_lib::OcrBackend for JsOcrBackendBridge"),
        "plugin bridge must implement the trait itself"
    );
    assert!(
        code.code.contains("fn process("),
        "trait impl must forward the 'process' method"
    );
}

#[test]
fn test_napi_plugin_bridge_generates_registration_fn_with_napi_attribute() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "OcrBackend",
        vec![make_method_napi("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("#[napi]"),
        "NAPI registration function must carry the #[napi] attribute"
    );
    assert!(
        code.code.contains("pub fn register_ocrbackend("),
        "registration function must use the configured name"
    );
}

#[test]
fn test_napi_plugin_bridge_validates_required_methods() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi(
        "Analyzer",
        vec![
            make_method_napi("analyze", TypeRef::String, true, false),
            make_method_napi("describe", TypeRef::String, false, true),
        ],
    );
    let bridge_cfg = alef::core::config::TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Analyzer".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("my_lib::get_registry".to_string()),
        register_fn: Some("register_analyzer".to_string()),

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
    };
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("\"analyze\""),
        "constructor must validate the required method 'analyze'"
    );
}

/// Regression coverage for `writeback_param`'s unenforced invariant: a `Unit`-returning method
/// with exactly one `&mut` native-marshalled-struct param is the `PostProcessor::process`
/// write-back shape, but `writeback_param` picked its single candidate via `.find()` with no
/// check that there wasn't a second one. A second such param's mutations would be silently
/// discarded the same way defect #4 (discarded `PostProcessor` mutations) was before this
/// bridge tracked write-backs at all. Generation must now fail loudly instead.
#[test]
fn test_napi_trait_bridge_rejects_multiple_writeback_params() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let mut refine = make_method_napi("refine", TypeRef::Unit, false, false);
    refine.params = vec![
        ParamDef {
            name: "primary".to_string(),
            ty: TypeRef::Named("NodeContext".to_string()),
            is_ref: true,
            is_mut: true,
            ..Default::default()
        },
        ParamDef {
            name: "secondary".to_string(),
            ty: TypeRef::Named("NodeContext".to_string()),
            is_ref: true,
            is_mut: true,
            ..Default::default()
        },
    ];

    let trait_def = make_trait_def_napi("DocumentProcessor", vec![refine]);
    let bridge_cfg = make_plugin_bridge_cfg("DocumentProcessor");
    let api = make_api_napi();

    let result = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api);
    let err = match result {
        Ok(_) => panic!("a method with two &mut native-struct params must fail generation, not silently drop one"),
        Err(e) => e,
    };

    let message = err.to_string();
    assert!(
        message.contains("DocumentProcessor::refine") && message.contains("more than one"),
        "error must name the offending trait::method and explain the conflict; got: {message}"
    );
}

#[test]
fn test_napi_sync_method_body_uses_get_named_property() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("Scanner", vec![make_method_napi("scan", TypeRef::String, true, false)]);
    let bridge_cfg = make_plugin_bridge_cfg("Scanner");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("get_named_property"),
        "NAPI sync method body must use get_named_property to retrieve JS methods"
    );

    // Regression coverage: the sync fast path (the on-JS-thread body reached by "the
    // overwhelming common case", per its own doc comment) must decode the JS return value
    // through the same native `AlefJsReply<T>` machinery the async and off-thread slow paths
    // use, not `coerce_to_string()` + `serde_json::from_str::<String>(..)`. A bare JS string
    // return (e.g. `"# Rendered"`) is not valid JSON, so the coercion+reparse path takes the
    // parse-error arm on every real invocation even when the JS side is correct — this
    // assertion fails against that code and passes only once the fast path is rewired.
    assert!(
        code.code.contains("AlefJsReply<String>"),
        "sync fast path must declare the JS function's return type as AlefJsReply<T> to decode \
         it natively instead of round-tripping through JSON text; content:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("coerce_to_string"),
        "sync fast path must not decode a String return via coerce_to_string() + JSON \
         re-parsing (an unquoted JS string is not valid JSON, so this path always fails); \
         content:\n{}",
        code.code
    );
}

/// Regression coverage for xberg#1636 defects #1/#2: the async body must dispatch through the
/// method's own `ThreadsafeFunction` (built once in `new()`, on the JS thread) rather than
/// calling `self.env()`/`self.obj()` synchronously from whatever thread polls the async trait
/// method — and it must actually `.await` both the threadsafe call and the settled reply, not
/// silently drop the `Promise` a JS `async` implementation returns. The prior version of this
/// test asserted only `code.contains("get_named_property(\"run\")")`, which the broken body
/// (synchronous call, no `.await` at all) also satisfied — it caught neither defect.
#[test]
fn test_napi_async_method_body_dispatches_through_threadsafe_function_and_awaits() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_napi("Processor", vec![make_async_method_napi("run", TypeRef::Unit)]);
    let bridge_cfg = make_plugin_bridge_cfg("Processor");
    let api = make_api_napi();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    // The TSFN itself is built in `new()` from the live JS object.
    assert!(
        code.code.contains("get_named_property(\"run\")"),
        "the run_tsfn field must be built from the JS object's 'run' method:\n{}",
        code.code
    );
    assert!(
        code.code.contains("run_tsfn"),
        "the bridge struct/constructor must have a dedicated threadsafe function field for 'run':\n{}",
        code.code
    );
    // The trait-impl method body must call through it and await BOTH steps: the enqueue/JS-call
    // round trip, and settling a Promise the host may have returned.
    assert!(
        code.code.contains("call_async_catch(__payload).await"),
        "async method body must call_async_catch (never call_async, whose JS-throw path kills \
         the process) and await it:\n{}",
        code.code
    );
    assert!(
        code.code.contains(".settle().await"),
        "async method body must await AlefJsReply::settle() -- the fix for the historic \
         'no .await at all' defect:\n{}",
        code.code
    );
    // Scoped to the `run` method's own body: the bridge ALSO carries the `Plugin` super-trait's
    // synchronous `version`/`initialize`/`shutdown` methods (via `make_plugin_bridge_cfg`'s
    // `super_trait`), whose fast path legitimately calls `self.env()` on the JS thread -- a
    // blanket "self.env() appears nowhere in the file" assertion would fail on THAT, not on the
    // async defect this test targets.
    let run_method_start = code
        .code
        .find("async fn run(&self)")
        .expect("generated code must declare the async run(&self) trait method");
    let run_method_body = &code.code[run_method_start..];
    let run_method_end = run_method_body
        .find("\n    }\n")
        .map(|i| i + 1)
        .unwrap_or(run_method_body.len());
    let run_method_body = &run_method_body[..run_method_end];
    assert!(
        !run_method_body.contains("self.env()"),
        "the async run() method body must never call self.env()/self.obj() synchronously off \
         the JS thread -- the HandleScope-less-call defect this whole rewrite fixes:\n{}",
        run_method_body
    );
}

#[test]
fn test_napi_dts_trait_bridge_interface_matches_runtime_contract() {
    let backend = NapiBackend;
    let mut config = make_config();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("my_lib::get_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),
        unregister_fn: Some("unregister_ocr_backend".to_string()),
        clear_fn: Some("clear_ocr_backends".to_string()),
        ..Default::default()
    }]);

    let mut process = make_method_napi(
        "process_image",
        TypeRef::Named("ExtractionResult".to_string()),
        true,
        false,
    );
    process.params = vec![ParamDef {
        name: "content".to_string(),
        ty: TypeRef::Bytes,
        ..Default::default()
    }];
    let mut shutdown = make_method_napi("shutdown", TypeRef::Unit, true, false);
    shutdown.has_default_impl = true;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        types: vec![
            make_trait_def_napi(
                "OcrBackend",
                vec![process, make_async_method_napi("warm_up", TypeRef::Unit), shutdown],
            ),
            TypeDef {
                name: "ExtractionResult".to_string(),
                rust_path: "my_lib::ExtractionResult".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: false,
                has_stripped_cfg_fields: false,
                is_return_type: true,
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
            },
        ],
        ..make_api_napi()
    };

    let content = backend.generate_type_stubs(&api, &config).unwrap()[0].content.clone();

    assert!(
        content.contains("export interface OcrBackend {")
            && content.contains("  processImage(content: Uint8Array): ExtractionResult")
            && content.contains("  warmUp(): Promise<void>")
            && content.contains("  shutdown?(): void"),
        "trait interface must use runtime method names and the native return type contract:\n{content}"
    );
    assert!(
        content.contains("export declare function registerOcrBackend(impl: OcrBackend): void;"),
        "registration parameter must use the generated trait interface:\n{content}"
    );
    assert!(
        content.contains("export declare function unregisterOcrBackend(name: string): void;")
            && content.contains("export declare function clearOcrBackends(): void;"),
        "lifecycle functions must use runtime public names:\n{content}"
    );
}

fn make_capsule_config_node(type_name: &str, from_module: &str) -> NodeCapsuleTypeConfig {
    NodeCapsuleTypeConfig {
        type_name: type_name.to_string(),
        from_module: from_module.to_string(),
        construct: "external_pointer".to_string(),
        property_name: "__parser".to_string(),
        type_tag: None,
    }
}

fn make_config_with_capsule_types(capsule_map: HashMap<String, NodeCapsuleTypeConfig>) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["node"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.node]
package_name = "test-lib"
"#,
    )
    .unwrap();
    let mut resolved = cfg.resolve().unwrap().remove(0);
    resolved.node = Some(NodeConfig {
        package_name: Some("test-lib".to_string()),
        features: None,
        serde_rename_all: None,
        type_prefix: None,
        capsule_types: capsule_map,
        exclude_functions: vec![],
        exclude_types: vec![],
        exclude_platforms: vec![],
        extra_dependencies: Default::default(),
        scaffold_output: None,
        rename_fields: Default::default(),
        run_wrapper: None,
        extra_lint_paths: vec![],
        crate_dir: None,
        target_dep_overrides: Vec::new(),
        excluded_default_features: Vec::new(),
        visitor_context_accessors: Default::default(),
    });
    resolved
}

fn make_language_type_def() -> TypeDef {
    TypeDef {
        name: "Language".to_string(),
        rust_path: "sample_pack::Language".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![],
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
        doc: "A sample_language Language handle.".to_string(),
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

fn make_get_language_func() -> FunctionDef {
    FunctionDef {
        name: "get_language".to_string(),
        rust_path: "sample_pack::get_language".to_string(),
        original_rust_path: String::new(),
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
        return_type: TypeRef::Named("Language".to_string()),
        original_return_type: None,
        is_async: false,
        error_type: Some("sample_pack::Error".to_string()),
        doc: "Look up a language by name.".to_string(),
        cfg: None,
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

/// capsule_types wires up External<T> + __parser passthrough end-to-end:
/// - Language type does NOT get a #[napi] opaque class emitted.
/// - get_language returns a JsObject with __parser = External<T>(ptr from value.into_raw()).
#[test]
fn test_capsule_types_end_to_end() {
    let backend = NapiBackend;

    let mut capsule_map: HashMap<String, NodeCapsuleTypeConfig> = HashMap::new();
    capsule_map.insert(
        "Language".to_string(),
        make_capsule_config_node("Language", "sample_language"),
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "sample_pack".to_string(),
        version: "1.0.0".to_string(),
        types: vec![make_language_type_def()],
        functions: vec![make_get_language_func()],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config_with_capsule_types(capsule_map);

    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings with capsule_types should succeed");

    assert_eq!(files.len(), 1, "expected exactly lib.rs");
    let content = &files[0].content;

    // Language must NOT appear as a #[napi] opaque struct.
    assert!(
        !content.contains("struct JsLanguage"),
        "Language must not be emitted as a #[napi] struct; content:\n{content}"
    );

    assert!(
        content.contains("into_raw"),
        "get_language shim must call into_raw(); content:\n{content}"
    );

    assert!(
        content.contains("napi_create_external"),
        "get_language shim must call raw napi_create_external; content:\n{content}"
    );
    assert!(
        !content.contains("bindgen_prelude::External::new"),
        "get_language shim must NOT use bindgen_prelude::External::new; content:\n{content}"
    );

    assert!(
        content.contains("napi::sys::napi_create_external(") && !content.contains(r#"link(name = "node""#),
        "capsules must resolve N-API from the host process, without importing node.dll: \n{content}"
    );

    assert!(
        content.contains("__parser"),
        "get_language shim must set __parser property; content:\n{content}"
    );

    assert!(
        content.contains("bindgen_prelude::Object"),
        "get_language shim must return napi::bindgen_prelude::Object; content:\n{content}"
    );

    assert!(
        content.contains("napi::Env"),
        "get_language shim must accept napi::Env; content:\n{content}"
    );
}

/// capsule_types dts generation: - `import type { Language } from "sample_language"` appears at the top.
/// - `export declare class JsLanguage` is NOT emitted.
/// - `getLanguage(name: string): Language` uses the ecosystem type name.
#[test]
fn test_capsule_types_dts_generation() {
    let backend = NapiBackend;

    let mut capsule_map: HashMap<String, NodeCapsuleTypeConfig> = HashMap::new();
    capsule_map.insert(
        "Language".to_string(),
        make_capsule_config_node("Language", "sample_language"),
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "sample_pack".to_string(),
        version: "1.0.0".to_string(),
        types: vec![make_language_type_def()],
        functions: vec![make_get_language_func()],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config_with_capsule_types(capsule_map);

    let files = backend
        .generate_type_stubs(&api, &config)
        .expect("generate_type_stubs with capsule_types should succeed");

    assert_eq!(
        files
            .iter()
            .map(|f| f.path.file_name().unwrap().to_string_lossy().to_string())
            .collect::<Vec<_>>(),
        ["index.d.ts", "binding.cjs", "index.mjs"],
        "expected the declarations, the error shim and the ESM wrapper"
    );
    let content = &files[0].content;

    assert!(
        content.contains("import type { Language } from \"sample_language\""),
        "index.d.ts must emit import type for capsule type; content:\n{content}"
    );

    assert!(
        !content.contains("export declare class JsLanguage"),
        "index.d.ts must not emit export declare class JsLanguage; content:\n{content}"
    );

    assert!(
        content.contains("getLanguage(name: string): Language"),
        "index.d.ts must emit getLanguage returning Language (not JsLanguage); content:\n{content}"
    );
}

/// Build an opaque `LanguageRegistry` type whose `getLanguage` instance method returns the capsule type `Language`.
fn make_language_registry_type_def() -> TypeDef {
    TypeDef {
        name: "LanguageRegistry".to_string(),
        rust_path: "sample_pack::LanguageRegistry".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![MethodDef {
            name: "get_language".to_string(),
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
            return_type: TypeRef::Named("Language".to_string()),
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: Some("sample_pack::Error".to_string()),
            doc: "Look up a language by name.".to_string(),
            receiver: Some(alef::core::ir::ReceiverKind::Ref),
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
    }
}

/// capsule_types on opaque method — Rust shim: A method on an opaque type returning a capsule type must emit the same
/// JsObject / External<T> / __parser pattern as a free capsule function.
///
/// KNOWN LIMITATION: methods on opaque types currently fall through the regular
/// opaque-class method codegen and emit `Result<JsLanguage>` (where JsLanguage
/// is suppressed), producing a compile error in the downstream crate. Workaround:
/// expose the capsule as a free function (which works end-to-end). Tracked separately;
/// fixing methods requires threading capsule_types through methods.rs.
#[ignore = "method-on-opaque capsule path not yet wired through methods.rs"]
#[test]
fn test_capsule_types_method_on_opaque_rust_shim() {
    let backend = NapiBackend;

    let mut capsule_map: HashMap<String, NodeCapsuleTypeConfig> = HashMap::new();
    capsule_map.insert(
        "Language".to_string(),
        make_capsule_config_node("Language", "sample_language"),
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "sample_pack".to_string(),
        version: "1.0.0".to_string(),
        types: vec![make_language_type_def(), make_language_registry_type_def()],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config_with_capsule_types(capsule_map);

    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings with opaque capsule method should succeed");

    assert_eq!(files.len(), 1);
    let content = &files[0].content;

    // Language must NOT appear as a #[napi] opaque struct (it's a capsule type).
    let has_js_language_struct = content.contains("struct JsLanguage {")
        || content.contains("struct JsLanguage\n")
        || content.contains("struct JsLanguage\r");
    assert!(
        !has_js_language_struct,
        "Language must not be emitted as a standalone #[napi] struct; content:\n{content}"
    );

    assert!(
        content.contains("napi::Env"),
        "method shim must accept napi::Env; content:\n{content}"
    );

    assert!(
        content.contains("napi::Result<napi::bindgen_prelude::Object<'_>>"),
        "method shim must return napi::Result<napi::bindgen_prelude::Object<'_>>; content:\n{content}"
    );

    assert!(
        content.contains("into_raw"),
        "method shim must call into_raw(); content:\n{content}"
    );

    assert!(
        content.contains("napi_create_external"),
        "method shim must call raw napi_create_external; content:\n{content}"
    );
    assert!(
        !content.contains("bindgen_prelude::External::new"),
        "method shim must NOT use bindgen_prelude::External::new; content:\n{content}"
    );

    assert!(
        content.contains("napi::sys::napi_create_external(") && !content.contains(r#"link(name = "node""#),
        "capsules must resolve N-API from the host process, without importing node.dll: \n{content}"
    );

    assert!(
        content.contains("__parser"),
        "method shim must set __parser property; content:\n{content}"
    );
}

/// capsule_types on opaque method — TypeScript stubs:
/// The `index.d.ts` for an opaque class whose method returns a capsule type must:
/// 1. Emit `import type { Language } from "sample_language"`. 2. Declare the class without `JsLanguage` anywhere.
/// 3. Emit the method returning the ecosystem type name `Language`.
///
/// KNOWN LIMITATION, same root cause as `test_capsule_types_method_on_opaque_rust_shim` above:
/// `opaque_instance_method_is_dropped` (gen_bindings/types.rs) now makes `.d.ts` generation
/// consult the same drop predicate the real Rust-shim generator (`gen_opaque_struct_methods`)
/// already used, so a method returning a capsule type is omitted entirely rather than declared
/// with the wrong (`JsLanguage`) or right (`Language`) return type — methods.rs cannot yet emit
/// the capsule-returning shim, and the `.d.ts` must not promise a method the compiled `.node`
/// binary never exports. ~keep
#[ignore = "method-on-opaque capsule path not yet wired through methods.rs"]
#[test]
fn test_capsule_types_method_on_opaque_dts() {
    let backend = NapiBackend;

    let mut capsule_map: HashMap<String, NodeCapsuleTypeConfig> = HashMap::new();
    capsule_map.insert(
        "Language".to_string(),
        make_capsule_config_node("Language", "sample_language"),
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "sample_pack".to_string(),
        version: "1.0.0".to_string(),
        types: vec![make_language_type_def(), make_language_registry_type_def()],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config_with_capsule_types(capsule_map);

    let files = backend
        .generate_type_stubs(&api, &config)
        .expect("generate_type_stubs with opaque capsule method should succeed");

    assert_eq!(files.len(), 1);
    let content = &files[0].content;

    assert!(
        content.contains("import type { Language } from \"sample_language\""),
        "index.d.ts must emit import type for capsule type; content:\n{content}"
    );

    let has_js_language_class =
        content.contains("export declare class JsLanguage {") || content.contains("export declare class JsLanguage\n");
    assert!(
        !has_js_language_class,
        "index.d.ts must not emit standalone export declare class JsLanguage; content:\n{content}"
    );

    // The Rust struct is JsLanguageRegistry internally, but #[napi(js_name = "LanguageRegistry")]
    assert!(
        content.contains("export declare class LanguageRegistry"),
        "index.d.ts must emit LanguageRegistry class (unprefixed); content:\n{content}"
    );

    assert!(
        content.contains("getLanguage(name: string): Language"),
        "method must emit return type Language (not JsLanguage); content:\n{content}"
    );

    let bare_js_language_method = content.contains("): JsLanguage");
    assert!(
        !bare_js_language_method,
        "index.d.ts must not contain ): JsLanguage; content:\n{content}"
    );
}

/// Non-opaque structs must carry `#[napi(object, js_name = "Foo")]` so NAPI-RS
/// exports the type as `Foo` rather than `JsFoo` in the generated .d.ts.
#[test]
fn test_napi_js_name_on_non_opaque_struct() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Options".to_string(),
            rust_path: "test_lib::Options".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false)],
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

    let bindings = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");
    let lib_rs = bindings
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be present");
    assert!(
        lib_rs.content.contains("napi(object, js_name = \"Options\")"),
        "non-opaque struct must carry napi(object, js_name = \"Options\"); content:\n{}",
        lib_rs.content
    );
}

/// Opaque structs must carry `#[napi(js_name = "Foo")]` so NAPI-RS exports
/// the type as `Foo` rather than `JsFoo` in the generated .d.ts.
#[test]
fn test_napi_js_name_on_opaque_struct() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Engine".to_string(),
            rust_path: "test_lib::Engine".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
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

    let config = make_config();

    let bindings = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");
    let lib_rs = bindings
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be present");
    assert!(
        lib_rs.content.contains("napi(js_name = \"Engine\")"),
        "opaque struct must carry napi(js_name = \"Engine\"); content:\n{}",
        lib_rs.content
    );
}

/// String enums must carry `#[napi(string_enum, js_name = "Foo")]` so NAPI-RS
/// exports the enum as `Foo` rather than `JsFoo` in the generated .d.ts.
#[test]
fn test_napi_js_name_on_string_enum() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Status".to_string(),
            rust_path: "test_lib::Status".to_string(),
            original_rust_path: String::new(),
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            methods: vec![],
            doc: String::new(),
            cfg: None,
            variants: vec![
                EnumVariant {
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
                },
                EnumVariant {
                    serde_untagged: false,
                    name: "Inactive".to_string(),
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
            is_copy: true,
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

    let config = make_config();

    let bindings = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");
    let lib_rs = bindings
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be present");
    assert!(
        lib_rs.content.contains("napi(string_enum, js_name = \"Status\")"),
        "string enum must carry napi(string_enum, js_name = \"Status\"); content:\n{}",
        lib_rs.content
    );
}

/// DTO interface fields in .d.ts must be declared `readonly`.
#[test]
fn test_dts_dto_fields_are_readonly() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("name", TypeRef::String, true),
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
    let stubs = backend
        .generate_type_stubs(&api, &config)
        .expect("generate_type_stubs should succeed");
    assert_eq!(stubs.len(), 3, "index.d.ts, binding.cjs and index.mjs");
    let content = &stubs[0].content;

    assert!(
        content.contains("readonly timeout: number"),
        "required field must be emitted as `readonly timeout: number`; content:\n{content}"
    );
    assert!(
        content.contains("readonly name?: string"),
        "optional field must be emitted as `readonly name?: string`; content:\n{content}"
    );
    assert!(
        content.contains("export interface Config {"),
        "interface must be emitted as `Config` (unprefixed); content:\n{content}"
    );
    assert!(
        !content.contains("JsConfig"),
        ".d.ts must not contain JsConfig; content:\n{content}"
    );
    assert!(
        !content.contains("readonly timeout: number;"),
        "interface field must NOT have trailing semicolon; alef format must match napi output; content:\n{content}"
    );
    assert!(
        !content.contains("readonly name?: string;"),
        "interface field must NOT have trailing semicolon; alef format must match napi output; content:\n{content}"
    );
}

#[test]
fn test_optional_return_types_emit_null_not_undefined() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![
            FunctionDef {
                name: "get_name".to_string(),
                rust_path: "test_lib::get_name".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::Optional(Box::new(TypeRef::String)),
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Get optional name".to_string(),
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
                name: "get_id".to_string(),
                rust_path: "test_lib::get_id".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U32))),
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Get optional ID".to_string(),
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

    let config = make_config();
    let files = backend
        .generate_type_stubs(&api, &config)
        .expect("generate_type_stubs should succeed");

    assert_eq!(files.len(), 3, "index.d.ts, binding.cjs and index.mjs");
    let content = &files[0].content;

    assert!(
        content.contains("function getName(): string | null"),
        "optional string return type must be 'string | null', not 'string | undefined | null'; content:\n{content}"
    );

    assert!(
        content.contains("function getId(): number | null"),
        "optional number return type must be 'number | null', not 'number | undefined | null'; content:\n{content}"
    );

    let lines: Vec<&str> = content.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        if line.contains("function getName()") || line.contains("function getId()") {
            assert!(
                !line.contains("undefined"),
                "function return type should not contain 'undefined' at line {}: {}",
                i + 1,
                line
            );
        }
    }
}

/// A struct with a rustdoc summary and per-field docs must emit `///` rustdoc
/// above the generated `#[napi(object)]` struct and each field, so napi-derive
/// propagates them as `/** … */` JSDoc blocks in the generated `.d.ts`.
#[test]
fn struct_doc_and_field_docs_emitted_as_rustdoc() {
    let backend = NapiBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ArticleMetadata".to_string(),
            rust_path: "test_lib::ArticleMetadata".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field_with_doc(
                    "published_time",
                    TypeRef::Optional(Box::new(TypeRef::String)),
                    true,
                    "The article publication time.",
                ),
                make_field_with_doc("author", TypeRef::Optional(Box::new(TypeRef::String)), true, ""),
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
            doc: "Article metadata extracted from `article:*` tags.".to_string(),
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
    let files = backend.generate_bindings(&api, &config).expect("should succeed");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs")
        .content
        .clone();

    assert!(
        content.contains("/// Article metadata extracted from `article:*` tags."),
        "struct-level rustdoc must precede the napi struct attribute; content:\n{content}"
    );
    assert!(
        content.contains("/// The article publication time."),
        "field-level rustdoc must precede the corresponding struct field; content:\n{content}"
    );
}

/// Enum-level rustdoc and per-variant rustdoc must be emitted on the generated
/// `#[napi(string_enum)]` so napi-derive forwards them to JSDoc on the
/// `export declare enum` and its members in the `.d.ts`.
#[test]
fn enum_and_variant_docs_emitted_as_rustdoc() {
    let backend = NapiBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "AssetCategory".to_string(),
            rust_path: "test_lib::AssetCategory".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Document".to_string(),
                    fields: vec![],
                    doc: "A textual document (HTML, PDF, …).".to_string(),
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
                    name: "Image".to_string(),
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
            doc: "The category of a downloaded asset.".to_string(),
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
    let files = backend.generate_bindings(&api, &config).expect("should succeed");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs")
        .content
        .clone();

    assert!(
        content.contains("/// The category of a downloaded asset."),
        "enum-level rustdoc must precede the napi enum attribute; content:\n{content}"
    );
    assert!(
        content.contains("/// A textual document (HTML, PDF, …)."),
        "variant-level rustdoc must precede the variant declaration; content:\n{content}"
    );
}

/// A function with a single-line rustdoc must emit a single `///` line above
/// the `#[napi]` attribute. A function with a multi-line rustdoc must emit one `///` line per source line.
#[test]
fn function_doc_emitted_as_rustdoc_single_and_multiline() {
    let backend = NapiBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![
            FunctionDef {
                name: "scrape_one".to_string(),
                rust_path: "test_lib::scrape_one".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Scrape a single URL.".to_string(),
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
                name: "crawl".to_string(),
                rust_path: "test_lib::crawl".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Crawl a site recursively.\n\nFollows links up to a configured depth.".to_string(),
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
    let config = make_config();
    let files = backend.generate_bindings(&api, &config).expect("should succeed");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs")
        .content
        .clone();

    assert!(
        content.contains("/// Scrape a single URL."),
        "single-line function rustdoc must be emitted as one `///` line; content:\n{content}"
    );
    assert!(
        content.contains("/// Crawl a site recursively."),
        "multi-line function rustdoc must emit first line; content:\n{content}"
    );
    assert!(
        content.contains("/// Follows links up to a configured depth."),
        "multi-line function rustdoc must emit each line; content:\n{content}"
    );
}

#[test]
fn test_vec_vec_string_field_conversion_emits_no_trailing_angle_bracket() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "LinkMetadata".to_string(),
            rust_path: "test_lib::LinkMetadata".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("href", TypeRef::String, false), {
                let mut f = make_field(
                    "attributes",
                    TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(TypeRef::String)))),
                    false,
                );
                f.sanitized = true;
                f
            }],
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
            doc: "Link metadata.".to_string(),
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

    let files = backend.generate_bindings(&api, &make_config()).unwrap();
    let lib_rs = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .unwrap();
    let content = lib_rs.content.as_str();

    assert!(
        content.contains(".collect::<Vec<Vec<String>>>()"),
        "non-optional Vec<Vec<String>> collect must end with `>()`; content:\n{content}"
    );
    assert!(
        !content.contains(".collect::<Vec<Vec<String>>>()>"),
        "stray `>` after collect type ascription must not appear; content:\n{content}"
    );
}

#[test]
fn test_trait_bridge_function_uses_alias_rust_path_outside_visitor_module() {
    let backend = NapiBackend;
    let mut config = make_config();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "Renderer".to_string(),
        type_alias: Some("RendererHandle".to_string()),
        context_type: Some("RenderContext".to_string()),
        result_type: Some("RenderResult".to_string()),
        ..Default::default()
    }]);
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "Renderer".to_string(),
                rust_path: "test_lib::callbacks::Renderer".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "render".to_string(),
                    params: vec![ParamDef {
                        name: "context".to_string(),
                        ty: TypeRef::Named("RenderContext".to_string()),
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
                    return_type: TypeRef::Named("RenderResult".to_string()),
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
                }],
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
            },
            TypeDef {
                name: "RenderContext".to_string(),
                rust_path: "test_lib::callbacks::RenderContext".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("depth", TypeRef::Primitive(PrimitiveType::U32), false)],
                methods: vec![],
                is_opaque: false,
                is_clone: false,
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
            },
            TypeDef {
                name: "RendererHandle".to_string(),
                rust_path: "test_lib::callbacks::RendererHandle".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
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
            },
        ],
        functions: vec![FunctionDef {
            name: "render_page".to_string(),
            rust_path: "test_lib::render_page".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "renderer".to_string(),
                ty: TypeRef::Named("RendererHandle".to_string()),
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "RenderResult".to_string(),
            rust_path: "test_lib::callbacks::RenderResult".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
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

    let files = backend
        .generate_bindings(&api, &config)
        .expect("should generate bindings");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs should be generated")
        .content
        .as_str();

    assert!(
        content.contains("as test_lib::callbacks::RendererHandle"),
        "bridge cast must use RendererHandle rust_path; content:\n{content}"
    );
    assert!(
        !content.contains("test_lib::visitor::RendererHandle"),
        "bridge cast must not assume visitor module; content:\n{content}"
    );
}

/// Regression: the napi `#[napi(constructor)]` for an opaque type with `&mut self`
/// methods (stored as `Arc<Mutex<T>>`) must `Mutex::new`-wrap the core value.
/// Previously it emitted `Arc::new(T::new())`, which mismatched the `Arc<Mutex<T>>`
/// field and failed to compile (E0308 in ts-pack-core-node JsParser).
#[test]
fn napi_constructor_mutex_wraps_when_type_has_mut_methods() {
    let backend = NapiBackend;
    let counter = TypeDef {
        name: "Counter".to_string(),
        rust_path: "test_lib::Counter".to_string(),
        is_opaque: true,
        has_default: true,
        methods: vec![
            MethodDef {
                name: "new".to_string(),
                return_type: TypeRef::Named("Counter".to_string()),
                receiver: None,
                cfg: None,
                ..Default::default()
            },
            MethodDef {
                name: "increment".to_string(),
                return_type: TypeRef::Unit,
                receiver: Some(ReceiverKind::RefMut),
                cfg: None,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![counter],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &make_config()).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs generated");

    assert!(
        lib.content
            .contains("std::sync::Arc::new(std::sync::Mutex::new(test_lib::Counter::new()))"),
        "constructor for a Mutex-wrapped opaque type must Mutex::new-wrap the core value. Got:\n{}",
        lib.content
    );
}

/// napi-rs emits a `string_enum` as a nominal TS `enum`, so `{ kind: "uri" }` — the literal the
/// binding accepts at runtime — is rejected by tsc. The field must also admit the enum's own string values.
#[test]
fn string_enum_field_ts_type_admits_the_enum_string_literals() {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "SourceRef".to_string(),
            rust_path: "test_lib::SourceRef".to_string(),
            fields: vec![make_field("kind", TypeRef::Named("SourceKind".to_string()), false)],
            ..Default::default()
        }],
        enums: vec![EnumDef {
            name: "SourceKind".to_string(),
            rust_path: "test_lib::SourceKind".to_string(),
            variants: vec![
                EnumVariant {
                    name: "Uri".to_string(),
                    ..Default::default()
                },
                EnumVariant {
                    name: "Bytes".to_string(),
                    ..Default::default()
                },
            ],
            serde_rename_all: Some("snake_case".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = NapiBackend.generate_bindings(&api, &make_config()).unwrap();
    let content: String = files.iter().map(|f| f.content.as_str()).collect::<Vec<_>>().join("\n");

    assert!(
        content.contains(r#"ts_type = "SourceKind | 'uri' | 'bytes'""#),
        "string-enum field should admit the enum's own literals; got:\n{content}"
    );
}

/// Data-carrying tagged enums are emitted as objects, not string enums, so there is no set of
/// string literals to widen to and the field must keep its nominal type.
#[test]
fn tagged_data_enum_field_keeps_its_nominal_ts_type() {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Envelope".to_string(),
            rust_path: "test_lib::Envelope".to_string(),
            fields: vec![make_field("payload", TypeRef::Named("Payload".to_string()), false)],
            ..Default::default()
        }],
        enums: vec![EnumDef {
            name: "Payload".to_string(),
            rust_path: "test_lib::Payload".to_string(),
            variants: vec![EnumVariant {
                name: "Text".to_string(),
                fields: vec![make_field("_0", TypeRef::String, false)],
                ..Default::default()
            }],
            serde_tag: Some("type".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = NapiBackend.generate_bindings(&api, &make_config()).unwrap();
    let content: String = files.iter().map(|f| f.content.as_str()).collect::<Vec<_>>().join("\n");

    assert!(
        !content.contains("ts_type = \"Payload"),
        "a tagged data enum has no string literals to widen to; got:\n{content}"
    );
}

/// napi re-emits a gated method's `#[cfg]` rather than filtering it: `#[napi]` expands to a real
/// Rust item and the scaffolded node crate declares every referenced cfg feature as a default-on
/// passthrough, so `rustc` resolves the gate.
///
/// The registration side is what makes this safe to do one-sidedly: napi has no separate registry
/// for methods — `#[napi]` self-registers at macro expansion — so the gate has to sit *above* the
/// `#[napi]` attribute on the same item. If it drifted below (or onto a different item), the method
/// would be compiled out while still being registered. That adjacency is the assertion. ~keep
#[test]
fn napi_emits_a_cfg_gated_method_with_its_gate_above_the_napi_attribute() {
    let backend = NapiBackend;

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
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be generated")
        .content
        .clone();

    const GATE: &str = "#[cfg(feature = \"streaming\")]";

    assert_eq!(
        content.matches(GATE).count(),
        2,
        "the gated method and its additive async variant both carry the gate, and the ungated control none, got:\n{content}"
    );
    assert!(
        content.contains("#[cfg(feature = \"streaming\")]\n    #[napi(js_name = \"gatedStreamAsync\")]"),
        "the async variant is gated too:\n{content}"
    );

    let gate_at = content.find(GATE).expect("the gated method must carry its gate");
    let method_at = content
        .find("fn gated_stream")
        .expect("the gated method must still be emitted");
    let napi_attr_at = content[gate_at..method_at]
        .find("#[napi")
        .map(|offset| gate_at + offset)
        .expect("the gate must be followed by the #[napi] attribute of the same method");
    assert!(
        gate_at < napi_attr_at && napi_attr_at < method_at,
        "order must be #[cfg] -> #[napi] -> fn so the gate governs the self-registering item:\n{content}"
    );

    assert!(
        content.contains("fn ungated_ping"),
        "the ungated control must still be emitted:\n{content}"
    );
}

fn make_ocr_backend_api_with_a_bulk_skipped_field() -> (TypeDef, ApiSurface) {
    let mut skip_bytes = make_field(
        "tessdata_bytes",
        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Bytes)),
        true,
    );
    skip_bytes.serde_skip = true;
    let config = TypeDef {
        name: "OcrConfig".to_string(),
        rust_path: "my_lib::OcrConfig".to_string(),
        fields: vec![
            make_field("languages", TypeRef::Vec(Box::new(TypeRef::String)), false),
            skip_bytes,
        ],
        has_serde: true,
        has_default: true,
        ..make_trait_def_napi("OcrConfig", vec![])
    };
    let config = TypeDef {
        is_trait: false,
        ..config
    };
    let mut api = make_api_napi();
    api.types.push(config);

    let params = vec![
        ParamDef {
            name: "image_bytes".to_string(),
            ty: TypeRef::Bytes,
            is_ref: true,
            ..Default::default()
        },
        ParamDef {
            name: "config".to_string(),
            ty: TypeRef::Named("OcrConfig".to_string()),
            is_ref: true,
            ..Default::default()
        },
    ];
    let method = MethodDef {
        params,
        is_async: true,
        ..make_method_napi("process_image", TypeRef::Named("OcrConfig".to_string()), true, false)
    };
    (make_trait_def_napi("OcrBackend", vec![method]), api)
}

/// The OCR backend's threadsafe payload carries the page image as an owned `Vec<u8>` that
/// `Buffer::from` takes by value; cloning it there copied every page image a second time on the
/// way to the JS thread. ~keep
#[test]
fn napi_ocr_bridge_moves_the_owned_image_into_its_buffer() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let (trait_def, api) = make_ocr_backend_api_with_a_bulk_skipped_field();
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("napi::bindgen_prelude::Buffer::from(image_bytes)"),
        "the owned payload image must move into the Buffer:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("Buffer::from(image_bytes.clone())"),
        "the owned payload image must not be cloned into the Buffer:\n{}",
        code.code
    );
    assert!(
        code.code.contains("let __payload = (image_bytes.to_vec(),"),
        "the borrowed `&[u8]` still needs its one copy into the owned payload:\n{}",
        code.code
    );
}

/// `OcrConfig::tessdata_bytes` is serde-skipped, runtime-injected, and 4-15 MB per language.
/// Cloning it into the host's object once per page, and encoding it as a JS number array, was
/// the dominant cost of an OCR page; the host gets the config without it instead. ~keep
#[test]
fn napi_ocr_bridge_leaves_bulk_skipped_fields_out_of_the_host_config() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let (trait_def, api) = make_ocr_backend_api_with_a_bulk_skipped_field();
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains(
            "fn __alef_js_ocr_backend_bridge_ocr_config_host_param(value: &my_lib::OcrConfig) -> my_lib::OcrConfig"
        ),
        "the bridge must emit a host-facing constructor that omits the bulk field:\n{}",
        code.code
    );
    assert!(
        code.code.contains("tessdata_bytes: Default::default(),"),
        "the omitted field must be defaulted:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("value.tessdata_bytes.clone()"),
        "the bulk field must not be cloned:\n{}",
        code.code
    );
    assert!(
        code.code
            .contains("__alef_js_ocr_backend_bridge_ocr_config_host_param(&config)"),
        "the owned payload must be built through the host-facing constructor:\n{}",
        code.code
    );
    assert!(
        code.code.contains("JsOcrConfig::from(config)"),
        "the callback must convert the already host-facing payload directly:\n{}",
        code.code
    );
}

/// The host-facing config is built once, in the owned payload. The threadsafe callback used to
/// run the same host-param helper a second time before converting the payload to its JS object,
/// rebuilding every field of the OCR config again on each page. ~keep
#[test]
fn napi_ocr_bridge_builds_the_host_config_once() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let (trait_def, api) = make_ocr_backend_api_with_a_bulk_skipped_field();
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert_eq!(
        code.code
            .matches("__alef_js_ocr_backend_bridge_ocr_config_host_param(&config)")
            .count(),
        1,
        "the owned payload must be the only place the host-facing config is built:\n{}",
        code.code
    );
    assert!(
        code.code.contains("JsOcrConfig::from(config)"),
        "the payload config must convert directly to the JS object:\n{}",
        code.code
    );
}
