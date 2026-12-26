//! Cancellation across the C ABI: every export that blocks on a future has a `_cancellable`
//! sibling taking a trailing cancel-token handle, and the token API aborts the blocked call.

use super::common::resolved_one;
use crate::backends::ffi::gen_bindings::helpers::{gen_ffi_cancel_token, gen_ffi_tokio_runtime};
use crate::backends::ffi::template_env;
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

fn config(with_streaming_adapter: bool) -> crate::core::config::ResolvedCrateConfig {
    let base = r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"
"#;
    let adapter = r#"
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
"#;
    resolved_one(&if with_streaming_adapter {
        format!("{base}{adapter}")
    } else {
        base.to_string()
    })
}

fn async_api(with_async: bool) -> ApiSurface {
    let method = |name: &str, is_async: bool| MethodDef {
        name: name.to_string(),
        params: vec![ParamDef {
            name: "count".to_string(),
            ty: TypeRef::Primitive(PrimitiveType::U32),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Primitive(PrimitiveType::U32),
        is_async,
        error_type: Some("MyError".to_string()),
        receiver: Some(ReceiverKind::Ref),
        ..MethodDef::default()
    };
    ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "my_lib::DefaultClient".to_string(),
            is_opaque: true,
            methods: vec![method("fetch", with_async), method("peek", false)],
            ..TypeDef::default()
        }],
        functions: vec![FunctionDef {
            name: "download".to_string(),
            rust_path: "my_lib::download".to_string(),
            return_type: TypeRef::Unit,
            is_async: with_async,
            error_type: Some("MyError".to_string()),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    }
}

fn generated_lib(api: &ApiSurface, with_streaming_adapter: bool) -> String {
    let files = crate::backends::ffi::FfiBackend
        .generate_bindings(api, &config(with_streaming_adapter))
        .unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    syn::parse_file(&lib.content).expect("generated FFI crate must parse as Rust");
    lib.content.clone()
}

fn signature_of<'a>(source: &'a str, symbol: &str) -> &'a str {
    let marker = format!("pub unsafe extern \"C\" fn {symbol}(");
    let start = source
        .find(&marker)
        .unwrap_or_else(|| panic!("`{symbol}` must be exported, got:\n{source}"));
    let rest = &source[start..];
    &rest[..rest.find(") ->").expect("signature must end with a return type")]
}

/// The export's text, from its signature to the doc comment that opens the next exported item.
fn body_of<'a>(source: &'a str, symbol: &str) -> &'a str {
    let rest = &source[source
        .find(signature_of(source, symbol))
        .expect("signature is in the source")..];
    &rest[..rest.find("\n/// ").unwrap_or(rest.len())]
}

#[test]
fn should_await_an_async_static_constructor_and_export_its_cancellable_sibling() {
    let mut api = async_api(true);
    api.types[0].methods.push(MethodDef {
        name: "connect".to_string(),
        return_type: TypeRef::Named("DefaultClient".to_string()),
        is_async: true,
        is_static: true,
        error_type: Some("MyError".to_string()),
        ..MethodDef::default()
    });

    let source = generated_lib(&api, false);

    assert!(
        source.contains("alef_block_on(get_ffi_runtime(), async { my_lib::DefaultClient::connect().await })"),
        "the constructor must await its future:\n{source}"
    );
    assert!(
        signature_of(&source, "ml_default_client_connect_cancellable").contains("alef_cancel_token: AlefHandle"),
        "the sibling must take a cancel token:\n{source}"
    );
}

#[test]
fn should_await_a_zero_argument_infallible_async_export() {
    let mut api = async_api(true);
    api.types[0].methods.push(MethodDef {
        name: "ping".to_string(),
        return_type: TypeRef::Primitive(PrimitiveType::U32),
        is_async: true,
        is_static: true,
        ..MethodDef::default()
    });
    api.functions.push(FunctionDef {
        name: "tick".to_string(),
        rust_path: "my_lib::tick".to_string(),
        return_type: TypeRef::Primitive(PrimitiveType::U32),
        is_async: true,
        ..FunctionDef::default()
    });

    let source = generated_lib(&api, false);

    for call in ["my_lib::tick().await", "my_lib::DefaultClient::ping().await"] {
        assert!(
            source.contains(&format!("alef_block_on(get_ffi_runtime(), async {{ {call} }})")),
            "`{call}` must run on the runtime:\n{source}"
        );
    }
}

#[test]
fn async_exports_gain_a_cancellable_sibling_with_a_trailing_token_and_the_primary_is_unchanged() {
    let source = generated_lib(&async_api(true), false);

    let primary = signature_of(&source, "ml_default_client_fetch");
    let cancellable = signature_of(&source, "ml_default_client_fetch_cancellable");
    assert!(!primary.contains("alef_cancel_token"), "{primary}");
    assert_eq!(
        cancellable
            .replace(",\n    alef_cancel_token: AlefHandle", "")
            .replace("_cancellable", ""),
        primary,
        "the sibling must be the primary's exact signature plus one trailing token"
    );
    assert!(
        cancellable.trim_end().ends_with("alef_cancel_token: AlefHandle"),
        "{cancellable}"
    );

    let free_primary = signature_of(&source, "ml_download");
    let free_cancellable = signature_of(&source, "ml_download_cancellable");
    assert!(!free_primary.contains("alef_cancel_token"), "{free_primary}");
    assert!(
        free_cancellable.contains("alef_cancel_token: AlefHandle"),
        "{free_cancellable}"
    );

    assert!(
        source
            .contains("alef_block_on_in(get_ffi_runtime(), alef_cancel.as_ref(), async { obj.fetch(count_rs).await })"),
        "the method sibling must race its future against the token:\n{source}"
    );
    assert!(
        source
            .contains("alef_block_on_in(get_ffi_runtime(), alef_cancel.as_ref(), async { my_lib::download().await })"),
        "the function sibling must race its future against the token:\n{source}"
    );
    assert!(
        source.contains("alef_block_on(get_ffi_runtime(), async { obj.fetch(count_rs).await })"),
        "the primary export keeps its uncancellable block_on:\n{source}"
    );

    for symbol in ["ml_cancel_token_new", "ml_cancel_token_cancel", "ml_cancel_token_free"] {
        signature_of(&source, symbol);
    }
    assert!(source.contains("Cancelled = 5"), "{source}");
}

#[test]
fn sync_exports_get_no_cancellable_sibling_and_a_crate_without_async_gets_no_token_api() {
    let source = generated_lib(&async_api(true), false);
    assert!(!source.contains("fn ml_default_client_peek_cancellable"), "{source}");

    let source = generated_lib(&async_api(false), false);
    assert!(!source.contains("_cancellable"), "{source}");
    assert!(!source.contains("cancel_token"), "{source}");
    assert!(!source.contains("AlefCancelState"), "{source}");
}

#[test]
fn a_cancellable_export_waits_for_its_receiver_lock_through_the_token_and_the_primary_does_not() {
    let source = generated_lib(&async_api(true), false);
    let cancellable = body_of(&source, "ml_default_client_fetch_cancellable");
    let primary = body_of(&source, "ml_default_client_fetch");

    let resolve = cancellable
        .find("alef_cancel_state(alef_cancel_token)")
        .expect("the token is resolved up front");
    let acquire = cancellable.find("acquire_handles(").expect("handles are acquired");
    let lock = cancellable
        .find("alef_lock_handle(value, alef_cancel.as_deref())")
        .expect("the receiver lock wait observes the token");
    assert!(resolve < acquire && acquire < lock, "{cancellable}");
    assert!(
        !cancellable.contains("value.lock()"),
        "a blocking lock would make a queued call uncancellable:\n{cancellable}"
    );

    assert!(primary.contains("value.lock()"), "{primary}");
    assert!(!primary.contains("alef_lock_handle"), "{primary}");
    assert!(!primary.contains("alef_cancel"), "{primary}");
}

#[test]
fn a_cancelled_consuming_method_releases_its_receiver_even_while_another_call_holds_it() {
    let mut api = async_api(true);
    for typ in &mut api.types {
        for method in typ.methods.iter_mut().filter(|method| method.name == "fetch") {
            method.receiver = Some(crate::core::ir::ReceiverKind::Owned);
        }
    }
    let source = generated_lib(&api, false);
    let cancellable = body_of(&source, "ml_default_client_fetch_cancellable");

    assert!(
        cancellable.contains("let _ = remove_handle::<my_lib::DefaultClient>(this);"),
        "`take_handle` reports a held handle as busy and leaves it alive:\n{cancellable}"
    );
}

#[test]
fn streaming_adapter_gains_a_cancellable_start_that_the_handle_remembers() {
    let source = generated_lib(&async_api(false), true);

    let start = signature_of(&source, "ml_default_client_chat_stream_start_cancellable");
    assert!(start.contains("alef_cancel_token: AlefHandle"), "{start}");
    assert!(
        !signature_of(&source, "ml_default_client_chat_stream_start").contains("alef_cancel_token"),
        "the primary start keeps its signature"
    );
    assert!(
        source.contains("alef_block_on_in(get_ffi_runtime(), cancel.as_ref(), stream.next())"),
        "the blocking read must observe the token stored on the handle:\n{source}"
    );
}

/// A streaming adapter needs the shared runtime even when the crate exports no async unary call,
/// and every stream handle must reuse that one runtime rather than build another.
#[test]
fn a_streaming_only_surface_still_emits_and_shares_the_one_ffi_runtime() {
    let source = generated_lib(&async_api(false), true);

    assert!(
        source.contains("fn get_ffi_runtime() -> &'static tokio::runtime::Runtime"),
        "a streaming adapter drives the shared runtime, so its helper must be emitted without any \
         async unary call:\n{source}"
    );
    let multi_thread_builder = concat!("tokio::runtime::Builder::", "new_multi_thread()");
    assert_eq!(
        source.matches(multi_thread_builder).count(),
        1,
        "the generated crate must build exactly one tokio runtime (the shared one) no matter how \
         many stream handles it exports:\n{source}"
    );
    assert!(
        !source.contains("STREAM_HANDLE_RUNTIME_STACK_SIZE_BYTES"),
        "a stream handle must not carry its own runtime stack-size tuning:\n{source}"
    );
}

/// The harness compiles the token module against the emitted runtime and a real tokio, so a
/// cancelled call crosses the same handoff an export does. A future that never completes can only
/// be unblocked by the token's own wake-up, so a missed wake-up hangs the harness until its
/// watchdog kills it.
fn run_harness(name: &str, main_body: &str) {
    let last_error = template_env::render(
        "last_error.jinja",
        crate::alef_context! {
            prefix => "smp",
            builtin_prefix => crate::codegen::naming::ffi_builtin_error_code_prefix("smp"),
            error_code_impls => Vec::<String>::new(),
            has_error_code_impls => false,
            taxonomy => Vec::<String>::new(),
            no_error_code => 0,
            conversion_error_code => 1,
            unknown_error_code => 2,
            panic_error_code => 3,
            invalid_handle_error_code => 4,
            cancelled_error_code => 5,
            invalid_argument_error_code => 6,
            invalid_json_error_code => 7,
        },
    );
    let mut registry = template_env::render("handle_registry.rs.jinja", crate::alef_context! {});
    let start = registry
        .find("struct SerializedHandle")
        .expect("serialized helper start");
    let resume = registry[start..]
        .find("fn with_handle")
        .map(|offset| start + offset)
        .expect("core registry helpers resume");
    registry.replace_range(start..resume, "");
    let token_module = gen_ffi_cancel_token("smp");
    let runtime = gen_ffi_tokio_runtime();

    let source = format!(
        r#"// Each scenario drives only part of the emitted items.
#![allow(dead_code)]
use std::cell::RefCell;
use std::ffi::{{c_char, CString}};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{{AtomicUsize, Ordering}};
use std::sync::Arc;
use std::task::{{Context, Poll}};
use std::time::Duration;

{runtime}
{last_error}
{registry}
{token_module}

struct AlefYield(bool);
impl Future for AlefYield {{
    type Output = ();
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<()> {{
        if std::mem::replace(&mut self.0, true) {{
            return Poll::Ready(());
        }}
        cx.waker().wake_by_ref();
        Poll::Pending
    }}
}}

struct Pending {{
    polls: Arc<AtomicUsize>,
    dropped: Arc<AtomicUsize>,
}}
impl Pending {{
    fn new() -> (Self, Arc<AtomicUsize>, Arc<AtomicUsize>) {{
        let polls = Arc::new(AtomicUsize::new(0));
        let dropped = Arc::new(AtomicUsize::new(0));
        (Self {{ polls: polls.clone(), dropped: dropped.clone() }}, polls, dropped)
    }}
}}
impl Future for Pending {{
    type Output = u32;
    fn poll(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<u32> {{
        self.polls.fetch_add(1, Ordering::SeqCst);
        Poll::Pending
    }}
}}
impl Drop for Pending {{
    fn drop(&mut self) {{ self.dropped.fetch_add(1, Ordering::SeqCst); }}
}}

fn error_code() -> i32 {{ unsafe {{ smp_last_error_code() }} }}

// What a generated export does around its future: resolve the token, then race the future.
fn alef_block_on_cancellable<F: Future>(token: AlefHandle, future: F) -> Option<F::Output> {{
    match alef_cancel_state(token) {{
        Ok(state) => alef_block_on_in(get_ffi_runtime(), state.as_ref(), future),
        Err(error) => {{
            set_handle_error(&error);
            None
        }}
    }}
}}

fn waiter_count(token: AlefHandle) -> usize {{
    with_handle::<AlefCancelToken, _>(token, |token| token.0.waiters.lock().unwrap().len()).unwrap()
}}

fn main() {{
    std::thread::spawn(|| {{
        std::thread::sleep(Duration::from_secs(30));
        eprintln!("watchdog: a blocked call was never woken by the token");
        std::process::exit(101);
    }});
    {main_body}
}}
"#
    );

    run_fixture(name, &source);
}

fn run_fixture(name: &str, main_rs: &str) {
    let directory = tempfile::tempdir().expect("temporary directory");
    std::fs::create_dir(directory.path().join("src")).expect("src directory");
    let manifest = format!(
        "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n\
         tokio = {{ version = \"1\", features = [\"rt-multi-thread\"] }}\n"
    );
    std::fs::write(directory.path().join("Cargo.toml"), manifest).expect("write manifest");
    std::fs::write(directory.path().join("src/main.rs"), main_rs).expect("write harness");
    let run = std::process::Command::new(env!("CARGO"))
        .args(["run", "--offline", "--quiet"])
        .current_dir(directory.path())
        .env("CARGO_TARGET_DIR", directory.path().join("target"))
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("cargo run");
    assert!(
        run.status.success(),
        "{}\n{}\n---source---\n{main_rs}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
}

#[test]
fn tripping_a_token_aborts_a_pending_future_drops_it_and_reports_cancelled() {
    run_harness(
        "cancel-pending",
        r#"
    let token = unsafe { smp_cancel_token_new() };
    assert_ne!(token, 0);
    let (future, polls, dropped) = Pending::new();

    let worker = std::thread::spawn(move || {
        let outcome = alef_block_on_cancellable(token, future);
        (outcome, error_code())
    });
    while polls.load(Ordering::SeqCst) == 0 {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(dropped.load(Ordering::SeqCst), 0, "the future is still pending, so it is still alive");
    assert_eq!(unsafe { smp_cancel_token_cancel(token) }, 0);

    let (outcome, code) = worker.join().unwrap();
    assert_eq!(outcome, None, "cancellation yields no output");
    assert_eq!(code, 5, "the failure must be the reserved Cancelled code");
    assert_eq!(dropped.load(Ordering::SeqCst), 1, "the in-flight future must be dropped on cancel");
    assert_eq!(waiter_count(token), 0, "a finished call must not leave its waker registered");
    unsafe { smp_cancel_token_free(token) };
    "#,
    );
}

#[test]
fn a_null_token_never_cancels_and_a_cancelled_token_refuses_to_start() {
    run_harness(
        "cancel-null-and-precancelled",
        r#"
    assert_eq!(alef_block_on_cancellable(0, async { 7_u32 }), Some(7));
    assert_eq!(error_code(), 0, "an uncancelled call leaves the error slot clear");

    let token = unsafe { smp_cancel_token_new() };
    assert_eq!(unsafe { smp_cancel_token_cancel(token) }, 0);
    assert_eq!(unsafe { smp_cancel_token_cancel(token) }, 0, "cancelling twice is harmless");
    let (future, polls, dropped) = Pending::new();
    assert_eq!(alef_block_on_cancellable(token, future), None);
    assert_eq!(error_code(), 5);
    assert_eq!(polls.load(Ordering::SeqCst), 0, "an already-cancelled token must not start the work");
    assert_eq!(dropped.load(Ordering::SeqCst), 1);

    assert_eq!(alef_block_on_cancellable(token, async { 1_u32 }), None, "a cancelled token stays cancelled");

    let fresh = unsafe { smp_cancel_token_new() };
    assert_eq!(alef_block_on_cancellable(fresh, async { 9_u32 }), Some(9), "an untripped token lets the call finish");
    assert_eq!(waiter_count(fresh), 0);
    unsafe {
        smp_cancel_token_free(fresh);
        smp_cancel_token_free(token);
        smp_cancel_token_free(0);
    }
    "#,
    );
}

#[test]
fn one_token_cancels_every_call_sharing_it() {
    run_harness(
        "cancel-shared",
        r#"
    let token = unsafe { smp_cancel_token_new() };
    let mut workers = Vec::new();
    let mut ready = Vec::new();
    for _ in 0..4 {
        let (future, polls, dropped) = Pending::new();
        ready.push((polls, dropped));
        workers.push(std::thread::spawn(move || (alef_block_on_cancellable(token, future), error_code())));
    }
    for (polls, _) in &ready {
        while polls.load(Ordering::SeqCst) == 0 {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(waiter_count(token), 4);
    assert_eq!(unsafe { smp_cancel_token_cancel(token) }, 0);
    for worker in workers {
        assert_eq!(worker.join().unwrap(), (None, 5));
    }
    for (_, dropped) in &ready {
        assert_eq!(dropped.load(Ordering::SeqCst), 1);
    }
    unsafe { smp_cancel_token_free(token) };
    "#,
    );
}

#[test]
fn a_freed_or_forged_token_is_an_invalid_handle_error_and_never_silently_uncancellable() {
    run_harness(
        "cancel-invalid",
        r#"
    let token = unsafe { smp_cancel_token_new() };
    unsafe { smp_cancel_token_free(token) };

    let (future, polls, _) = Pending::new();
    assert_eq!(alef_block_on_cancellable(token, future), None, "a stale token must fail the call, not run it unguarded");
    assert_eq!(error_code(), 4, "a bad token is an invalid-handle error, not a cancellation");
    assert_eq!(polls.load(Ordering::SeqCst), 0);

    assert_eq!(unsafe { smp_cancel_token_cancel(token) }, -1);
    assert_eq!(error_code(), 4);
    assert_eq!(unsafe { smp_cancel_token_cancel(u64::MAX) }, -1);

    unsafe { smp_cancel_token_free(token) };
    assert_eq!(error_code(), 4, "freeing twice reports the stale handle");
    "#,
    );
}

#[test]
fn a_call_queued_behind_a_running_one_is_cancelled_without_waiting_for_it() {
    run_harness(
        "cancel-queued-lock",
        r#"
    let handle = insert_handle(String::from("client")).expect("insert");
    let token = unsafe { smp_cancel_token_new() };
    let entry = handle_registry().lock().unwrap().get(handle).expect("entry");
    let running_call = entry.lock().unwrap();

    let worker = std::thread::spawn(move || {
        let state = alef_cancel_state(token).expect("token").expect("a real token");
        let values = acquire_handles(&[HandleRequest { handle, expected_type: std::any::TypeId::of::<String>() }])
            .expect("acquire must not wait for the running call");
        let locked = alef_lock_handle(&values[0].1, Some(&state));
        (locked.is_none(), error_code(), std::time::Instant::now())
    });
    std::thread::sleep(Duration::from_millis(150));
    assert!(!worker.is_finished(), "the queued call must still be waiting for the running one");

    let tripped = std::time::Instant::now();
    assert_eq!(unsafe { smp_cancel_token_cancel(token) }, 0, "cancel must not wait behind the queued call");
    let (gave_up, code, finished) = worker.join().unwrap();
    assert!(gave_up, "a cancelled wait yields no guard");
    assert_eq!(code, 5, "the failure must be the reserved Cancelled code");
    assert!(
        finished.duration_since(tripped) < Duration::from_millis(500),
        "cancellation must end the wait promptly, took {:?}",
        finished.duration_since(tripped)
    );
    drop(running_call);
    unsafe { smp_cancel_token_free(token) };
    "#,
    );
}

#[test]
fn a_queued_call_still_gets_the_lock_when_the_running_one_finishes_first() {
    run_harness(
        "cancel-queued-lock-handoff",
        r#"
    let handle = insert_handle(String::from("client")).expect("insert");
    let token = unsafe { smp_cancel_token_new() };
    let entry = handle_registry().lock().unwrap().get(handle).expect("entry");
    let running_call = entry.lock().unwrap();

    let spawn_waiter = |with_token: bool| {
        std::thread::spawn(move || {
            let state = alef_cancel_state(if with_token { token } else { 0 }).expect("token");
            let values = acquire_handles(&[HandleRequest { handle, expected_type: std::any::TypeId::of::<String>() }])
                .expect("acquire");
            let started = std::time::Instant::now();
            let guard = alef_lock_handle(&values[0].1, state.as_deref());
            (guard.map(|guard| guard.downcast_ref::<String>().cloned()), started.elapsed())
        })
    };
    let with_token = spawn_waiter(true);
    let without_token = spawn_waiter(false);
    std::thread::sleep(Duration::from_millis(150));
    assert!(!with_token.is_finished() && !without_token.is_finished(), "both must queue, not fail");
    drop(running_call);

    for waiter in [with_token, without_token] {
        let (guard, waited) = waiter.join().unwrap();
        assert_eq!(guard, Some(Some(String::from("client"))), "an untripped token must not abort the wait");
        assert!(waited < Duration::from_secs(5));
    }
    assert_eq!(error_code(), 0);
    unsafe { smp_cancel_token_free(token) };
    "#,
    );
}

#[test]
fn a_large_cancellable_future_fits_a_small_host_stack() {
    run_harness(
        "cancel-large-future",
        r#"
    const BYTES: usize = 96 * 1024;
    let token = unsafe { smp_cancel_token_new() };
    let host = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
        let state = alef_cancel_state(token).ok().flatten();
        alef_block_on_in(get_ffi_runtime(), state.as_ref(), async {
            let held = std::hint::black_box([1_u8; BYTES]);
            AlefYield(false).await;
            held.iter().map(|byte| usize::from(*byte)).sum::<usize>()
        })
    });
    assert_eq!(host.unwrap().join().unwrap(), Some(BYTES));
    unsafe { smp_cancel_token_free(token) };
    "#,
    );
}

#[test]
fn a_cancellable_string_export_records_its_length_under_the_primary_symbol() {
    let mut api = async_api(true);
    api.functions[0].return_type = TypeRef::String;

    let source = generated_lib(&api, false);

    // `ml_download_len` reads the primary's key, so a sibling writing its own would leave it stale.
    let cancellable = body_of(&source, "ml_download_cancellable");
    assert!(
        cancellable.contains("set_last_return_len(\"ml_download\","),
        "{cancellable}"
    );
    assert!(
        !source.contains("set_last_return_len(\"ml_download_cancellable\""),
        "{source}"
    );
}
