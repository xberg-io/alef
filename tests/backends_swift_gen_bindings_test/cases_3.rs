use super::*;

/// Methods on opaque client classes must surface their rustdoc as `///` lines
/// immediately above the `public func …` declaration, routed through the same
/// `emit_doc_comment` helper used for types/enums/errors so formatting matches.
#[test]
fn opaque_class_method_emits_doc_comment_above_signature() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "Client".to_string(),
            rust_path: "demo::Client".to_string(),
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
                doc: "Send a ping request.\nReturns the server greeting.".to_string(),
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

    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.swift]
client_constructor_body.Client = "Self { inner: ::demo::Client::new(api_key, base_url) }"
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let swift = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();

    assert!(
        swift.content.contains("    /// Send a ping request.\n"),
        "method doc summary line must be emitted; got:\n{}",
        swift.content
    );
    assert!(
        swift.content.contains("    /// Returns the server greeting.\n"),
        "method doc continuation line must be emitted; got:\n{}",
        swift.content
    );
    assert!(
        swift
            .content
            .contains("    /// Returns the server greeting.\n    public func ping()"),
        "method doc must sit immediately above the signature; got:\n{}",
        swift.content
    );
}

/// When a method on an opaque client class takes a first-class Swift DTO as a
/// parameter, the generated call site must apply `.intoRust()` to convert the
/// Swift wrapper into the `RustBridge.T` raw type that the bridge function
/// expects.  Without this conversion the Swift compiler rejects the call with
/// "cannot convert value of type 'SampleLlm.T' to expected argument type 'RustBridge.T'".
///
/// The method signature must also carry `throws` because `intoRust()` is itself a throwing function.
#[test]
fn method_with_first_class_dto_param_calls_into_rust_at_call_site() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let mut request_type = make_type(
        "CreateImageRequest",
        vec![
            make_field("prompt", TypeRef::String, false),
            make_field("model", TypeRef::Optional(Box::new(TypeRef::String)), true),
        ],
    );
    request_type.has_serde = true;
    request_type.has_default = true;

    let client_type = TypeDef {
        name: "ImageClient".to_string(),
        rust_path: "demo::ImageClient".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![MethodDef {
            name: "generate_image".to_string(),
            params: vec![make_param("request", TypeRef::Named("CreateImageRequest".into()))],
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
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![client_type, request_type],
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
name = "demo"
sources = ["src/lib.rs"]

[crates.swift]
client_constructor_body.ImageClient = "Self { inner: ::demo::ImageClient::new(api_key, base_url) }"
"#;
    let cfg: alef::core::config::new_config::NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let swift = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();

    assert!(
        swift.content.contains("try request.intoRust()"),
        "call site must apply try request.intoRust() for first-class DTO params; got:\n{}",
        swift.content
    );
    assert!(
        swift
            .content
            .contains("public func generateImage(_ request: CreateImageRequest) async throws -> String"),
        "method signature must include throws when param is a first-class DTO; got:\n{}",
        swift.content
    );
    assert!(
        !swift.content.contains(", request)"),
        "must not forward the Swift wrapper directly to the bridge without .intoRust(); got:\n{}",
        swift.content
    );
}

/// When only DTO params are present (no `error_type`), the method must still
/// emit `throws` on its signature because `intoRust()` is throwing.
#[test]
fn method_with_dto_param_only_adds_throws_even_without_error_type() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let mut req_type = make_type("SpeechRequest", vec![make_field("text", TypeRef::String, false)]);
    req_type.has_serde = true;
    req_type.has_default = true;

    let client_type = TypeDef {
        name: "SpeechClient".to_string(),
        rust_path: "demo::SpeechClient".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![MethodDef {
            name: "create_speech".to_string(),
            params: vec![make_param("req", TypeRef::Named("SpeechRequest".into()))],
            return_type: TypeRef::Bytes,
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
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![client_type, req_type],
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
name = "demo"
sources = ["src/lib.rs"]

[crates.swift]
client_constructor_body.SpeechClient = "Self { inner: ::demo::SpeechClient::new(api_key, base_url) }"
"#;
    let cfg: alef::core::config::new_config::NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let swift = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();

    assert!(
        swift
            .content
            .contains("public func createSpeech(_ req: SpeechRequest) throws"),
        "method with only DTO params must still emit throws; got:\n{}",
        swift.content
    );
    assert!(
        swift.content.contains("try req.intoRust()"),
        "call site must apply try req.intoRust(); got:\n{}",
        swift.content
    );
}

/// First-class struct fields must emit their rustdoc as `///` lines immediately
/// above the `public let` declaration, mirroring how type/enum docs are surfaced.
#[test]
fn first_class_struct_field_emits_doc_comment_above_let() {
    let mut field = make_field("user_id", TypeRef::String, false);
    field.doc = "Stable, opaque identifier.".to_string();
    let mut ty = make_type("User", vec![field]);
    ty.has_serde = true;
    ty.has_default = true;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![ty],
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

    assert!(
        swift
            .content
            .contains("    /// Stable, opaque identifier.\n    public let userId: String"),
        "field doc must sit immediately above the `public let`; got:\n{}",
        swift.content
    );
}

/// A DTO with a `Vec<Named>` field referencing another serde DTO in the same API must be
/// emitted as a first-class `public struct`, with the correct `[T]` stored property and a
/// per-element `JSONDecoder` map in `init(_ rb:)` (the Rust getter returns `Vec<String>`).
#[test]
fn complex_dto_with_vec_named_field_emits_first_class_struct() {
    let mut message_type = make_type("Message", vec![make_field("content", TypeRef::String, false)]);
    message_type.has_serde = true;
    message_type.has_default = true;

    let mut request_type = make_type(
        "ChatRequest",
        vec![
            make_field("model", TypeRef::String, false),
            make_field(
                "messages",
                TypeRef::Vec(Box::new(TypeRef::Named("Message".into()))),
                false,
            ),
            make_field("temperature", TypeRef::Primitive(PrimitiveType::F64), true),
        ],
    );
    request_type.has_serde = true;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![message_type, request_type],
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
        content.contains("public struct Message:"),
        "Message must be first-class; got:\n{content}"
    );
    assert!(
        content.contains("public struct ChatRequest:"),
        "ChatRequest must be first-class; got:\n{content}"
    );

    assert!(
        content.contains("public let messages: [Message]"),
        "Vec<Message> field must emit [Message]; got:\n{content}"
    );

    assert!(
        content.contains("self.messages = try rb.messages().map { try Message($0) }"),
        "init must map each RustVec<Message> element through its first-class initializer; got:\n{content}"
    );

    assert!(
        content.contains("JSONEncoder().encode(self)"),
        "intoRust() must use JSON fallback; got:\n{content}"
    );
    assert!(
        content.contains("chatRequestFromJson"),
        "intoRust() must call from-json shim; got:\n{content}"
    );
}

/// A DTO with an `Optional<Vec<Named>>` field (TypeRef::Optional wrapping) must be emitted as
/// first-class, with a whole-array `JSONDecoder` decode in `init(_ rb:)` (the Rust getter returns
/// a single `String` — one JSON array, or "null" for None — so there is no per-element `.map`).
#[test]
fn complex_dto_with_optional_vec_named_field_emits_first_class_struct() {
    let mut tool_type = make_type("Tool", vec![make_field("name", TypeRef::String, false)]);
    tool_type.has_serde = true;
    tool_type.has_default = true;

    let mut request_type = make_type(
        "ToolRequest",
        vec![
            make_field("model", TypeRef::String, false),
            make_field(
                "tools",
                TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named("Tool".into()))))),
                false,
            ),
        ],
    );
    request_type.has_serde = true;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![tool_type, request_type],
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
        content.contains("public struct ToolRequest:"),
        "ToolRequest must be first-class; got:\n{content}"
    );

    assert!(
        content.contains("public let tools: [Tool]?"),
        "Optional<Vec<Tool>> must emit [Tool]?; got:\n{content}"
    );

    assert!(
        content.contains(
            "try JSONDecoder().decode([Tool]?.self, from: \
             ((rb.tools().toString()).data(using: .utf8) ?? Data(\"null\".utf8)))"
        ),
        "init must whole-array JSON-decode Optional<Vec<Tool>>; got:\n{content}"
    );
}

/// Repro of the sample_language_pack `detectLanguageFromExtension` bug fixed in v0.17.11.
///
/// A non-throwing free function whose Rust signature is
/// `fn detect_language_from_extension(ext: &str) -> Option<&'static str>` is
/// JSON-bridged by swift-bridge: the bridge crate declares the function as
/// `-> String` (the JSON payload), which swift-bridge surfaces on the Swift
/// side as a NON-optional `-> RustString`. The forwarder declares the high-level `-> String?` return matching the IR.
///
/// v0.17.10 attempted to apply `?.toString()` to the bridge call, which is a
/// type error: "cannot use optional chaining on non-optional value of type
/// 'RustString'". The correct fix is to JSON-decode the payload as
/// `String?.self` — JSON `null` decodes to `.none`, a present value to `.some`.
#[test]
fn forwarder_optional_string_return_emits_json_decode_body() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "detect_language_from_extension".into(),
            rust_path: "demo::detect_language_from_extension".into(),
            original_rust_path: String::new(),
            params: vec![make_param("ext", TypeRef::String)],
            return_type: TypeRef::Optional(Box::new(TypeRef::String)),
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("public func detectLanguageFromExtension(ext: String) -> String?"),
        "forwarder signature must declare Optional String return:\n{content}"
    );
    assert!(
        content.contains("let _rb_ext = RustString(ext)"),
        "forwarder must convert String param to RustString before bridge call:\n{content}"
    );
    assert!(
        content.contains("let _rb_json = RustBridge.detectLanguageFromExtension(_rb_ext).toString()"),
        "forwarder must read bridge return as non-optional RustString via .toString():\n{content}"
    );
    assert!(
        content.contains("JSONDecoder().decode(String?.self, from: _rb_data)"),
        "forwarder must JSON-decode the payload as String?.self:\n{content}"
    );
    assert!(
        !content.contains("?.toString()"),
        "v0.17.10 type-error pattern must not reappear (optional-chained .toString \
         on non-optional RustString):\n{content}"
    );
    assert!(
        !content.contains("return RustBridge.detectLanguageFromExtension(_rb_ext)\n"),
        "forwarder must NOT return the raw RustString bridge value:\n{content}"
    );
}

/// Repro of `Optional<Named DTO>` param handling: the forwarder must apply
/// `try param?.intoRust()` to promote the host struct into the low-level bridge
/// type, preserving the optional. The function-level `throws` clause must widen
/// even if the bridge call itself does not throw, because `intoRust()` is
/// throwing.
#[test]
fn forwarder_optional_named_dto_param_uses_optional_chained_into_rust() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![{
            let mut ty = make_type(
                "Options",
                vec![make_field("verbose", TypeRef::Primitive(PrimitiveType::Bool), false)],
            );
            ty.has_serde = true;
            ty.is_return_type = true;
            ty
        }],
        functions: vec![FunctionDef {
            name: "run".into(),
            rust_path: "demo::run".into(),
            original_rust_path: String::new(),
            params: vec![make_optional_param("opts", TypeRef::Named("Options".into()))],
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("public func run(opts: Options? = nil) throws"),
        "throws clause must widen to cover the throwing intoRust() param conversion:\n{content}"
    );
    assert!(
        content.contains("let _rb_opts = try opts?.intoRust()"),
        "forwarder must use optional-chained intoRust() for Optional<Named DTO> params:\n{content}"
    );
    assert!(
        content.contains("RustBridge.run(_rb_opts)"),
        "forwarder must forward the converted `_rb_opts` to the bridge call:\n{content}"
    );
}

#[test]
fn async_function_with_result_and_opaque_param_emits_forwarder() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "sample_crawler".into(),
        version: "0.1.0".into(),
        types: vec![
            {
                let mut handle = make_type("CrawlEngineHandle", vec![]);
                handle.is_opaque = true;
                handle.is_clone = false;
                handle.has_serde = false;
                handle
            },
            make_serde_type("ScrapeResult"),
        ],
        functions: vec![FunctionDef {
            name: "scrape".into(),
            rust_path: "sample_crawler::scrape".into(),
            original_rust_path: String::new(),
            params: vec![
                make_param("engine", TypeRef::Named("CrawlEngineHandle".into())),
                make_param("url", TypeRef::String),
            ],
            return_type: TypeRef::Named("ScrapeResult".into()),
            original_return_type: None,
            is_async: true,
            error_type: Some("CrawlError".into()),
            doc: "Scrape a URL".into(),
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
        content.contains("public func scrape"),
        "async function with opaque param and Result return must emit a forwarder:\n{content}"
    );
    assert!(
        content.contains("async throws"),
        "async function with error_type must have both async and throws qualifiers:\n{content}"
    );
}

#[test]
fn legacy_extraction_type_names_do_not_emit_e2e_wrappers() {
    let mut embed_fn = make_sync_fn(
        "embed_texts_async",
        vec![
            make_param("texts", TypeRef::Vec(Box::new(TypeRef::String))),
            make_param("config", TypeRef::Named("EmbeddingConfig".into())),
        ],
        TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F32))))),
    );
    embed_fn.is_async = true;

    let bytes_fn = make_sync_fn(
        "analyze_bytes_sync",
        vec![make_param("content", TypeRef::Bytes)],
        TypeRef::String,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_serde_type("ExtractionConfig"),
            make_serde_type("BatchBytesItem"),
            make_serde_type("BatchFileItem"),
            make_serde_type("EmbeddingConfig"),
        ],
        functions: vec![embed_fn, bytes_fn],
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
        content
            .contains("public func embedTextsAsync(_ texts: [String], _ configJson: String) async throws -> [[Float]]"),
        "async JSON-config overload must itself be async/throws:\n{content}"
    );
    assert!(
        content.contains("return try await embedTextsAsync(texts: texts, config: config)"),
        "async JSON-config overload must await the typed forwarder:\n{content}"
    );
    assert!(
        !content.contains("E2e Test Convenience Wrappers"),
        "legacy extraction type names must not trigger hardcoded e2e wrappers:\n{content}"
    );
    assert!(
        content.contains("public func extractionConfigFromJson(_ json: String) throws -> ExtractionConfig"),
        "ExtractionConfig should use the generic from-json forwarder:\n{content}"
    );
}
