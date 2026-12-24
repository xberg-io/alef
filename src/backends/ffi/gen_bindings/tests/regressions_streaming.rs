use super::super::FfiBackend;
use super::common::*;
use crate::core::backend::Backend;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::*;

/// Verify that a `Streaming` adapter causes codegen to emit the three iterator-handle
/// functions (`_start`, `_next`, `_free`) plus the opaque handle struct.
#[test]
fn test_streaming_adapter_emits_iterator_handle_functions() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "chat_stream"
owner_type = "DefaultClient"
item_type = "ChatChunk"
error_type = "MyError"
request_type = "my_lib::ChatRequest"

[[crates.adapters.params]]
name = "req"
type = "ChatRequest"
"#,
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "my_lib::DefaultClient".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "chat_stream".to_string(),
                params: vec![],
                return_type: TypeRef::Unit,
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: Some("MyError".to_string()),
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
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    syn::parse_file(&lib.content).expect("streaming adapter output must be valid Rust syntax");

    assert!(
        lib.content.contains("MlDefaultClientChatStreamStreamHandle"),
        "handle struct must be emitted: got\n{}",
        &lib.content[..lib.content.len().min(3000)]
    );

    assert!(
        lib.content.contains("fn ml_default_client_chat_stream_start("),
        "_start function must be emitted"
    );
    assert!(
        lib.content.contains("fn ml_default_client_chat_stream_next("),
        "_next function must be emitted"
    );
    assert!(
        lib.content.contains("fn ml_default_client_chat_stream_free("),
        "_free function must be emitted"
    );

    // Functions must be #[unsafe(no_mangle)] extern "C"
    assert!(
        lib.content.contains("#[unsafe(no_mangle)]"),
        "functions must be marked #[unsafe(no_mangle)]"
    );
    assert!(
        lib.content
            .contains("pub unsafe extern \"C\" fn ml_default_client_chat_stream_start"),
        "_start must be pub unsafe extern C"
    );
    assert!(
        lib.content
            .contains("pub unsafe extern \"C\" fn ml_default_client_chat_stream_next"),
        "_next must be pub unsafe extern C"
    );
    assert!(
        lib.content
            .contains("pub unsafe extern \"C\" fn ml_default_client_chat_stream_free"),
        "_free must be pub unsafe extern C"
    );

    assert!(
        lib.content.contains("-> AlefHandle"),
        "stream functions must return generational handles"
    );

    assert!(
        lib.content
            .contains("remove_handle::<MlDefaultClientChatStreamStreamHandle>(handle)"),
        "_free must invalidate the stream token through the registry"
    );

    assert!(
        lib.content.contains("insert_handle(chunk)"),
        "chunks must use registry tokens"
    );
    assert!(
        lib.content.contains("acquire_handles(&requests)"),
        "inputs must be validated together"
    );
    assert!(
        lib.content.contains("TypeId::of::<my_lib::ChatRequest>()"),
        "qualified request types must be used verbatim"
    );
    assert!(
        lib.content.contains("locked_handle_ptr::<my_lib::ChatRequest>"),
        "request handle lookup must not duplicate the configured module path"
    );
    assert!(!lib.content.contains("my_lib::my_lib::ChatRequest"));

    // SAFETY comments must be present
    assert!(
        lib.content.contains("// SAFETY:"),
        "generated code must include SAFETY comments on unsafe blocks"
    );

    assert!(
        lib.content.contains("set_last_error"),
        "_next must call set_last_error on error"
    );
}

/// A client type whose handle is produced by an ordinary function (`connect`, mirroring a
/// constructor) and consumed by the callback-style streaming FFI wrapper emitted from
/// `streaming_method_wrapper.jinja`. Every FFI producer hands out `Named` types — client
/// types included — as a scalar `AlefHandle` via `insert_handle`, never `Box::into_raw`,
/// so the streaming wrapper's `client` parameter must accept that same scalar shape rather
/// than a `TYPE *`/`const TYPE *` struct pointer built by construction from a handle that
/// was never a raw pointer to begin with.
fn streaming_client_api() -> (ApiSurface, ResolvedCrateConfig) {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "chat_stream"
owner_type = "DefaultClient"
item_type = "ChatChunk"
error_type = "MyError"
request_type = "my_lib::ChatRequest"

[[crates.adapters.params]]
name = "req"
type = "ChatRequest"
"#,
    );
    let api = ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "my_lib::DefaultClient".to_string(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "chat_stream".to_string(),
                params: vec![],
                return_type: TypeRef::Unit,
                is_async: true,
                error_type: Some("MyError".to_string()),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        }],
        functions: vec![FunctionDef {
            name: "connect".to_string(),
            rust_path: "my_lib::connect".to_string(),
            return_type: TypeRef::Named("DefaultClient".to_string()),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };
    (api, config)
}

/// C ABI regression: the streaming wrapper's `client` parameter must be declared as the same
/// scalar `AlefHandle` every producer of that type returns, not a `TYPE *`/`const TYPE *`
/// struct pointer. Before the fix, `streaming_method_wrapper.jinja` unconditionally declared
/// `client: *const {{ qualified }}`, so cbindgen rendered a pointer-shaped C parameter for a
/// handle that was never a raw pointer, and a caller holding a valid client handle from any
/// producer could not call the streaming entry point without a cast that is wrong by
/// construction.
#[test]
fn streaming_wrapper_client_param_is_scalar_handle_not_struct_pointer() {
    let (api, config) = streaming_client_api();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    let sig_marker = "pub unsafe extern \"C\" fn ml_default_client_chat_stream(";
    let sig_start = lib
        .content
        .find(sig_marker)
        .unwrap_or_else(|| panic!("streaming wrapper must be emitted, got:\n{}", lib.content));
    let after_start = &lib.content[sig_start..];
    let sig_end = after_start.find(") -> i32").expect("streaming wrapper must return i32");
    let signature = &after_start[..sig_end];

    assert!(
        signature.contains("client: AlefHandle"),
        "streaming wrapper's client parameter must be a scalar AlefHandle, got:\n{signature}"
    );
    assert!(
        !signature.contains("*const my_lib::DefaultClient") && !signature.contains("*mut my_lib::DefaultClient"),
        "streaming wrapper's declared signature must not accept the client as a struct pointer, got:\n{signature}"
    );

    syn::parse_file(&lib.content).expect("streaming wrapper output must parse as valid Rust");
}

/// Rustc-consistency regression: the streaming wrapper's `client` handle must be resolved
/// through the same `acquire_handles`/`locked_handle_ptr` registry idiom every other consumer
/// of a client handle uses (see `null_check_self_ref.jinja` and `gen_stream_handle_functions`'s
/// own `_start` function, which already got this right), and must agree with what an ordinary
/// producer function (`connect`) hands out for the same type.
#[test]
fn streaming_wrapper_client_handle_agrees_with_producer_and_uses_registry() {
    let (api, config) = streaming_client_api();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("fn ml_connect(") && lib.content.contains(") -> AlefHandle"),
        "producer function must hand out a scalar handle, got:\n{}",
        lib.content
    );

    let streaming_fn = lib
        .content
        .split("fn ml_default_client_chat_stream(")
        .nth(1)
        .expect("streaming wrapper must be emitted");
    assert!(
        streaming_fn.contains("TypeId::of::<my_lib::DefaultClient>()"),
        "streaming wrapper must validate the client handle against the qualified client type, got:\n{streaming_fn}"
    );
    assert!(
        streaming_fn.contains("locked_handle_ptr::<my_lib::DefaultClient>"),
        "streaming wrapper must resolve the client handle through the shared registry, not a raw cast, got:\n{streaming_fn}"
    );
    assert!(
        !lib.content.contains("my_lib::my_lib::DefaultClient"),
        "qualified client type must not duplicate the configured module path"
    );

    syn::parse_file(&lib.content).expect("streaming wrapper output must parse as valid Rust");
}

#[test]
fn test_client_constructors_emits_type_new_function() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[workspace.client_constructors.DefaultClient]
body = "my_lib::DefaultClient::new(api_key)"
error_type = "String"

[[workspace.client_constructors.DefaultClient.params]]
name = "api_key"
type = "*const std::ffi::c_char"
"#,
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "my_lib::DefaultClient".to_string(),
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
    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("fn ml_default_client_new("),
        "should emit _new function: got\n{}",
        &lib.content[..lib.content.len().min(2000)]
    );
    assert!(
        lib.content.contains("api_key: *const std::ffi::c_char"),
        "should include typed param in signature"
    );
    assert!(
        lib.content.contains("-> AlefHandle"),
        "should return a generational handle"
    );
    assert!(
        lib.content.contains("clear_last_error"),
        "should call clear_last_error at function entry"
    );
    assert!(
        lib.content.contains("set_last_error"),
        "should call set_last_error on Err path"
    );
    assert!(
        lib.content.contains("insert_handle(val)"),
        "should register the value on the Ok path"
    );
}
