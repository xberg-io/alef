use super::super::helpers::gen_stream_handle_functions;
use crate::adapters::async_method::callable_test_support;

/// A stream handle used to build a fresh multi-thread runtime per handle, so every live stream
/// held a whole worker pool and its 16 MiB worker stack. The handle must instead drive the one
/// runtime the generated crate already shares between all blocking calls.
#[test]
fn stream_handles_share_the_process_runtime_instead_of_building_one_per_handle() {
    let body = gen_stream_handle_functions("sample", "Engine", "public_events", "events", "Item", "u32", "sample")
        .expect("stream handle generation");

    assert!(
        !body.contains("Builder::new_multi_thread()"),
        "a stream handle must not build its own runtime:\n{body}"
    );
    assert!(
        !body.contains("Runtime::new()"),
        "a stream handle must not build its own runtime:\n{body}"
    );
    assert!(
        !body.contains("tokio::runtime::Runtime"),
        "a stream handle must not own a runtime field:\n{body}"
    );
    assert!(
        !body.contains("STREAM_HANDLE_RUNTIME_STACK_SIZE_BYTES"),
        "a stream handle must not carry its own runtime stack-size tuning:\n{body}"
    );
    assert!(
        body.contains("alef_block_on_in(get_ffi_runtime(), cancel.as_ref(), async {"),
        "stream creation must run on the shared runtime and keep the cancel race:\n{body}"
    );
    assert!(
        body.contains("alef_block_on_in(get_ffi_runtime(), h.cancel.as_ref(), stream.next())"),
        "advancing the stream must run on the shared runtime and observe the token:\n{body}"
    );
}

#[test]
fn stream_handles_compile_the_configured_core_dispatch_with_one_borrow() {
    let paths = [
        ("events", 6),
        ("Engine::events", 6),
        ("<Engine as Events>::events", 7),
        ("helpers::events", 8),
        ("generic::<u8>", 9),
        ("r#type", 10),
    ];
    let mut calls = Vec::new();
    for (path, expected) in paths {
        let body =
            gen_stream_handle_functions("sample", "Engine", "public_events", path, "Item", "u32", "sample").unwrap();
        let call = callable_test_support::awaited_core_call(&body);
        assert!(
            !call.contains("& client_ref"),
            "borrowed receiver must not acquire another reference"
        );
        calls.push((call, expected));
    }
    assert_eq!(calls.len(), 6);
    callable_test_support::verify_dispatch(&calls, false);
    let error = gen_stream_handle_functions("sample", "Engine", "public_events", "events()", "Item", "u32", "sample")
        .unwrap_err();
    assert!(error.to_string().contains("parsing adapter Rust callable"));
}
