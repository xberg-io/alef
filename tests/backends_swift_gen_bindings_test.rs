// Test module: diagnostic output to stdout/stderr is expected here. ~keep
#![allow(clippy::print_stdout, clippy::print_stderr)]

use alef::backends::swift::SwiftBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, ParamDef,
    PrimitiveType, TypeDef, TypeRef,
};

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

/// When a data-variant serde enum references a Named type that is NOT in
/// `known_dto_names`, `emit_enum` falls back to a typealias to the opaque
/// `RustBridge.{Enum}` class (Swift cannot synthesise `Codable` for the data
/// variant). In that case the `*FromJson` forwarder must NOT use `JSONDecoder`
/// — opaque bridge classes are not Codable — and must instead forward to the
/// `RustBridge.{enum}FromJson` shim that the Rust crate emits.
#[test]
fn data_variant_serde_enum_with_opaque_field_falls_back_to_rust_bridge_from_json() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "TaggedPayload".into(),
            rust_path: "demo::TaggedPayload".into(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Plain".into(),
                    fields: vec![make_field("text", TypeRef::String, false)],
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
                    name: "Handle".into(),
                    fields: vec![make_field("handle", TypeRef::Named("OpaqueHandle".into()), false)],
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("public typealias TaggedPayload = RustBridge.TaggedPayload"),
        "data-variant enum with non-Codable-safe fields must fall back to typealias:\n{content}"
    );
    assert!(
        content.contains("public func taggedPayloadFromJson(_ json: String) throws -> TaggedPayload"),
        "fromJson forwarder must still be emitted for typealiased serde enums:\n{content}"
    );
    assert!(
        content.contains("return try alefBridgedCall { try RustBridge.taggedPayloadFromJson(json) }"),
        "fromJson forwarder must forward to RustBridge.*FromJson for typealiased enums:\n{content}"
    );
    assert!(
        !content.contains("JSONDecoder().decode(TaggedPayload.self"),
        "must NOT JSONDecoder-decode an opaque RustBridge typealias enum:\n{content}"
    );
}

/// Repro of the sample_router `schemaQueryOnly()` bug: a non-throwing free function
/// whose return type is a first-class DTO must wrap the bridge call in the
/// `try {Dto}(_:)` converter, otherwise Swift rejects the body with
/// `cannot convert return expression of type 'RustBridge.QueryOnlyConfig' to
/// return type '{module}.QueryOnlyConfig'`. The forwarder signature widens to
/// `throws` because the converter is throwing.
#[test]
fn nullary_free_function_returning_named_dto_wraps_bridge_call_in_converter() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "QueryOnlyConfig".to_string(),
            rust_path: "demo::QueryOnlyConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("name", TypeRef::String, false),
                make_field("limit", TypeRef::Primitive(PrimitiveType::U32), false),
            ],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            doc: "Schema config.".to_string(),
            cfg: None,
            is_trait: false,
            has_default: true,
            has_stripped_cfg_fields: false,
            is_return_type: true,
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
        functions: vec![FunctionDef {
            name: "schema_query_only".into(),
            rust_path: "demo::schema_query_only".into(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::Named("QueryOnlyConfig".to_string()),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: "Default schema config.".to_string(),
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("public func schemaQueryOnly() throws -> QueryOnlyConfig"),
        "free function returning a Named DTO must declare `throws` because the converter is throwing:\n{content}"
    );
    assert!(
        content.contains("let _rb = RustBridge.schemaQueryOnly()"),
        "forwarder must bind the bridge result to a local before the converter call:\n{content}"
    );
    assert!(
        content.contains("return try QueryOnlyConfig(_rb)"),
        "forwarder must wrap the bridge value in the `try {{Dto}}(_:)` converter:\n{content}"
    );
    assert!(
        !content.contains("return RustBridge.schemaQueryOnly()"),
        "forwarder must NOT return the low-level `RustBridge.{{Dto}}` value directly — it does not satisfy the declared type:\n{content}"
    );
}

/// Helper: build a FunctionDef with no error type and not async.
fn make_sync_fn(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        params,
        return_type,
        original_return_type: None,
        is_async: false,
        error_type: Some("DemoError".to_string()),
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
    }
}

/// Helper: build an optional ParamDef.
fn make_optional_param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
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
    }
}

/// Helper: build a `ResolvedCrateConfig` with one streaming adapter on
/// `DefaultClient` plus a `client_constructor_body` override (required to make
/// `emit_client_class` consider the owner type).
fn make_streaming_config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "demo_crate::chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "demo_crate::ChatCompletionRequest"

[crates.swift]
client_constructor_body.DefaultClient = "Self { inner: ::demo_crate::DefaultClient::new(api_key, base_url) }"
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

/// Build an `ApiSurface` exposing `DefaultClient` as an opaque type so the
/// gen_bindings pipeline emits a public Swift class wrapper for it.
fn make_streaming_api() -> ApiSurface {
    use alef::core::ir::{MethodDef, ReceiverKind};
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "demo_crate::DefaultClient".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "ping".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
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
    }
}

/// Each streaming adapter's `{Owner}{Adapter}StreamHandle` must have an
/// `extension RustBridge.XStreamHandle: @unchecked Sendable {}` emitted in the generated Swift file.
///
/// Swift 6 strict-concurrency rejects passing non-Sendable types across
/// `Task.detached` boundaries.  The Rust side wraps `Mutex<stream>` and a
/// `tokio::runtime::Runtime` — both thread-safe — so `@unchecked Sendable` is the correct annotation.
#[test]
fn streaming_handle_emits_unchecked_sendable_extension() {
    let api = make_streaming_api();
    let config = make_streaming_config();
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let swift = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();

    assert!(
        swift
            .content
            .contains("extension RustBridge.DefaultClientChatStreamStreamHandle: @unchecked Sendable {}"),
        "generated Swift must declare @unchecked Sendable for the StreamHandle so Swift 6 \
         strict-concurrency allows passing it across Task.detached boundaries; got:\n{}",
        swift.content
    );
}

/// When the streaming adapter's `item_type` appears in `api.types` with
/// `has_serde: true` and populated fields, the Swift backend must emit a native
/// `public struct X: Codable { … }` instead of an opaque typealias.
///
/// The streaming wrapper calls `JSONDecoder().decode(X.self, from: data)`, which
/// requires `X: Decodable`.  An `RustBridge.X` typealias (swift-bridge opaque
/// class) does not satisfy that requirement.
#[test]
fn streaming_chunk_type_with_serde_and_fields_emits_codable_struct() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![
            TypeDef {
                name: "DefaultClient".to_string(),
                rust_path: "demo_crate::DefaultClient".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "ping".to_string(),
                    params: vec![],
                    return_type: TypeRef::String,
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: None,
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
            },
            TypeDef {
                name: "ChatCompletionChunk".to_string(),
                rust_path: "demo_crate::ChatCompletionChunk".to_string(),
                original_rust_path: String::new(),
                fields: vec![
                    make_field("id", TypeRef::String, false),
                    make_field("content", TypeRef::Optional(Box::new(TypeRef::String)), true),
                ],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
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
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "demo_crate::chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "demo_crate::ChatCompletionRequest"

[crates.swift]
client_constructor_body.DefaultClient = "Self { inner: ::demo_crate::DefaultClient::new(api_key, base_url) }"
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let swift = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();

    assert!(
        swift
            .content
            .contains("public struct ChatCompletionChunk: Codable, Sendable, Hashable"),
        "streaming item type must be emitted as a first-class Codable struct; got:\n{}",
        swift.content
    );
    assert!(
        !swift
            .content
            .contains("typealias ChatCompletionChunk = RustBridge.ChatCompletionChunk"),
        "must not emit typealias for first-class Codable struct; got:\n{}",
        swift.content
    );
    assert!(
        swift
            .content
            .contains("JSONDecoder().decode(ChatCompletionChunk.self, from: chunkData)"),
        "streaming wrapper must use JSONDecoder for first-class struct; got:\n{}",
        swift.content
    );
}

/// A DTO with a `Named(S)` field (optional nested struct via field.optional=true) must be
/// emitted as first-class, with `try rb.field().map { try S($0) }` in `init(_ rb:)`.
#[test]
fn complex_dto_with_named_struct_field_emits_first_class_struct() {
    let mut usage_type = make_type(
        "Usage",
        vec![
            make_field("prompt_tokens", TypeRef::Primitive(PrimitiveType::I32), false),
            make_field("completion_tokens", TypeRef::Primitive(PrimitiveType::I32), false),
        ],
    );
    usage_type.has_serde = true;
    usage_type.has_default = true;

    let mut response_type = make_type(
        "ChatResponse",
        vec![
            make_field("model", TypeRef::String, false),
            make_field("usage", TypeRef::Named("Usage".into()), true),
        ],
    );
    response_type.has_serde = true;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![usage_type, response_type],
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
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let swift = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();
    let content = &swift.content;

    assert!(
        content.contains("public struct ChatResponse:"),
        "ChatResponse must be first-class; got:\n{content}"
    );

    assert!(
        content.contains("public let usage: Usage?"),
        "Optional Named field must be Usage?; got:\n{content}"
    );

    assert!(
        content.contains("try rb.usage().map { try Usage($0) }"),
        "init must convert optional Named field via .map; got:\n{content}"
    );
}

/// Repro of the sample_language_pack `process(source:config:)` bug: a free function taking a
/// host-facing Named DTO struct param must convert it via `try param.intoRust()`
/// before calling the swift-bridge extern, which expects the low-level
/// `RustBridge.{Dto}` class. Without this Swift rejects the call with "cannot
/// convert value of type '{Module}.{Dto}' to expected argument type
/// 'RustBridge.{Dto}'".
#[test]
fn forwarder_named_dto_param_calls_into_rust_before_bridge_call() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            {
                let mut ty = make_type(
                    "ProcessConfig",
                    vec![make_field("strict", TypeRef::Primitive(PrimitiveType::Bool), false)],
                );
                ty.has_serde = true;
                ty.is_return_type = true;
                ty
            },
            {
                let mut ty = make_type(
                    "ProcessResult",
                    vec![make_field("ok", TypeRef::Primitive(PrimitiveType::Bool), false)],
                );
                ty.has_serde = true;
                ty.is_return_type = true;
                ty
            },
        ],
        functions: vec![FunctionDef {
            name: "process".into(),
            rust_path: "demo::process".into(),
            original_rust_path: String::new(),
            params: vec![
                make_param("source", TypeRef::String),
                make_param("config", TypeRef::Named("ProcessConfig".into())),
            ],
            return_type: TypeRef::Named("ProcessResult".into()),
            original_return_type: None,
            is_async: false,
            error_type: Some("DemoError".into()),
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("public func process(source: String, config: ProcessConfig) throws -> ProcessResult"),
        "forwarder signature must declare ProcessConfig (host DTO) — not RustBridge.ProcessConfig:\n{content}"
    );
    assert!(
        content.contains("let _rb_config = try config.intoRust()"),
        "forwarder must materialise the bridge value via intoRust() before the bridge call:\n{content}"
    );
    assert!(
        content.contains("let _rb_source = RustString(source)"),
        "forwarder must convert String params to RustString before the bridge call:\n{content}"
    );
    assert!(
        content.contains("RustBridge.process(_rb_source, _rb_config)"),
        "forwarder must pass the converted `_rb_config` local to the bridge:\n{content}"
    );
    assert!(
        !content.contains("RustBridge.process(_rb_source, config)"),
        "forwarder must NOT pass the host DTO directly — bridge expects RustBridge.ProcessConfig:\n{content}"
    );
}

/// Build a serde-enabled, non-opaque DTO type for e2e-helper detection.
fn make_serde_type(name: &str) -> TypeDef {
    let mut ty = make_type(
        name,
        vec![make_field("value", TypeRef::Primitive(PrimitiveType::I32), false)],
    );
    ty.has_serde = true;
    ty.has_default = true;
    ty
}

#[path = "backends_swift_gen_bindings_test/cases_1.rs"]
mod cases_1;

#[path = "backends_swift_gen_bindings_test/cases_2.rs"]
mod cases_2;

#[path = "backends_swift_gen_bindings_test/cases_3.rs"]
mod cases_3;

#[path = "backends_swift_gen_bindings_test/cases_4.rs"]
mod cases_4;
