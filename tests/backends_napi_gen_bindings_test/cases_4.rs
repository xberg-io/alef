use super::*;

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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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

/// Non-opaque structs must carry `#[napi(object, js_name = "Foo")]` so NAPI-RS
/// exports the type as `Foo` rather than `JsFoo` in the generated .d.ts.
#[test]
fn test_napi_js_name_on_non_opaque_struct() {
    let backend = NapiBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
                },
                EnumVariant {
                    is_non_exhaustive: false,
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
        docs_only: Default::default(),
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
