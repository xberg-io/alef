use alef::backends::swift::gen_rust_crate;
use alef::core::config::{ResolvedCrateConfig, TraitBridgeConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, EnumDef, EnumVariant, FieldDef, FunctionDef, MethodDef, ParamDef, PrimitiveType,
    ReceiverKind, TypeDef, TypeRef,
};
use alef::core::template_versions;

fn make_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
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
    }
}

fn make_param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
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
    }
}

fn make_type(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        fields,
        methods: vec![],
        is_opaque: false,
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
    }
}

fn make_enum(name: &str, variants: Vec<&str>) -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        variants: variants
            .into_iter()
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
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,

        is_copy: false,
        has_serde: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    }
}

fn make_config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn make_method(
    name: &str,
    params: Vec<ParamDef>,
    return_type: TypeRef,
    is_async: bool,
    error_type: Option<&str>,
) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async,
        is_static: false,
        error_type: error_type.map(|s| s.to_string()),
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

fn make_trait_type(name: &str, rust_path: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: rust_path.to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods,
        is_opaque: false,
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
    }
}

fn config_with_bridge(trait_name: &str) -> ResolvedCrateConfig {
    let mut cfg = make_config();
    cfg.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,

        unregister_fn: None,

        clear_fn: None,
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
    cfg
}

fn config_with_plugin_bridge(trait_name: &str, super_trait: &str) -> ResolvedCrateConfig {
    let mut cfg = config_with_bridge(trait_name);
    cfg.update_trait_bridge(0, |bridge| bridge.super_trait = Some(super_trait.to_string()));
    cfg
}

fn config_with_full_bridge(
    trait_name: &str,
    unregister_fn: Option<&str>,
    clear_fn: Option<&str>,
) -> ResolvedCrateConfig {
    let mut cfg = make_config();
    cfg.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        super_trait: None,
        registry_getter: Some("demo::plugins::registry::get_test_registry".to_string()),
        register_fn: Some("register_test_plugin".to_string()),
        unregister_fn: unregister_fn.map(str::to_string),
        clear_fn: clear_fn.map(str::to_string),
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
    cfg
}

fn make_minimal_trait_api(trait_name: &str) -> ApiSurface {
    let trait_def = make_trait_type(trait_name, &format!("demo::{trait_name}"), vec![]);
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

/// When a `[[crates.adapters]]` entry has `pattern = "streaming"` and
/// `owner_type` set to an opaque-handle type, the generated `lib.rs` must:
///
/// 1. Declare the opaque `{Owner}{Adapter}StreamHandle` type plus its `_start`
///    free function and `next` method inside the `#[swift_bridge::bridge]` module.
/// 2. Emit a concrete Rust handle struct + `_start` free function (returning
///    `Result<Handle, String>`) + `impl Handle { fn next(&mut self) -> Result<String, String> }`
///    that drives the underlying stream and JSON-encodes each chunk.
///
/// These three pieces back the host-side `AsyncThrowingStream<Item, Error>` wrapper
/// emitted by `gen_bindings::emit_streaming_client_method`. swift-bridge generates the
/// matching Swift `class` shadow with `deinit` so no explicit `_free` is needed.
#[test]
fn streaming_adapter_emits_extern_block_and_rust_shim() {
    use alef::core::ir::ReceiverKind;

    let config = {
        let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo_lib"
sources = ["src/lib.rs"]

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "demo_lib::chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "ChatCompletionRequest"
"#;
        let cfg: alef::core::config::new_config::NewAlefConfig = toml::from_str(toml).expect("test config must parse");
        cfg.resolve().expect("test config must resolve").remove(0)
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo_lib".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "demo_lib::DefaultClient".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "chat".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: Some("DemoError".to_string()),
                doc: String::new(),
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                trait_source: None,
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

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("type DefaultClientChatStreamStreamHandle;"),
        "extern block must declare DefaultClientChatStreamStreamHandle; got:\n{}",
        lib.content
    );
    assert_eq!(
        lib.content.matches("type DefaultClient;").count(),
        1,
        "owner must be declared exactly once (its own block), referenced bare in streaming; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("already_declared"),
        "streaming block must reference the already-declared owner bare, not re-declare it; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("fn default_client_chat_stream_start("),
        "extern block must declare default_client_chat_stream_start; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("Result<DefaultClientChatStreamStreamHandle, AlefBridgeError>"),
        "_start must return Result<Handle, AlefBridgeError>; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("async fn default_client_chat_stream_start(client: &DefaultClient"),
        "_start must be declared as a swift-bridge `async fn`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("async fn next(self: &DefaultClientChatStreamStreamHandle) -> Result<String, AlefBridgeError>"),
        "extern block must declare `async fn next(self: &Handle) -> Result<String, AlefBridgeError>`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("defaultClientChatStreamStart"),
        "extern block must set swift_name = \"defaultClientChatStreamStart\"; got:\n{}",
        lib.content
    );

    assert!(
        lib.content.contains("pub struct DefaultClientChatStreamStreamHandle"),
        "lib.rs must emit a concrete DefaultClientChatStreamStreamHandle struct; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("pub async fn default_client_chat_stream_start("),
        "lib.rs must emit a concrete async _start function; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("impl DefaultClientChatStreamStreamHandle"),
        "lib.rs must emit an `impl` block defining `next` on the handle; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("pub async fn next(&self)"),
        "handle impl must define `async fn next(&self)`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("::futures_util::lock::Mutex<"),
        "the stream must sit behind an async mutex because the guard is held across `.await`; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("self.stream.lock().await"),
        "next() must await the stream lock rather than block on it; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains(".block_on("),
        "stream shims must not block a thread on the runtime; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("Ok(String::new())"),
        "next() must return Ok(String::new()) on clean EOF; got:\n{}",
        lib.content
    );
}

fn make_simple_method(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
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
        has_default_impl: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

fn make_opaque_type(name: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        fields: vec![],
        methods,
        is_opaque: true,
        is_clone: false,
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
    }
}

/// Helper to create a tagged enum with variants that have fields.
fn make_tagged_enum(name: &str, variants: Vec<(&str, Vec<&str>)>) -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        variants: variants
            .into_iter()
            .map(|(v_name, fields)| EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: v_name.to_string(),
                fields: fields
                    .into_iter()
                    .map(|f| FieldDef {
                        version: Default::default(),
                        name: f.to_string(),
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
                    })
                    .collect(),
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
            })
            .collect(),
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
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    }
}

#[path = "backends_swift_gen_rust_crate_test/cases_1.rs"]
mod cases_1;

#[path = "backends_swift_gen_rust_crate_test/cases_2.rs"]
mod cases_2;

#[path = "backends_swift_gen_rust_crate_test/cases_3.rs"]
mod cases_3;

#[path = "backends_swift_gen_rust_crate_test/cases_4.rs"]
mod cases_4;
