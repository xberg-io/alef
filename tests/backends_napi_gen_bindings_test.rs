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
        docs_only: Default::default(),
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
        u64_as_bigint: false,
        wrapper_tests: false,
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

#[path = "backends_napi_gen_bindings_test/cases_1.rs"]
mod cases_1;

#[path = "backends_napi_gen_bindings_test/cases_2.rs"]
mod cases_2;

#[path = "backends_napi_gen_bindings_test/cases_3.rs"]
mod cases_3;

#[path = "backends_napi_gen_bindings_test/cases_4.rs"]
mod cases_4;

#[path = "backends_napi_gen_bindings_test/cases_5.rs"]
mod cases_5;
