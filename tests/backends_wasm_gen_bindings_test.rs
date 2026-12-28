use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{
    ApiSurface, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef,
    PrimitiveType, ReceiverKind, TypeDef, TypeRef,
};

/// Helper to create a field definition with all defaults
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
    }
}

fn make_cfg_field(name: &str, ty: TypeRef, optional: bool, cfg: &str) -> FieldDef {
    let mut field = make_field(name, ty, optional);
    field.cfg = Some(cfg.to_string());
    field
}

/// Helper to create minimal ResolvedCrateConfig with WASM enabled
fn make_config() -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["wasm"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[crates.wasm]
"#,
    )
    .unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn make_config_with_wasm_features(features: &[&str]) -> ResolvedCrateConfig {
    let mut config = make_config();
    if let Some(wasm_cfg) = &mut config.wasm {
        wasm_cfg.features = Some(features.iter().map(|feature| (*feature).to_string()).collect());
    }
    config
}

fn make_trait_def_wasm(name: &str, methods: Vec<MethodDef>) -> TypeDef {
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

fn make_method_wasm(name: &str, return_type: TypeRef, has_error: bool, has_default: bool) -> MethodDef {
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

fn make_async_method_wasm(name: &str, return_type: TypeRef) -> MethodDef {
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

fn make_node_context_wasm() -> TypeDef {
    TypeDef {
        name: "SyntaxContext".to_string(),
        rust_path: "my_lib::SyntaxContext".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("node_id", TypeRef::String, false)],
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
    }
}

fn make_visit_result_wasm() -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: "WalkDecision".to_string(),
        rust_path: "my_lib::WalkDecision".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            EnumVariant {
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
            },
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Stop".to_string(),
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
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: Some("snake_case".to_string()),
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    }
}

fn make_api_wasm() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![make_node_context_wasm()],
        functions: vec![],
        enums: vec![make_visit_result_wasm()],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

fn make_plugin_bridge_cfg_wasm(trait_name: &str) -> alef::core::config::TraitBridgeConfig {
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

fn make_visitor_bridge_cfg_wasm(trait_name: &str, type_alias: &str) -> alef::core::config::TraitBridgeConfig {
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
        context_type: Some("SyntaxContext".to_string()),
        result_type: Some("WalkDecision".to_string()),
    }
}

/// Regression test: a non-opaque struct with `has_default: true` and a static `default()`
/// method returning `TypeRef::Named` with the same struct name must emit `.into()` so the
/// binding wrapper type (e.g. `WasmParseOptions`) is returned, not the bare core type.
///
/// Before the fix, `wrap_return_with_mutex` skipped `.into()` when `n == type_name`, which
/// caused `fn default() -> WasmParseOptions { core::ParseOptions::default() }` — a type mismatch compile error.
#[test]
fn test_static_default_returns_binding_wrapper_not_core_type() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ParseOptions".to_string(),
            rust_path: "test_lib::options::ParseOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("enabled", TypeRef::Primitive(PrimitiveType::Bool), false)],
            methods: vec![MethodDef {
                name: "default".to_string(),
                params: vec![],
                return_type: TypeRef::Named("ParseOptions".to_string()),
                original_return_type: None,
                is_async: false,
                is_static: true,
                error_type: None,
                doc: String::new(),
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
            }],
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
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");

    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("generate_bindings must include lib.rs");

    let content = &lib_file.content;

    assert!(
        content.contains("::ParseOptions::default().into()"),
        "static default() must wrap core call with .into() to return binding wrapper;\n\
         actual content around fn default:\n{}",
        extract_fn_snippet(content, "fn default")
    );
}

/// Extract a ~300-char snippet around the first occurrence of `marker` for assertion messages.
fn extract_field_snippet<'a>(content: &'a str, marker: &str) -> &'a str {
    let start = content.find(marker).unwrap_or(0);
    let end = (start + 300).min(content.len());
    &content[start..end]
}

/// Extract a ~200-char snippet around the first occurrence of `marker` for assertion messages.
fn extract_fn_snippet<'a>(content: &'a str, marker: &str) -> &'a str {
    let start = content.find(marker).unwrap_or(0);
    let end = (start + 200).min(content.len());
    &content[start..end]
}

/// Synthetic `default()` factory must be emitted on every wasm struct with
/// fields, regardless of whether the wasm-bindgen `(constructor)` requires
/// arguments. Without this, JS callers who want an arg-free instance can only
/// invoke `new WasmFoo()` — which throws when any field is non-Optional in the
/// IR (e.g. `WasmChatCompletionTool { tool_type, function }`).
#[test]
fn test_default_factory_emitted_for_required_args_struct() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Tool".to_string(),
            rust_path: "test_lib::Tool".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("kind", TypeRef::Named("ToolKind".to_string()), false),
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
            name: "ToolKind".to_string(),
            rust_path: "test_lib::ToolKind".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Function".to_string(),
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
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");

    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("generate_bindings must include lib.rs");
    let content = &lib_file.content;

    assert!(
        content.contains("pub fn new("),
        "Should still emit wasm_bindgen constructor;\n\
         actual:\n{}",
        extract_fn_snippet(content, "pub fn new")
    );

    assert!(
        content.contains("pub fn default() -> WasmTool"),
        "Should emit synthetic default() factory on wasm wrapper;\n\
         actual:\n{}",
        extract_fn_snippet(content, "pub fn default")
    );
    assert!(
        content.contains("<WasmTool as ::core::default::Default>::default()"),
        "default() factory must delegate to the derived Default impl;\n\
         actual:\n{}",
        extract_fn_snippet(content, "pub fn default")
    );
}

fn make_enum_def(name: &str, variants: &[&str], serde_rename_all: Option<&str>) -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        variants: variants
            .iter()
            .map(|v| EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: v.to_string(),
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
            })
            .collect(),
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: true,
        has_serde: true,
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: serde_rename_all.map(str::to_string),
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    }
}

fn make_type_def(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        fields,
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
    }
}

/// Regression test: a `Vec<TaggedDataEnum>` struct field must be stored as `JsValue` so that
/// plain JS object literals (e.g. `{ role: "user", content: "..." }`) can be assigned in e2e
/// tests without wasm-bindgen throwing "array contains a value of the wrong type".
///
/// Before the fix `messages: Vec<WasmMessage>` was emitted; wasm-bindgen type-checks each
/// element and rejects plain objects, causing all non-streaming chat tests to fail in CI.
#[test]
fn test_vec_of_tagged_data_enum_field_uses_js_value() {
    let backend = WasmBackend;

    let make_data_variant = |name: &str, tag: &str| EnumVariant {
        is_non_exhaustive: false,
        serde_untagged: false,
        name: name.to_string(),
        sensitive: false,
        fields: vec![FieldDef {
            version: Default::default(),
            name: "_0".to_string(),
            ty: TypeRef::Named(format!("{name}Msg")),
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
            serde_rename: Some(tag.to_string()),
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
        doc: String::new(),
        is_default: false,
        serde_rename: Some(tag.to_string()),
        binding_excluded: false,
        binding_exclusion_reason: None,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    };
    let message_enum = EnumDef {
        is_non_exhaustive: false,
        name: "Message".to_string(),
        rust_path: "test_lib::Message".to_string(),
        original_rust_path: String::new(),
        variants: vec![make_data_variant("User", "user"), make_data_variant("System", "system")],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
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
    };

    let request_type = make_type_def(
        "ChatRequest",
        vec![make_field(
            "messages",
            TypeRef::Vec(Box::new(TypeRef::Named("Message".to_string()))),
            false,
        )],
    );

    let chat_fn = FunctionDef {
        name: "chat".to_string(),
        rust_path: "test_lib::chat".to_string(),
        original_rust_path: String::new(),
        params: vec![ParamDef {
            name: "request".to_string(),
            ty: TypeRef::Named("ChatRequest".to_string()),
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
        version: "0.1.0".to_string(),
        types: vec![request_type],
        functions: vec![chat_fn],
        enums: vec![message_enum],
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
        .expect("generate_bindings should succeed");
    let content = &files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap().content;

    assert!(
        content.contains("messages: JsValue"),
        "Vec<TaggedDataEnum> struct field must be stored as JsValue;\nactual content:\n{content}"
    );
    assert!(
        !content.contains("messages: Vec<WasmMessage>"),
        "Vec<TaggedDataEnum> must NOT be Vec<WasmMessage>;\nactual content:\n{content}"
    );

    assert!(
        content.contains("pub fn messages(&self) -> JsValue"),
        "Vec<TaggedDataEnum> getter must return JsValue;\nactual content:\n{content}"
    );

    assert!(
        content.contains("fn set_messages(&mut self, value: JsValue)"),
        "Vec<TaggedDataEnum> setter must accept JsValue;\nactual content:\n{content}"
    );

    assert!(
        content.contains("serde_wasm_bindgen::from_value(val.messages.clone()).unwrap_or_default()"),
        "binding→core From impl must deserialize JsValue via serde_wasm_bindgen;\nactual content:\n{content}"
    );

    assert!(
        content.contains("serde_wasm_bindgen::to_value(&val.messages).unwrap_or(JsValue::NULL)"),
        "core→binding From impl must serialize Vec<Message> via serde_wasm_bindgen;\nactual content:\n{content}"
    );
}

#[path = "backends_wasm_gen_bindings_test/boxed_tagged_enum_fields.rs"]
mod boxed_tagged_enum_fields;

/// Regression coverage for xberg#390: a struct field whose type has no corresponding
/// `TypeDef`/`EnumDef` anywhere in the API surface (a genuinely foreign/unbound Rust type,
/// referenced by `ExtractionConfig::html_options`) must not produce a dangling reference to a
/// `Wasm*` wrapper that is never generated.
///
/// Before this fix, `WasmMapper::named` mapped *any* `TypeRef::Named(name)` to `"{prefix}{name}"`
/// unconditionally, so this field would silently become `html_options: Option<WasmConversionOptions>`
/// even though no `WasmConversionOptions` struct is emitted anywhere — a compile failure only
/// discoverable by running `wasm-pack build`, not by reading the generated source.
#[test]
fn field_referencing_unbound_foreign_type_is_excluded_with_loud_marker() {
    let backend = WasmBackend;

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ExtractionConfig".to_string(),
            rust_path: "test_lib::ExtractionConfig".to_string(),
            fields: vec![
                make_field("use_cache", TypeRef::Primitive(PrimitiveType::Bool), false),
                make_field("html_options", TypeRef::Named("ConversionOptions".to_string()), true),
            ],
            is_clone: true,
            has_default: true,
            ..Default::default()
        }],
        // Deliberately no `ConversionOptions` TypeDef/EnumDef anywhere in the surface — it is a
        // foreign type from a dependency crate alef never source-rooted for this test.
        ..Default::default()
    };

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generate_bindings must succeed even though the field is unbindable");
    let content = &files[0].content;

    assert!(
        !content.contains("WasmConversionOptions"),
        "field referencing an unbound foreign type must not emit a dangling wrapper reference:\n{content}"
    );
    // The name is expected to survive in the ALEF-OMITTED marker comment -- naming the dropped
    // field is the whole point of a loud marker. What must NOT survive is any emitted CODE
    // referring to it, so assert against the struct field, constructor param, getter and setter
    // forms rather than the bare substring.
    for emitted in [
        "html_options:",
        "html_options,",
        "fn html_options",
        "fn set_html_options",
        "self.html_options",
    ] {
        assert!(
            !content.contains(emitted),
            "the unbindable field must be dropped from the struct, constructor, getter and setter \
             (found `{emitted}`):\n{content}"
        );
    }
    assert!(
        content.contains("use_cache: bool"),
        "sibling fields whose types ARE bound must still be emitted normally:\n{content}"
    );
    assert!(
        content.contains("ALEF-OMITTED:"),
        "the omission must be documented in the generated source, not silent:\n{content}"
    );
    assert!(
        content.contains("field `html_options`: type `ConversionOptions`"),
        "the marker must name both the dropped field and the unbound type:\n{content}"
    );
}

#[path = "backends_wasm_gen_bindings_test/cases_1.rs"]
mod cases_1;

#[path = "backends_wasm_gen_bindings_test/cases_2.rs"]
mod cases_2;

#[path = "backends_wasm_gen_bindings_test/cases_3.rs"]
mod cases_3;

#[path = "backends_wasm_gen_bindings_test/cases_4.rs"]
mod cases_4;

#[path = "backends_wasm_gen_bindings_test/cases_5.rs"]
mod cases_5;

#[path = "backends_wasm_gen_bindings_test/cases_6.rs"]
mod cases_6;

#[path = "backends_wasm_gen_bindings_test/cases_7.rs"]
mod cases_7;
