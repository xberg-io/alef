use super::*;

#[test]
fn test_has_default_struct_delegates_wasm_default_to_core_default() {
    let backend = WasmBackend;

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
    let content = &files[0].content;

    let struct_start = content
        .find("pub struct WasmUrlExtractionConfig")
        .expect("WasmUrlExtractionConfig struct must be emitted");
    let derive_start = content[..struct_start]
        .rfind("#[derive")
        .expect("WasmUrlExtractionConfig derive block must be emitted");
    let derive_window = &content[derive_start..struct_start];
    assert!(
        !derive_window.contains("Default"),
        "WasmUrlExtractionConfig must not derive field-level Default; content:\n{content}"
    );
    assert!(
        content.contains("impl Default for WasmUrlExtractionConfig"),
        "WasmUrlExtractionConfig must emit a delegating Default impl; content:\n{content}"
    );
    assert!(
        content.contains("<test_lib::UrlExtractionConfig as Default>::default().into()"),
        "Default impl must delegate to the core type; content:\n{content}"
    );
}

#[test]
fn test_has_default_constructor_preserves_optional_core_default() {
    let backend = WasmBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ConversionOptions".to_string(),
            rust_path: "test_lib::ConversionOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("max_input_size", TypeRef::Primitive(PrimitiveType::Usize), true),
                make_field(
                    "fallback_size",
                    TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::Usize))),
                    false,
                ),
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
            has_serde: true,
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

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generate_bindings failed");
    let content = &files[0].content;

    assert!(
        content.contains("let defaults = ::std::rc::Rc::try_unwrap(WasmConversionOptions::default().__alef_inner)")
            && content.contains(".unwrap_or_else(|defaults| (*defaults).clone());"),
        "constructor must seed omitted optional fields from the copy-on-write default: {content}"
    );
    assert!(
        content.contains("max_input_size: maxInputSize.or(defaults.max_input_size)"),
        "field metadata optionality must preserve the core default while Some(value) remains an explicit override: {content}"
    );
    assert!(
        content.contains("fallback_size: fallbackSize.or(defaults.fallback_size)"),
        "TypeRef optionality must preserve the core default while Some(value) remains an explicit override: {content}"
    );
}

/// Regression test: constructor params and struct-literal field inits must stay in sync.
///
/// Three cases: 1. Single-word optional field (`content: Option<String>`) — camelCase == snake_case, must work.
/// 2. Multi-word optional field (`total_tokens: Option<u64>`) — param becomes `totalTokens`,
///    struct-literal LHS stays `total_tokens`, RHS must be `totalTokens.unwrap_or_default()`.
///    Previously emitted `total_tokens.unwrap_or_default()` (E0425 — ident not in scope).
/// 3. Multi-word required field (`tool_call_id: String`) — param becomes `toolCallId`,
///    struct-literal must be `tool_call_id: toolCallId`.
#[test]
fn test_constructor_camel_case_param_sync_with_snake_case_field_init() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Usage".to_string(),
            rust_path: "test_lib::Usage".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("content", TypeRef::String, false),
                make_field("total_tokens", TypeRef::Primitive(PrimitiveType::U64), false),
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
            doc: "Token usage counters".to_string(),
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
    assert!(result.is_ok(), "Generation must succeed: {:?}", result.err());
    let content = &result.unwrap()[0].content;

    assert!(
        content.contains("total_tokens: totalTokens.unwrap_or(defaults.total_tokens)"),
        "multi-word optional field must emit 'total_tokens: totalTokens.unwrap_or(defaults.total_tokens)'; actual:\n{content}"
    );
    assert!(
        !content.contains("total_tokens: total_tokens.unwrap_or_default()"),
        "broken form 'total_tokens: total_tokens.unwrap_or_default()' must NOT appear; actual:\n{content}"
    );
}

/// Regression test: multi-word REQUIRED (non-has_default) field constructor.
///
/// `constructor_parts` emits the shorthand `tool_call_id` (no colon).
/// `convert_constructor_params_to_camel_case` must expand it to `tool_call_id: toolCallId`.
#[test]
fn test_constructor_camel_case_required_multi_word_field() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ToolCall".to_string(),
            rust_path: "test_lib::ToolCall".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("tool_call_id", TypeRef::String, false),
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
            doc: "A tool call with required fields".to_string(),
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
    assert!(result.is_ok(), "Generation must succeed: {:?}", result.err());
    let content = &result.unwrap()[0].content;

    assert!(
        content.contains("tool_call_id: toolCallId"),
        "multi-word required field must emit 'tool_call_id: toolCallId'; actual:\n{content}"
    );
}

/// Regression test: From impl must use snake_case for struct field names on both sides.
///
/// The binding struct has snake_case field names (prompt_tokens, completion_tokens). The
/// From<WasmStruct> → CoreStruct impl must reference these with snake_case (val.prompt_tokens,
/// not val.promptTokens). Previously, if the WASM backend applied camelCase conversions to param
/// names, it could leak into the From impl generation, causing E0425 "cannot find value".
#[test]
fn test_from_impl_uses_snake_case_field_names() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "TokenCount".to_string(),
            rust_path: "test_lib::TokenCount".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("prompt_tokens", TypeRef::Primitive(PrimitiveType::U64), false),
                make_field("completion_tokens", TypeRef::Primitive(PrimitiveType::U64), false),
                make_field("chunks_processed", TypeRef::Primitive(PrimitiveType::Usize), false),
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
            doc: "Token counts with snake_case fields".to_string(),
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
    assert!(result.is_ok(), "Generation must succeed: {:?}", result.err());
    let content = &result.unwrap()[0].content;

    assert!(
        content.contains("impl From<test_lib::TokenCount> for WasmTokenCount"),
        "From impl header must exist"
    );
    assert!(
        content.contains("prompt_tokens: val.prompt_tokens"),
        "From impl must use 'prompt_tokens: val.prompt_tokens' (snake_case on both sides); actual:\n{content}"
    );
    assert!(
        content.contains("completion_tokens: val.completion_tokens"),
        "From impl must use 'completion_tokens: val.completion_tokens' (snake_case on both sides); actual:\n{content}"
    );
    assert!(
        !content.contains("prompt_tokens: val.promptTokens"),
        "From impl must NOT use camelCase on RHS like 'prompt_tokens: val.promptTokens'; actual:\n{content}"
    );
    assert!(
        !content.contains("completion_tokens: val.completionTokens"),
        "From impl must NOT use camelCase on RHS like 'completion_tokens: val.completionTokens'; actual:\n{content}"
    );
}

/// A tagged-data enum variant whose field was originally `Vec<(String, String)>` but was
/// sanitized to `Vec<String>` (sanitized=true, original_type="Vec<(String, String)>") must:
///
/// - store the field as `Option<JsValue>` in the wasm binding struct (not `Option<Vec<String>>`)
/// - decode via `serde_wasm_bindgen::from_value::<Vec<(String, String)>>` in binding→core
/// - encode via `serde_wasm_bindgen::to_value` in core→binding
///
/// This preserves the `[["k","v"],...]` wire format vs. the flat `["k","v",...]` `Vec<String>` gives.
#[test]
fn test_sanitized_tuple_vec_field_uses_js_value_in_tagged_enum() {
    let backend = WasmBackend;

    let node_content_enum = EnumDef {
        is_non_exhaustive: false,
        name: "NodeContent".to_string(),
        rust_path: "test_lib::NodeContent".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Text".to_string(),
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
                    core_wrapper: alef::core::ir::CoreWrapper::None,
                    vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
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
                serde_rename: Some("text".to_string()),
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
                name: "MetadataBlock".to_string(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "entries".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::String)),
                    optional: false,
                    default: None,
                    doc: String::new(),
                    sanitized: true,
                    is_boxed: false,
                    type_rust_path: None,
                    cfg: None,
                    typed_default: None,
                    core_wrapper: alef::core::ir::CoreWrapper::None,
                    vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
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
                    original_type: Some("Vec<(String, String)>".to_string()),
                    ..Default::default()
                }],
                doc: String::new(),
                is_default: false,
                serde_rename: Some("metadata_block".to_string()),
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
    };

    let visit_fn = FunctionDef {
        name: "visit_node".to_string(),
        rust_path: "test_lib::visit_node".to_string(),
        original_rust_path: String::new(),
        params: vec![ParamDef {
            name: "content".to_string(),
            ty: TypeRef::Named("NodeContent".to_string()),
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
    };

    let api = ApiSurface {
        enums: vec![node_content_enum],
        functions: vec![visit_fn],
        ..Default::default()
    };
    let config = make_config();
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "generate_bindings should not fail: {:?}", result.err());
    let files = result.unwrap();
    let lib_file = files
        .iter()
        .find(|f| f.path.ends_with("lib.rs"))
        .expect("lib.rs must be generated");
    let content = &lib_file.content;

    assert!(
        content.contains("entries: Option<JsValue>"),
        "sanitized Vec<(K,V)> field must be typed as Option<JsValue>;\nstruct body:\n{content}"
    );
    assert!(
        !content.contains("entries: Option<Vec<String>>"),
        "sanitized Vec<(K,V)> field must NOT be typed as Option<Vec<String>>;\nstruct body:\n{content}"
    );

    assert!(
        content.contains("serde_wasm_bindgen::from_value::<Vec<(String, String)>>"),
        "binding→core must decode entries via serde_wasm_bindgen::from_value::<Vec<(String, String)>>;\n{content}"
    );

    assert!(
        content.contains("serde_wasm_bindgen::to_value(&entries)"),
        "core→binding must encode entries via serde_wasm_bindgen::to_value;\n{content}"
    );
}

/// Regression: when a `clear_fn` is configured on a trait bridge, the function must appear
/// exactly once in the generated output.  Before the fix, the wasm backend emitted it as both
/// a top-level `#[wasm_bindgen]` export and inside the bridge module (which is glob-re-exported),
/// producing a duplicate-symbol compile error in wasm-bindgen.
#[test]
fn test_wasm_plugin_bridge_clear_fn_not_duplicated() {
    use alef::core::config::TraitBridgeConfig;

    let backend = WasmBackend;

    let trait_def = TypeDef {
        name: "TextBackend".to_string(),
        rust_path: "test_lib::TextBackend".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![MethodDef {
            name: "run_ocr".to_string(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            is_static: false,
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            error_type: None,
            doc: String::new(),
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

    let clear_fn = FunctionDef {
        name: "clear_text_backends".to_string(),
        rust_path: "test_lib::clear_text_backends".to_string(),
        original_rust_path: String::new(),
        params: vec![],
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
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![trait_def],
        functions: vec![clear_fn],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "TextBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("test_lib::get_ocr_registry".to_string()),
        register_fn: Some("register_text_backend".to_string()),
        unregister_fn: Some("unregister_text_backend".to_string()),
        clear_fn: Some("clear_text_backends".to_string()),
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);

    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings with clear_fn bridge should succeed");

    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("generate_bindings must emit lib.rs");

    let content = &lib_file.content;

    let occurrences = content.matches("clearTextBackends").count();
    assert_eq!(
        occurrences, 1,
        "clearTextBackends must appear exactly once in lib.rs (not duplicated by top-level + bridge glob re-export);\nfound {occurrences} occurrence(s)"
    );

    assert!(
        content.contains("mod __alef_wasm_bridge_textbackend"),
        "bridge module __alef_wasm_bridge_textbackend must be present in lib.rs"
    );
    assert!(
        content.contains("pub use __alef_wasm_bridge_textbackend::*"),
        "bridge module must be glob-re-exported so its symbols are reachable"
    );
}
