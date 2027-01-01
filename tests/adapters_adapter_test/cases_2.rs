use super::*;

/// Test PHP language with SyncFunction.
/// PHP should generate ext-php-rs compatible code.
#[test]
fn test_sync_function_php() {
    let mut config = make_config(vec![Language::Php]);
    config.adapters = vec![AdapterConfig {
        name: "encode".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::encode".to_string(),
        params: vec![AdapterParam {
            name: "input".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: Some("EncodeError".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Php).expect("build failed");

    let body = &bodies["encode"];

    assert!(
        body.contains(".map_err(alef_php_err)"),
        "PHP body must preserve typed error dispatch. Got: {}",
        body
    );
}

/// Test Elixir language with AsyncMethod.
/// Elixir should use tokio runtime blocking in NIFs.
#[test]
fn test_async_method_elixir() {
    let mut config = make_config(vec![Language::Elixir]);
    config.adapters = vec![AdapterConfig {
        name: "call_async".to_string(),
        pattern: AdapterPattern::AsyncMethod,
        core_path: "call_async".to_string(),
        params: vec![AdapterParam {
            name: "arg".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: Some("String".to_string()),
        error_type: Some("Error".to_string()),
        owner_type: Some("Client".to_string()),
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Elixir).expect("build failed");

    let body = &bodies["Client.call_async"];

    assert!(
        body.contains("block_on"),
        "Elixir async body should use block_on. Got: {}",
        body
    );
    assert!(
        body.contains("let alef_runtime = alef_nif_runtime()?;") && body.contains("alef_runtime.block_on"),
        "Elixir async body must drive the shared NIF runtime. Got: {body}"
    );
    assert!(
        !body.contains("tokio::runtime::Builder::new_multi_thread()"),
        "Elixir must not build a runtime per call. Got: {body}"
    );
    assert!(
        !body.contains("tokio::runtime::Runtime::new()"),
        "Elixir must not build a runtime with tokio's default (undersized) stack. Got: {body}"
    );
}

/// Test WASM language with SyncFunction.
/// WASM should use wasm-bindgen error handling with JsValue.
#[test]
fn test_sync_function_wasm() {
    let mut config = make_config(vec![Language::Wasm]);
    config.adapters = vec![AdapterConfig {
        name: "calc".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::calc".to_string(),
        params: vec![AdapterParam {
            name: "n".to_string(),
            ty: "i32".to_string(),
            optional: false,
        }],
        returns: Some("i32".to_string()),
        error_type: Some("Error".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Wasm).expect("build failed");

    let body = &bodies["calc"];

    assert!(
        body.contains(".map_err(alef_wasm_err)"),
        "WASM body should use the shared typed error converter: {body}"
    );
}

/// Test R language with SyncFunction.
/// R should use extendr error handling.
#[test]
fn test_sync_function_r() {
    let mut config = make_config(vec![Language::R]);
    config.adapters = vec![AdapterConfig {
        name: "sum_vals".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::sum_vals".to_string(),
        params: vec![AdapterParam {
            name: "vals".to_string(),
            ty: "Vec<i32>".to_string(),
            optional: false,
        }],
        returns: Some("i32".to_string()),
        error_type: Some("Error".to_string()),
        owner_type: None,
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::R).expect("build failed");

    let body = &bodies["sum_vals"];

    assert!(
        body.contains("extendr_api::Error"),
        "R body should use extendr_api::Error. Got: {}",
        body
    );
}

/// Test SyncFunction with optional parameters.
/// Arguments should be converted with .map(Into::into) for optional params.
#[test]
fn test_sync_function_optional_params() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "format_text".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::format_text".to_string(),
        params: vec![
            AdapterParam {
                name: "text".to_string(),
                ty: "String".to_string(),
                optional: false,
            },
            AdapterParam {
                name: "options".to_string(),
                ty: "FormatOptions".to_string(),
                optional: true,
            },
        ],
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

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    let body = &bodies["format_text"];

    assert!(
        body.contains("text.into()"),
        "Required param should use .into(). Got: {}",
        body
    );
    assert!(
        body.contains("options.map(Into::into)"),
        "Optional param should use .map(Into::into). Got: {}",
        body
    );
}

/// Test multiple adapters in same config.
/// Each adapter should get its own entry in the map.
#[test]
fn test_multiple_adapters() {
    let mut config = make_config(vec![Language::Node]);
    config.adapters = vec![
        AdapterConfig {
            name: "create".to_string(),
            pattern: AdapterPattern::SyncFunction,
            core_path: "my_crate::create".to_string(),
            params: vec![],
            returns: Some("Object".to_string()),
            error_type: None,
            owner_type: None,
            item_type: None,
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: None,

            skip_languages: vec![],
        },
        AdapterConfig {
            name: "destroy".to_string(),
            pattern: AdapterPattern::SyncFunction,
            core_path: "my_crate::destroy".to_string(),
            params: vec![AdapterParam {
                name: "obj".to_string(),
                ty: "Object".to_string(),
                optional: false,
            }],
            returns: None,
            error_type: None,
            owner_type: None,
            item_type: None,
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: None,

            skip_languages: vec![],
        },
    ];

    let bodies = build_adapter_bodies(&config, Language::Node).expect("build failed");

    assert_eq!(bodies.len(), 2, "Should have 2 adapter bodies");
    assert!(bodies.contains_key("create"), "Should have 'create' adapter");
    assert!(bodies.contains_key("destroy"), "Should have 'destroy' adapter");
}

/// Test async method with optional parameters.
#[test]
fn test_async_method_optional_params() {
    let mut config = make_config(vec![Language::Node]);
    config.adapters = vec![AdapterConfig {
        name: "wait".to_string(),
        pattern: AdapterPattern::AsyncMethod,
        core_path: "wait".to_string(),
        params: vec![
            AdapterParam {
                name: "duration".to_string(),
                ty: "u64".to_string(),
                optional: false,
            },
            AdapterParam {
                name: "callback".to_string(),
                ty: "String".to_string(),
                optional: true,
            },
        ],
        returns: Some("()".to_string()),
        error_type: Some("Error".to_string()),
        owner_type: Some("Timer".to_string()),
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Node).expect("build failed");

    let body = &bodies["Timer.wait"];
    assert!(
        body.contains("duration") && body.contains("callback"),
        "Body should handle both required and optional params"
    );
}

/// Test GIL release flag for Python.
/// When gil_release is true, code should be wrapped in py.allow_threads().
#[test]
fn test_sync_function_python_gil_release() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "heavy_compute".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::heavy_compute".to_string(),
        params: vec![AdapterParam {
            name: "data".to_string(),
            ty: "Vec<u8>".to_string(),
            optional: false,
        }],
        returns: Some("u64".to_string()),
        error_type: None,
        owner_type: None,
        item_type: None,
        gil_release: true,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,

        skip_languages: vec![],
    }];

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    let body = &bodies["heavy_compute"];

    assert!(
        body.contains("py.allow_threads"),
        "Python body with gil_release=true should call py.allow_threads. Got: {}",
        body
    );
}

/// Test that bodies map is built successfully with empty adapter list.
#[test]
fn test_empty_adapters() {
    let config = make_config(vec![Language::Python, Language::Node]);

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    assert!(bodies.is_empty(), "Should have no adapter bodies for empty config");
}

/// Test Python with string parameter type handling.
#[test]
fn test_python_string_params() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "concat".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::concat".to_string(),
        params: vec![
            AdapterParam {
                name: "a".to_string(),
                ty: "String".to_string(),
                optional: false,
            },
            AdapterParam {
                name: "b".to_string(),
                ty: "String".to_string(),
                optional: false,
            },
        ],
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

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    let body = &bodies["concat"];
    assert!(
        body.contains("a.into()") || body.contains("(a,") || body.contains("(a)"),
        "Should pass the 'a' param through to the core call; got:\n{body}"
    );
    assert!(
        body.contains("b.into()") || body.contains(" b)") || body.contains(" b,"),
        "Should reference 'b' param"
    );
}

/// Test FFI with string parameters requiring CStr conversion.
#[test]
fn test_ffi_string_conversion() {
    let mut config = make_config(vec![Language::Ffi]);
    config.adapters = vec![AdapterConfig {
        name: "echo".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::echo".to_string(),
        params: vec![AdapterParam {
            name: "msg".to_string(),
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

    let bodies = build_adapter_bodies(&config, Language::Ffi).expect("build failed");

    let body = &bodies["echo"];

    assert!(
        body.contains("CStr::from_ptr") || body.contains("to_str()"),
        "FFI should convert string parameters from C pointers. Got: {}",
        body
    );
}

/// Test Go with numeric parameter conversion.
#[test]
fn test_go_numeric_params() {
    let mut config = make_config(vec![Language::Go]);
    config.adapters = vec![AdapterConfig {
        name: "multiply".to_string(),
        pattern: AdapterPattern::SyncFunction,
        core_path: "my_crate::multiply".to_string(),
        params: vec![
            AdapterParam {
                name: "x".to_string(),
                ty: "i32".to_string(),
                optional: false,
            },
            AdapterParam {
                name: "y".to_string(),
                ty: "i32".to_string(),
                optional: false,
            },
        ],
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

    let bodies = build_adapter_bodies(&config, Language::Go).expect("build failed");

    let body = &bodies["multiply"];

    assert!(
        body.contains("C.") || body.contains("json"),
        "Go should call C functions or use JSON serialization. Got: {}",
        body
    );
}

#[test]
fn test_two_streaming_adapters_share_owner_python_emits_distinct_iterators() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = two_streaming_adapters_on_one_owner();

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build failed");

    let key_crawl = "CrawlEngineHandle.crawl_stream.__stream_struct__";
    let key_batch = "CrawlEngineHandle.batch_crawl_stream.__stream_struct__";
    assert!(
        bodies.contains_key(key_crawl),
        "missing per-adapter iterator key '{key_crawl}'. Keys: {:?}",
        bodies.keys().collect::<Vec<_>>()
    );
    assert!(
        bodies.contains_key(key_batch),
        "missing per-adapter iterator key '{key_batch}'. Keys: {:?}",
        bodies.keys().collect::<Vec<_>>()
    );

    let struct_crawl = &bodies[key_crawl];
    let struct_batch = &bodies[key_batch];

    assert!(
        struct_crawl.contains("CrawlStreamIterator"),
        "crawl_stream iterator struct should be named CrawlStreamIterator. Got: {struct_crawl}"
    );
    assert!(
        struct_batch.contains("BatchCrawlStreamIterator"),
        "batch_crawl_stream iterator struct should be named BatchCrawlStreamIterator. Got: {struct_batch}"
    );
    assert!(
        !struct_crawl.contains("BatchCrawlStreamIterator"),
        "crawl_stream struct must not collide with BatchCrawlStreamIterator. Got: {struct_crawl}"
    );
}

#[test]
fn test_two_streaming_adapters_share_owner_elixir_emits_distinct_handles() {
    let mut config = make_config(vec![Language::Elixir]);
    config.adapters = two_streaming_adapters_on_one_owner();

    let bodies = build_adapter_bodies(&config, Language::Elixir).expect("build failed");

    let key_crawl = "CrawlEngineHandle.crawl_stream.__stream_struct__";
    let key_batch = "CrawlEngineHandle.batch_crawl_stream.__stream_struct__";
    let struct_crawl = bodies
        .get(key_crawl)
        .unwrap_or_else(|| panic!("missing '{key_crawl}'. Keys: {:?}", bodies.keys().collect::<Vec<_>>()));
    let struct_batch = bodies
        .get(key_batch)
        .unwrap_or_else(|| panic!("missing '{key_batch}'. Keys: {:?}", bodies.keys().collect::<Vec<_>>()));

    assert!(
        struct_crawl.contains("crawlenginehandle_crawl_stream_start"),
        "crawl_stream body must define start NIF. Got: {struct_crawl}"
    );
    assert!(
        struct_batch.contains("crawlenginehandle_batch_crawl_stream_start"),
        "batch_crawl_stream body must define batch start NIF. Got: {struct_batch}"
    );

    assert!(
        struct_crawl.contains("CrawlStreamRequest") && !struct_crawl.contains("BatchCrawlStreamRequest"),
        "crawl_stream must use its own request type, not the second adapter's. Got: {struct_crawl}"
    );
    assert!(
        struct_batch.contains("BatchCrawlStreamRequest"),
        "batch_crawl_stream must use its own request type. Got: {struct_batch}"
    );
}

/// Regression: the Elixir streaming start NIF must read-lock and clone the inner
/// handle out of `Arc<RwLock<_>>` before calling the core stream method, mirroring
/// the non-streaming opaque path. Cloning the `Arc<RwLock<_>>` directly compiled to
/// `E0599: no method named <stream_fn> on Arc<RwLock<Handle>>` (surfaced by a downstream
/// streaming e2e).
#[test]
fn should_lock_and_clone_handle_in_elixir_streaming_start_nif() {
    let mut config = make_config(vec![Language::Elixir]);
    config.adapters = two_streaming_adapters_on_one_owner();

    let bodies = build_adapter_bodies(&config, Language::Elixir).expect("build failed");
    let struct_crawl = &bodies["CrawlEngineHandle.crawl_stream.__stream_struct__"];

    assert!(
        struct_crawl.contains("resource.inner.read().unwrap_or_else(|e| e.into_inner()).clone()"),
        "streaming start NIF must read-lock+clone the handle before the core call. Got: {struct_crawl}"
    );
    assert!(
        !struct_crawl.contains("let inner = resource.inner.clone();"),
        "streaming start NIF must not clone the Arc<RwLock<_>> directly (E0599). Got: {struct_crawl}"
    );
}

/// When an adapter has `skip_languages = ["wasm"]` the WASM backend must not
/// receive any body entries for that adapter.
#[test]
fn test_skip_languages_wasm_suppresses_wasm_body() {
    let mut config = make_config(vec![Language::Wasm]);
    config.adapters = vec![AdapterConfig {
        name: "crawl_stream".to_string(),
        pattern: AdapterPattern::Streaming,
        core_path: "crawl_stream".to_string(),
        params: vec![AdapterParam {
            name: "req".to_string(),
            ty: "CrawlStreamRequest".to_string(),
            optional: false,
        }],
        returns: None,
        error_type: Some("CrawlError".to_string()),
        owner_type: Some("CrawlEngineHandle".to_string()),
        item_type: Some("CrawlEvent".to_string()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: Some("sample_crawler::CrawlStreamRequest".to_string()),
        skip_languages: vec!["wasm".to_string()],
    }];

    let bodies = build_adapter_bodies(&config, Language::Wasm).expect("build_adapter_bodies failed");

    assert!(
        !bodies.contains_key("CrawlEngineHandle.crawl_stream"),
        "WASM body must be suppressed when skip_languages contains 'wasm'. Keys: {:?}",
        bodies.keys().collect::<Vec<_>>()
    );
    assert!(
        !bodies.contains_key("CrawlEngineHandle.crawl_stream.__stream_struct__"),
        "WASM struct def must also be suppressed. Keys: {:?}",
        bodies.keys().collect::<Vec<_>>()
    );
}

/// An adapter with skip_languages not containing a given language must still
/// emit bodies for that language as normal.
#[test]
fn test_skip_languages_does_not_suppress_other_languages() {
    let mut config = make_config(vec![Language::Python]);
    config.adapters = vec![AdapterConfig {
        name: "crawl_stream".to_string(),
        pattern: AdapterPattern::Streaming,
        core_path: "crawl_stream".to_string(),
        params: vec![AdapterParam {
            name: "req".to_string(),
            ty: "CrawlStreamRequest".to_string(),
            optional: false,
        }],
        returns: None,
        error_type: Some("CrawlError".to_string()),
        owner_type: Some("CrawlEngineHandle".to_string()),
        item_type: Some("CrawlEvent".to_string()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,
        skip_languages: vec!["wasm".to_string()],
    }];

    let bodies = build_adapter_bodies(&config, Language::Python).expect("build_adapter_bodies failed");

    assert!(
        bodies.contains_key("CrawlEngineHandle.crawl_stream"),
        "Python body must still be emitted when skip_languages only contains 'wasm'. Keys: {:?}",
        bodies.keys().collect::<Vec<_>>()
    );
}
