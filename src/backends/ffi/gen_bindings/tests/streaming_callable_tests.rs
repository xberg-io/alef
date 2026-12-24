use super::super::helpers::gen_stream_handle_functions;
use crate::adapters::async_method::callable_test_support;

/// A stream handle used to build a fresh multi-thread runtime per handle, so every live stream
/// held a whole worker pool and its 16 MiB worker stack. The handle must instead drive the one
/// runtime the generated crate already shares between all blocking calls.
#[test]
fn stream_handles_share_the_process_runtime_instead_of_building_one_per_handle() {
    let body = gen_stream_handle_functions(
        "sample",
        "Engine",
        "public_events",
        "events",
        "Item",
        "u32",
        "sample",
        false,
    )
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
        body.contains("alef_block_on_in(get_ffi_runtime(), cancel.as_ref(), stream.next())"),
        "advancing the stream must run on the shared runtime and observe the token:\n{body}"
    );
}

/// The generated `_next` must not hold the stream mutex across the blocking poll: a slow chunk
/// would otherwise keep `_free` waiting behind it, and a producer that never yields never resolves.
/// The stream is taken out under a short lock, polled outside it, and restored afterwards only
/// while the handle is still open.
#[test]
fn stream_next_polls_outside_the_stream_lock_and_restores_only_while_open() {
    let body = gen_stream_handle_functions(
        "sample",
        "Engine",
        "public_events",
        "events",
        "Item",
        "u32",
        "sample",
        false,
    )
    .expect("stream handle generation");
    syn::parse_file(&body).expect("the generated stream handle is valid Rust");
    let next = body
        .split("#[unsafe(no_mangle)]")
        .find(|shim| shim.contains("fn sample_engine_public_events_next("))
        .expect("the next shim is emitted");
    let poll = next.find("alef_block_on_in").expect("the next shim polls the stream");
    let before = &next[..poll];
    assert!(
        before.contains("slot.take()"),
        "the stream must be taken out of the mutex before the blocking poll:\n{next}"
    );
    assert!(
        !before.contains(".as_mut()"),
        "no guard may borrow the stream across the blocking poll:\n{next}"
    );
    let after = &next[poll..];
    assert!(
        after.contains("h.stream.lock()"),
        "the stream must be put back after the poll:\n{next}"
    );
    assert!(
        after.contains("*slot = Some(stream)"),
        "a live chunk must restore the stream for the next call:\n{next}"
    );
    assert!(
        after.contains("!h.closed.load(std::sync::atomic::Ordering::Acquire)"),
        "the restore must be gated on the handle still being open:\n{next}"
    );
}

/// `_free` must publish the closed flag before detaching the handle. An in-flight poll then sees
/// the flag and drops its stream instead of resurrecting it in a handle the registry already
/// removed (the FFI analogue of PHP's `close()` flag and JNI's live-chunk gate).
#[test]
fn free_marks_the_stream_closed_before_detaching_so_a_late_poll_drops_its_chunk() {
    let body = gen_stream_handle_functions(
        "sample",
        "Engine",
        "public_events",
        "events",
        "Item",
        "u32",
        "sample",
        false,
    )
    .expect("stream handle generation");
    let free = body
        .split("#[unsafe(no_mangle)]")
        .find(|shim| shim.contains("fn sample_engine_public_events_free("))
        .expect("the free shim is emitted");
    let mark = free
        .find("h.closed.store(true, std::sync::atomic::Ordering::Release)")
        .expect("free must publish the closed flag");
    let detach = free
        .find("remove_handle::<")
        .expect("free must detach the handle from the registry");
    assert!(
        mark < detach,
        "the closed flag must be published before the handle is detached:\n{free}"
    );
    assert!(
        !free.contains("h.stream.lock()"),
        "free must not wait for the stream mutex an in-flight poll no longer holds:\n{free}"
    );
}

/// `with_handle_mut` takes the handle type and a return type, so every turbofish must name both.
/// The free shim shipped with only the handle type in 0.135.0, which every generated FFI crate
/// with a streaming method rejected with E0107; a parse-only test cannot see that. ~keep
#[test]
fn every_stream_handle_mut_call_names_both_generic_arguments() {
    let body = gen_stream_handle_functions(
        "sample",
        "Engine",
        "public_events",
        "events",
        "Item",
        "u32",
        "sample",
        false,
    )
    .expect("stream handle generation");
    let mut calls = 0;
    for (index, _) in body.match_indices("with_handle_mut::<") {
        let rest = &body[index + "with_handle_mut::<".len()..];
        let turbofish = &rest[..rest.find('>').expect("the turbofish closes")];
        assert!(
            turbofish.contains(','),
            "`with_handle_mut::<{turbofish}>` must name the return generic as well:\n{body}"
        );
        calls += 1;
    }
    assert!(calls > 0, "the stream shims must use with_handle_mut:\n{body}");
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
        let body = gen_stream_handle_functions(
            "sample",
            "Engine",
            "public_events",
            path,
            "Item",
            "u32",
            "sample",
            false,
        )
        .unwrap();
        let call = callable_test_support::awaited_core_call(&body);
        assert!(
            !call.contains("& client_ref"),
            "borrowed receiver must not acquire another reference"
        );
        calls.push((call, expected));
    }
    assert_eq!(calls.len(), 6);
    callable_test_support::verify_dispatch(&calls, false);
    let error = gen_stream_handle_functions(
        "sample",
        "Engine",
        "public_events",
        "events()",
        "Item",
        "u32",
        "sample",
        false,
    )
    .unwrap_err();
    assert!(error.to_string().contains("parsing adapter Rust callable"));
}

#[test]
fn should_refuse_to_poll_a_stream_opened_before_fork() {
    let body = gen_stream_handle_functions(
        "sample",
        "Engine",
        "public_events",
        "events",
        "Item",
        "u32",
        "sample",
        false,
    )
    .expect("stream handle generation");
    assert!(body.contains("process: std::process::id(),"), "{body}");
    assert!(body.contains("the stream was opened before fork"), "{body}");
    assert!(body.contains("std::mem::forget(slot.take());"), "{body}");
}
