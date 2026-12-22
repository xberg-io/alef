use super::*;

/// Test SyncFunction adapter with Python.
/// Asserts that the generated body contains PyErr conversion.
#[test]
fn test_sync_function_python() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "convert".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::convert".to_string(),
        params: vec![AdapterParam {
            name: "input".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: Some("ConvertError".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    assert!(bodies.contains_key("convert"), "Expected 'convert' adapter body");
    let body = &bodies["convert"];

    assert!(
        body.contains("PyErr"),
        "Python body should contain PyErr conversion. Got: {}",
        body
    );
    assert!(body.contains("my_crate::convert"), "Body should reference core path");
    assert!(body.contains(".into()"), "Body should convert arguments with .into()");
}

/// Test SyncFunction adapter with Node.
/// Asserts that the generated body contains napi::Error conversion.
#[test]
fn test_sync_function_node() {
    let mut config = make_config(vec![Language::Node]);
    config.adapters = vec![AdapterConfig {
        name: "validate".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::validate".to_string(),
        params: vec![AdapterParam {
            name: "data".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("bool".to_string()),
        error_type: Some("ValidationError".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Node).expect("build failed");

    assert!(bodies.contains_key("validate"), "Expected 'validate' adapter body");
    let body = &bodies["validate"];

    assert!(
        body.contains(".map_err(alef_napi_err)"),
        "Node body should convert errors through the shared napi converter. Got: {}",
        body
    );
    assert!(body.contains("my_crate::validate"), "Body should reference core path");
}

/// Test AsyncMethod adapter with Python.
/// Asserts that the generated body references async handling and pyo3_async_runtimes.
#[test]
fn test_async_method_python() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "process_async".to_string(),
        pattern: AdapterPattern::AsyncMethod,
        core_path: "process_async".to_string(),
        params: vec![
            AdapterParam {
                name: "request".to_string(),
                ty: "Request".to_string(),
                optional: false,
            },
            AdapterParam {
                name: "timeout".to_string(),
                ty: "u64".to_string(),
                optional: true,
            },
        ],
        returns: Some("Response".to_string()),
        error_type: Some("ProcessError".to_string()),
        owner_type: Some("MyClient".to_string()),
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    assert!(
        bodies.contains_key("MyClient.process_async"),
        "Expected 'MyClient.process_async' adapter body (owner.method pattern)"
    );
    let body = &bodies["MyClient.process_async"];

    assert!(
        body.contains("pyo3_async_runtimes"),
        "Python async body should use pyo3_async_runtimes. Got: {}",
        body
    );
    assert!(body.contains(".await"), "Python async body should contain .await");
    assert!(body.contains("self.inner"), "Async method should reference self.inner");
}

/// Test AsyncMethod adapter with Node.
/// Asserts that the generated body contains proper async/await handling.
#[test]
fn test_async_method_node() {
    let mut config = make_config(vec![Language::Node]);
    config.adapters = vec![AdapterConfig {
        name: "fetch".to_string(),
        pattern: AdapterPattern::AsyncMethod,
        core_path: "fetch".to_string(),
        params: vec![AdapterParam {
            name: "url".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("Data".to_string()),
        error_type: Some("FetchError".to_string()),
        owner_type: Some("HttpClient".to_string()),
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Node).expect("build failed");

    let body = &bodies["HttpClient.fetch"];
    assert!(body.contains(".await"), "Node async body should contain .await");
    assert!(
        body.contains(".map_err(alef_napi_err)"),
        "Node async body should convert errors through the shared napi converter"
    );
}

/// Test CallbackBridge adapter with Python.
/// Asserts that the generated bodies contain struct code and impl code with proper trait impl.
#[test]
fn test_callback_bridge_python() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "event_handler".to_string(),
        pattern: AdapterPattern::CallbackBridge,
        core_path: "my_crate::handler".to_string(),
        params: vec![AdapterParam {
            name: "event".to_string(),
            ty: "Event".to_string(),
            optional: false,
        }],
        returns: Some("Response".to_string()),
        error_type: Some("HandlerError".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: Some("EventHandler".to_string()),
        trait_method: Some("handle_event".to_string()),
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    assert!(
        bodies.contains_key("event_handler.__bridge_struct__"),
        "Expected bridge struct key"
    );
    assert!(
        bodies.contains_key("event_handler.__bridge_impl__"),
        "Expected bridge impl key"
    );

    let struct_code = &bodies["event_handler.__bridge_struct__"];
    let impl_code = &bodies["event_handler.__bridge_impl__"];

    assert!(
        struct_code.contains("pyo3"),
        "Python bridge struct should reference pyo3. Got: {}",
        struct_code
    );
    assert!(
        struct_code.contains("Py<PyAny>"),
        "Python bridge should wrap Python callables"
    );

    assert!(
        impl_code.contains("EventHandler"),
        "Impl should implement specified trait"
    );
    assert!(impl_code.contains("handle_event"), "Impl should contain trait method");
}

/// Test CallbackBridge adapter with Node.
/// Asserts that the generated bodies contain NAPI-specific callback handling.
#[test]
fn test_callback_bridge_node() {
    let mut config = make_config(vec![Language::Node]);
    config.adapters = vec![AdapterConfig {
        name: "request_handler".to_string(),
        pattern: AdapterPattern::CallbackBridge,
        core_path: "my_crate::handler".to_string(),
        params: vec![AdapterParam {
            name: "req".to_string(),
            ty: "Request".to_string(),
            optional: false,
        }],
        returns: Some("Response".to_string()),
        error_type: Some("Error".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: Some("RequestHandler".to_string()),
        trait_method: Some("handle".to_string()),
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Node).expect("build failed");

    let struct_code = &bodies["request_handler.__bridge_struct__"];
    let impl_code = &bodies["request_handler.__bridge_impl__"];

    assert!(
        struct_code.contains("ThreadsafeFunction") || struct_code.contains("napi"),
        "Node bridge should use ThreadsafeFunction or NAPI API. Got: {}",
        struct_code
    );
    assert!(
        impl_code.contains("RequestHandler"),
        "Impl should implement RequestHandler trait"
    );
}

/// Test Streaming adapter with Python.
/// Asserts that the generated bodies contain async iterator handling and struct generation.
#[test]
fn test_streaming_python() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "stream_data".to_string(),
        pattern: AdapterPattern::Streaming,
        core_path: "stream_data".to_string(),
        params: vec![AdapterParam {
            name: "limit".to_string(),
            ty: "u32".to_string(),
            optional: false,
        }],
        returns: None,
        error_type: None,
        owner_type: Some("DataClient".to_string()),
        item_type: Some("DataItem".to_string()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    assert!(
        bodies.contains_key("DataClient.stream_data"),
        "Expected streaming method body"
    );
    assert!(
        bodies.contains_key("DataClient.stream_data.__stream_struct__"),
        "Expected streaming iterator struct under owner-qualified key. Keys: {:?}",
        bodies.keys().collect::<Vec<_>>()
    );

    let method_body = &bodies["DataClient.stream_data"];
    let struct_def = &bodies["DataClient.stream_data.__stream_struct__"];

    assert!(
        method_body.contains("Iterator") || method_body.contains("StreamData"),
        "Method body should reference iterator"
    );

    assert!(
        struct_def.contains("#[pyclass]"),
        "Streaming struct should be a pyclass"
    );
    assert!(
        struct_def.contains("__anext__"),
        "Streaming struct should implement __anext__ for async iteration"
    );

    // Regression test: an `aclose()`'d Python async iterator must stop the forwarder on the
    // spot instead of only noticing on the next `tx.send`. Assert the actual close-detection
    // wiring (the `tx.closed()` select arm plus its `break`), not just the presence of
    // `tokio::select!`, since a select over unrelated arms would also match a weaker assertion.
    assert!(
        method_body.contains("_ = tx.closed() => break,"),
        "Python streaming forwarder must race the sender's closed() future against the next \
         upstream item so a closed consumer stops it immediately. Got: {}",
        method_body
    );
    assert!(
        method_body.contains("tokio::select! {"),
        "Python streaming forwarder must select between consumer close and the next item. Got: {}",
        method_body
    );
    assert!(
        method_body.contains("drop(stream);"),
        "Python streaming forwarder must drop the core stream once the forward loop exits. Got: {}",
        method_body
    );
}

/// Test Streaming adapter with Node.
/// Asserts that the generated body collects stream into Vec.
#[test]
fn test_streaming_node() {
    let mut config = make_config(vec![Language::Node]);
    config.adapters = vec![AdapterConfig {
        name: "list_items".to_string(),
        pattern: AdapterPattern::Streaming,
        core_path: "list_items".to_string(),
        params: vec![],
        returns: None,
        error_type: None,
        owner_type: Some("Client".to_string()),
        item_type: Some("Item".to_string()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Node).expect("build failed");

    let body = &bodies["Client.list_items"];

    assert!(
        body.contains("tokio::sync::mpsc"),
        "Node streaming should use mpsc channel. Got: {}",
        body
    );
    assert!(
        body.contains("tokio::spawn"),
        "Node streaming should spawn background task"
    );
    assert!(
        body.contains("ListItemsIterator"),
        "Node streaming should return iterator struct"
    );

    // Regression test: a dropped JS-side async iterator must stop the forwarder immediately
    // rather than only being noticed on the next `tx.send`. Assert the actual close-detection
    // wiring, not just `tokio::select!` alone, which a weaker assertion could match even without
    // the fix if some other select were ever added to this body.
    assert!(
        body.contains("_ = tx.closed() => break,"),
        "Node streaming forwarder must race the sender's closed() future against the next \
         upstream item so a closed consumer stops it immediately. Got: {}",
        body
    );
    assert!(
        body.contains("tokio::select! {"),
        "Node streaming forwarder must select between consumer close and the next item. Got: {}",
        body
    );
    assert!(
        body.contains("drop(stream);"),
        "Node streaming forwarder must drop the core stream once the forward loop exits. Got: {}",
        body
    );
}

/// Regression for #622: a stream that fails to open must reject the call. The open is awaited
/// with `?` before the forwarding task is spawned; a failed open must not go through the channel.
#[test]
fn test_streaming_node_open_error_rejects_call() {
    let mut config = make_config(vec![Language::Node]);
    config.adapters = vec![AdapterConfig {
        name: "list_items".to_string(),
        pattern: AdapterPattern::Streaming,
        core_path: "list_items".to_string(),
        params: vec![],
        returns: None,
        error_type: None,
        owner_type: Some("Client".to_string()),
        item_type: Some("Item".to_string()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Node).expect("build failed");
    let body = &bodies["Client.list_items"];

    let open = body
        .find("let mut stream = inner.list_items(")
        .unwrap_or_else(|| panic!("the stream must be opened before the task starts. Got: {body}"));
    let spawn = body.find("tokio::spawn").expect("forwarding task");
    assert!(open < spawn, "the open must come before tokio::spawn. Got: {body}");
    let open_stmt = &body[open..spawn];
    assert!(
        open_stmt.contains(".await") && open_stmt.contains("?;"),
        "the open error must propagate with `?`. Got: {body}"
    );
    // Positive twin: errors after the first chunk still go through the channel.
    assert!(
        body.contains("tx.send(Err(alef_napi_err(e)))"),
        "mid-stream errors must still reach the reader. Got: {body}"
    );
    assert!(
        !body.contains("match inner.list_items("),
        "the open result must not be matched inside the task. Got: {body}"
    );
}

/// Test Streaming adapter with R.
///
/// Regression for issue #456: unlike Python/Node above, R's adapter (`gen_r_body`) does not
/// forward items incrementally at all -- it drains the whole stream into a `Vec` with
/// `stream.collect::<Vec<_>>().await` and returns a single `serde_json::to_string(&chunks)`
/// string once the stream completes. `src/docs/language_pages/streaming.rs` used to document
/// R's streaming method as yielding items one at a time (the same text Python/Node get); this
/// pins the real shape so the adapter cannot silently become incremental without the docs
/// override in `streaming.rs`'s `Language::R` arms being revisited too.
#[test]
fn test_streaming_r() {
    let mut config = make_config(vec![Language::R]);
    config.adapters = vec![AdapterConfig {
        name: "chat_stream".to_string(),
        pattern: AdapterPattern::Streaming,
        core_path: "chat_stream".to_string(),
        params: vec![AdapterParam {
            name: "req".to_string(),
            ty: "StreamRequest".to_string(),
            optional: false,
        }],
        returns: None,
        error_type: Some("String".to_string()),
        owner_type: Some("DefaultClient".to_string()),
        item_type: Some("ChatCompletionChunk".to_string()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::R).expect("build failed");

    assert!(
        bodies.contains_key("DefaultClient.chat_stream"),
        "Expected streaming method body. Keys: {:?}",
        bodies.keys().collect::<Vec<_>>()
    );
    // `gen_r_body` returns `(body, None)` -- R has no separate iterator struct the way Python
    // does. A struct key showing up here would mean R started emitting one, which is exactly
    // the kind of change that must not land without revisiting the docs override too.
    assert!(
        !bodies.contains_key("DefaultClient.chat_stream.__stream_struct__"),
        "R streaming should not produce a separate iterator struct"
    );

    let body = &bodies["DefaultClient.chat_stream"];

    assert!(
        body.contains(".collect::<Vec<_>>().await"),
        "R streaming must eagerly collect the whole stream before returning. Got: {}",
        body
    );
    assert!(
        body.contains("serde_json::to_string(&chunks)"),
        "R streaming must return one JSON-encoded string, not forward items. Got: {}",
        body
    );
    // Negative half: none of the per-item forwarding machinery Python/Node use for real
    // incremental streaming should appear here. Its presence would mean R had become
    // incremental without the docs (which currently say it collects eagerly) being updated.
    assert!(
        !body.contains("tokio::sync::mpsc"),
        "R streaming should not use an incremental mpsc forwarder. Got: {}",
        body
    );
    assert!(
        !body.contains("tokio::spawn"),
        "R streaming should not spawn a background forwarding task. Got: {}",
        body
    );
}

/// Test FFI (C ABI) language with SyncFunction.
/// FFI should generate C-compatible code with error handling.
#[test]
fn test_sync_function_ffi() {
    let mut config = make_config(vec![Language::Ffi]);
    config.adapters = vec![AdapterConfig {
        name: "compute".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::compute".to_string(),
        params: vec![AdapterParam {
            name: "value".to_string(),
            ty: "i32".to_string(),
            optional: false,
        }],
        returns: Some("i32".to_string()),
        error_type: None,
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Ffi).expect("build failed");

    let body = &bodies["compute"];

    assert!(
        body.contains("match") && body.contains("Ok(result)") && body.contains("Err(e)"),
        "FFI body should match on Result. Got: {}",
        body
    );
    assert!(body.contains("CString"), "FFI should use CString for returning strings");
    assert!(
        body.contains("update_last_error"),
        "FFI should call update_last_error on error"
    );
}

/// Test Go language with SyncFunction.
/// Go should generate code that calls C FFI and deserializes JSON.
#[test]
fn test_sync_function_go() {
    let mut config = make_config(vec![Language::Go]);
    config.adapters = vec![AdapterConfig {
        name: "transform".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::transform".to_string(),
        params: vec![AdapterParam {
            name: "input".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: None,
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Go).expect("build failed");

    let body = &bodies["transform"];

    assert!(
        body.contains("C.CString"),
        "Go body should call C functions. Got: {}",
        body
    );
    assert!(
        body.contains("json.Unmarshal"),
        "Go body should deserialize JSON result"
    );
    assert!(
        body.contains("json.Unmarshal(cStringBytes(result), &out)"),
        "Go body must parse the result JSON from the C buffer, not through C.GoString. Got: {}",
        body
    );
    assert!(
        !body.contains("C.GoString"),
        "Go body must not allocate a Go string over the whole JSON payload. Got: {}",
        body
    );
    assert!(body.contains("defer C.free"), "Go body should free C-allocated memory");
}

/// `AsyncMethod` Go adapters share the same result decode as the sync body: read the
/// NUL-terminated JSON buffer once with the generated `cStringBytes` helper.
#[test]
fn test_async_method_go_parses_result_json_from_bytes() {
    let mut config = make_config(vec![Language::Go]);
    config.adapters = vec![AdapterConfig {
        name: "transform_async".to_string(),
        pattern: AdapterPattern::AsyncMethod,
        core_path: "my_crate::transform".to_string(),
        params: vec![AdapterParam {
            name: "input".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: None,
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,
        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Go).expect("build failed");

    let body = &bodies["transform_async"];

    assert!(
        body.contains("json.Unmarshal(cStringBytes(result), &out)"),
        "Go async body must parse the result JSON from the C buffer, not through C.GoString. Got: {}",
        body
    );
    assert!(
        !body.contains("C.GoString"),
        "Go async body must not allocate a Go string over the whole JSON payload. Got: {}",
        body
    );
}

/// Test Java (Panama FFI) language with SyncFunction.
/// Java should generate MemorySegment-based FFI code.
#[test]
fn test_sync_function_java() {
    let mut config = make_config(vec![Language::Java]);
    config.adapters = vec![AdapterConfig {
        name: "process".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::process".to_string(),
        params: vec![AdapterParam {
            name: "data".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: None,
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Java).expect("build failed");

    let body = &bodies["process"];

    assert!(
        body.contains("Arena"),
        "Java body should use Arena for memory management. Got: {}",
        body
    );
    assert!(body.contains("MemorySegment"), "Java body should use MemorySegment");
    assert!(
        body.contains("invokeExact"),
        "Java body should invoke function via invokeExact"
    );
}

/// Test C# (P/Invoke) language with SyncFunction.
/// C# should generate P/Invoke code with IntPtr handling.
#[test]
fn test_sync_function_csharp() {
    let mut config = make_config(vec![Language::Csharp]);
    config.adapters = vec![AdapterConfig {
        name: "execute".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::execute".to_string(),
        params: vec![AdapterParam {
            name: "cmd".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: None,
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Csharp).expect("build failed");

    let body = &bodies["execute"];

    assert!(
        body.contains("IntPtr"),
        "C# body should use IntPtr for FFI. Got: {}",
        body
    );
    assert!(
        body.contains("Marshal.PtrToStringUTF8"),
        "C# body should marshal string from pointer"
    );
    assert!(body.contains("FreeString"), "C# body should free allocated memory");
}

/// Test Ruby language with SyncFunction.
/// Ruby should generate Magnus-compatible code.
#[test]
fn test_sync_function_ruby() {
    let mut config = make_config(vec![Language::Ruby]);
    config.adapters = vec![AdapterConfig {
        name: "parse".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::parse".to_string(),
        params: vec![AdapterParam {
            name: "text".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: Some("ParseError".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Ruby).expect("build failed");

    let body = &bodies["parse"];

    assert!(
        body.contains(".map_err(alef_magnus_err)"),
        "Ruby body must preserve typed error dispatch. Got: {}",
        body
    );
    assert!(
        !body.contains("exception_runtime_error()"),
        "Ruby body must not erase typed errors with an unconditional runtime error"
    );
}
