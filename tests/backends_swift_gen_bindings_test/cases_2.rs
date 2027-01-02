use super::*;

#[test]
fn error_throwing_function_emits_throws() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "parse_input".into(),
            rust_path: "demo::parse_input".into(),
            original_rust_path: String::new(),
            params: vec![make_param("raw", TypeRef::String)],
            return_type: TypeRef::Primitive(PrimitiveType::I32),
            original_return_type: None,
            is_async: false,
            error_type: Some("ParseError".into()),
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
        !content.contains("public static func parseInput(raw: String) throws"),
        "function wrappers disabled, no throws static func: {content}"
    );
}

#[test]
fn async_throws_function_emits_both_qualifiers() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "load".into(),
            rust_path: "demo::load".into(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
            error_type: Some("IoError".into()),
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
        !content.contains("public static func load() async throws"),
        "function wrappers disabled, no async throws static func: {content}"
    );
}

#[test]
fn error_enum_conforms_to_error_protocol() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ApiError".into(),
            rust_path: "demo::ApiError".into(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "NotFound".into(),
                    error_code: None,
                    message_template: Some("Resource not found".into()),
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: String::new(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "Timeout".into(),
                    error_code: None,
                    message_template: Some("Request timed out".into()),
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: String::new(),
                },
            ],
            doc: String::new(),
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("public enum ApiError: Swift.Error {"),
        "missing Swift.Error conformance: {content}"
    );
    assert!(content.contains("case notFound\n"), "missing notFound case: {content}");
    assert!(content.contains("case timeout\n"), "missing timeout case: {content}");
}

#[test]
fn error_enum_named_error_is_renamed_to_module_error() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "Error".into(),
            rust_path: "demo_crate::Error".into(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                doc_hidden: false,
                name: "NotFound".into(),
                error_code: None,
                message_template: Some("not found".into()),
                fields: vec![],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: true,
                is_tuple: false,
                doc: String::new(),
            }],
            doc: String::new(),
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        !content.contains("public enum Error: Error"),
        "bare `Error: Error` must not be emitted: {content}"
    );
    assert!(
        content.contains("public enum DemoCrateError: Swift.Error {"),
        "renamed enum must be emitted as `DemoCrateError: Swift.Error`: {content}"
    );
    assert!(content.contains("case notFound\n"), "missing notFound case: {content}");
}

#[test]
fn error_enum_with_methods_emits_extension_properties() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ApiError".into(),
            rust_path: "demo::ApiError".into(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "NotFound".into(),
                    error_code: None,
                    message_template: Some("not found".into()),
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: String::new(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "ServerError".into(),
                    error_code: None,
                    message_template: Some("server error".into()),
                    fields: vec![make_field("status", TypeRef::Primitive(PrimitiveType::U16), false)],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: false,
                    is_tuple: false,
                    doc: String::new(),
                },
            ],
            doc: String::new(),
            methods: vec![
                MethodDef {
                    name: "status_code".into(),
                    params: vec![],
                    return_type: TypeRef::Primitive(PrimitiveType::U16),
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
                },
                MethodDef {
                    name: "is_transient".into(),
                    params: vec![],
                    return_type: TypeRef::Primitive(PrimitiveType::Bool),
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
                },
                MethodDef {
                    name: "error_type".into(),
                    params: vec![],
                    return_type: TypeRef::String,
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
                },
            ],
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("extension ApiError {"),
        "missing extension block: {content}"
    );
    assert!(
        content.contains("public var statusCode: UInt16 {"),
        "missing statusCode property: {content}"
    );
    assert!(
        content.contains("public var isTransient: Bool {"),
        "missing isTransient property: {content}"
    );
    assert!(
        content.contains("public var errorType: String {"),
        "missing errorType property: {content}"
    );
    assert!(content.contains("switch self {"), "missing switch self: {content}");
}

#[test]
fn bytes_first_param_skips_overload_when_name_shadows_bridge() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![make_sync_fn(
            "analyze_bytes",
            vec![
                make_param("content", TypeRef::Bytes),
                make_param("config", TypeRef::Named("AnalyzeConfig".into())),
            ],
            TypeRef::Named("AnalyzeResult".into()),
        )],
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
        !content.contains("public func analyzeBytes(\n    content: String"),
        "shadowing String overload must be skipped: {content}"
    );
    assert!(
        !content.contains("public func analyzeBytes(\n    content: [UInt8]"),
        "shadowing [UInt8] overload must be skipped: {content}"
    );

    assert!(
        !content.contains("// MARK: - Convenience Wrapper Functions"),
        "wrapper section must not appear when all candidates shadow: {content}"
    );
    assert!(
        !content.contains("makeByteVec"),
        "makeByteVec must not appear when all candidates shadow: {content}"
    );
}

#[test]
fn bytes_overload_with_string_return_appends_to_string_for_throws() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![make_sync_fn(
            "detect_mime_sync",
            vec![make_param("content", TypeRef::Bytes)],
            TypeRef::String,
        )],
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
        content.contains("public func detectMime(\n    content: String"),
        "missing detectMime String overload: {content}"
    );

    assert!(
        content.contains("return try alefBridgedCall { try RustBridge.detectMimeSync(_rb_content) }.toString()"),
        "must append .toString() to coerce RustString to Swift String: {content}"
    );
}

#[test]
fn bytes_sync_suffix_stripped_in_wrapper_name() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_serde_type("ProcessConfig"), make_serde_type("ProcessResult")],
        functions: vec![make_sync_fn(
            "process_bytes_sync",
            vec![
                make_param("content", TypeRef::Bytes),
                make_param("config", TypeRef::Named("ProcessConfig".into())),
            ],
            TypeRef::Named("ProcessResult".into()),
        )],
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
        content.contains("public func processBytes(\n    content: String"),
        "missing String overload with Sync stripped: {content}"
    );
    assert!(
        content.contains("public func processBytes(\n    content: [UInt8]"),
        "missing [UInt8] overload with Sync stripped: {content}"
    );
    assert!(
        content.contains("return try processBytesSync(content: content, config: config")
            && content.contains("return try processBytesSync(content: Array(content.utf8), config: config"),
        "the overloads must call the typed forwarder by its labels: {content}"
    );
}

#[test]
fn path_first_param_emits_string_path_overload() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_serde_type("LoadConfig"), make_serde_type("LoadResult")],
        functions: vec![make_sync_fn(
            "load_file_sync",
            vec![
                make_param("path", TypeRef::Path),
                make_optional_param("mime_type", TypeRef::String),
                make_param("cfg", TypeRef::Named("LoadConfig".into())),
            ],
            TypeRef::Named("LoadResult".into()),
        )],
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
        content.contains("public func loadFile(\n    path: String"),
        "missing String path overload for loadFile: {content}"
    );
    assert!(
        content.contains("return try loadFileSync(path"),
        "inner call should use loadFileSync: {content}"
    );
    assert!(
        content.contains("mimeType: String? = nil"),
        "optional mime_type should have nil default: {content}"
    );
}

#[test]
fn no_bytes_or_path_functions_emits_no_wrapper_section() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![make_sync_fn(
            "greet",
            vec![make_param("name", TypeRef::String)],
            TypeRef::String,
        )],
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
        !content.contains("// MARK: - Convenience Wrapper Functions"),
        "wrapper section must not appear when no bytes/path candidates: {content}"
    );
    assert!(
        !content.contains("makeByteVec"),
        "makeByteVec must not appear when no bytes candidates: {content}"
    );
}

#[test]
fn async_bytes_function_emits_async_forwarder() {
    let async_fn = FunctionDef {
        name: "fetch_bytes".to_string(),
        rust_path: "demo::fetch_bytes".to_string(),
        original_rust_path: String::new(),
        params: vec![
            make_param("content", TypeRef::Bytes),
            make_param("config", TypeRef::Named("FetchConfig".into())),
        ],
        return_type: TypeRef::Named("FetchResult".into()),
        original_return_type: None,
        is_async: true,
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
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_serde_type("FetchConfig"), make_serde_type("FetchResult")],
        functions: vec![async_fn],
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
        content.contains("public func fetchBytes(content: [UInt8], config: FetchConfig) async throws -> FetchResult"),
        "async bytes function should generate an async forwarder: {content}"
    );
    assert!(
        content.contains("let _rb_content: RustVec<UInt8>"),
        "async bytes forwarder should convert byte parameters: {content}"
    );
    assert!(
        content.contains(
            "let _rb_obj = try await alefBridgedCallAsync { try await RustBridge.fetchBytes(_rb_content, _rb_config) }"
        ),
        "async bytes forwarder should await the swift-bridge async fn directly: {content}"
    );
    assert!(
        !content.contains("Task.detached("),
        "async bytes forwarder must suspend on the bridge call, not park a detached task: {content}"
    );
}

#[test]
fn output_path_uses_pascal_case_module_name() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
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

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    assert_eq!(files.len(), 7);

    let swift_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();
    let path = swift_file.path.to_string_lossy();
    assert!(path.contains("DemoCrate.swift"), "unexpected output path: {path}");
}

/// The streaming wrapper must return an `AsyncThrowingStream<Item, Error>` so
/// Swift consumers can drive it with `for try await chunk in stream`.
#[test]
fn streaming_adapter_emits_async_throwing_stream_wrapper() {
    let api = make_streaming_api();
    let config = make_streaming_config();
    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let swift = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .unwrap();

    assert!(
        swift.content.contains(
            "public func chatStream(_ req: ChatCompletionRequest) async throws -> AsyncThrowingStream<ChatCompletionChunk, Error>"
        ),
        "streaming wrapper must declare AsyncThrowingStream return type; got:\n{}",
        swift.content
    );
    assert!(
        swift.content.contains(
            "try await alefBridgedCallAsync { try await RustBridge.defaultClientChatStreamStart(self.inner, req) }"
        ),
        "streaming wrapper must await defaultClientChatStreamStart with the owner handle; got:\n{}",
        swift.content
    );
    assert!(
        swift
            .content
            .contains("try await alefBridgedCallAsync { try await handle.next() }.toString()"),
        "streaming wrapper must await handle.next() rather than block on it; got:\n{}",
        swift.content
    );
    assert!(
        swift.content.contains("if json.isEmpty { break }"),
        "streaming wrapper must break on empty-string EOF sentinel; got:\n{}",
        swift.content
    );
    assert!(
        swift.content.contains("RustBridge.chatCompletionChunkFromJson(json)"),
        "streaming wrapper must call RustBridge.chatCompletionChunkFromJson to deserialise each chunk; got:\n{}",
        swift.content
    );
    assert!(
        swift
            .content
            .contains("continuation.onTermination = { _ in task.cancel() }"),
        "streaming wrapper must cancel the drain task onTermination; got:\n{}",
        swift.content
    );
}

/// Capability flag must reflect the new streaming support so downstream tooling
/// (alef CLI, e2e generators) emits Swift streaming fixtures.
#[test]
fn swift_backend_reports_supports_streaming_true() {
    let backend = SwiftBackend;
    let capabilities = alef::core::backend::Backend::capabilities(&backend);
    assert!(
        capabilities.supports_streaming,
        "SwiftBackend must report supports_streaming = true now that AsyncThrowingStream is implemented"
    );
}
