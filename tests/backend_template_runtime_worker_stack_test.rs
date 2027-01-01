//! Per-backend regression coverage for the worker-stack invariant on tokio runtimes that are
//! emitted from *static code templates* rather than assembled in Rust.
//!
//! A stack overflow inside a tokio worker thread is not a catchable panic: the guard-page fault
//! aborts the whole process (SIGBUS / `EXC_BAD_ACCESS`, `KERN_PROTECTION_FAILURE` on macOS). A
//! consumer whose async work is deep — a nested archive member, a multi-stage OCR pipeline —
//! therefore kills its entire test process rather than failing one call. Tokio's ~2 MB default
//! worker stack is not enough headroom, so every emitted runtime must widen it.
//!
//! These assert on the template sources directly, which keeps them free of any per-backend
//! `ApiSurface` fixture and makes each failure point at the exact file to edit. The
//! generator-wide scan in `generated_runtime_worker_stack_invariant.rs` is the net that catches
//! backends nobody thought to list here; this file names the known ones so a regression reports
//! which backend broke.

/// Project-wide worker stack size for emitted runtimes, as it appears in generated code.
const EXPECTED_STACK_SIZE_LITERAL: &str = "16 * 1024 * 1024";

const MULTI_THREAD_BUILDER: &str = "tokio::runtime::Builder::new_multi_thread()";
const STACK_SIZE_SETTER: &str = ".thread_stack_size(";
const BANNED_CONSTRUCTOR: &str = "Runtime::new()";

fn assert_template_widens_worker_stack(template_name: &str, source: &str) {
    assert!(
        source.contains(MULTI_THREAD_BUILDER),
        "{template_name}: runtime must be built with the multi-thread builder, got:\n{source}"
    );
    assert!(
        source.contains(STACK_SIZE_SETTER),
        "{template_name}: runtime must set an explicit worker stack size — tokio's ~2 MB default \
         is overflowed by a deep consumer future, which aborts the process with SIGBUS instead of \
         raising a catchable panic. Got:\n{source}"
    );
    assert!(
        source.contains(EXPECTED_STACK_SIZE_LITERAL),
        "{template_name}: worker stack size must be the project-wide 16 MiB value, got:\n{source}"
    );
    assert!(
        !source.contains(BANNED_CONSTRUCTOR),
        "{template_name}: `{BANNED_CONSTRUCTOR}` builds a runtime with tokio's default \
         (undersized) worker stack and cannot be widened, got:\n{source}"
    );
}

/// The stack size must be a named constant. A bare literal in emitted code is both a magic
/// number in the consumer's tree and, where a template can be rendered more than once into one
/// file, indistinguishable from a duplicate definition hazard.
fn assert_stack_size_is_a_named_constant(template_name: &str, source: &str) {
    let declares_const = source.contains("_STACK_SIZE_BYTES: usize =");
    assert!(
        declares_const,
        "{template_name}: the worker stack size must be declared as a named `*_STACK_SIZE_BYTES` \
         constant rather than passed as a bare literal, got:\n{source}"
    );
    assert!(
        !source.contains(&format!("{STACK_SIZE_SETTER}{EXPECTED_STACK_SIZE_LITERAL})")),
        "{template_name}: the setter must reference the named constant, not inline the literal, \
         got:\n{source}"
    );
}

/// The Rustler bodies no longer build a runtime themselves: they drive the process-wide
/// `alef_nif_runtime()`, and the 16 MiB worker-stack guarantee moved into that helper. Assert both
/// halves so a per-call runtime cannot return and the stack cannot silently shrink. ~keep
#[test]
fn elixir_rustler_templates_delegate_to_the_shared_runtime() {
    let templates = [
        (
            "rustler/async_infallible_body",
            include_str!("../src/backends/rustler/templates/async_infallible_body.rs.jinja"),
        ),
        (
            "rustler/async_result_body",
            include_str!("../src/backends/rustler/templates/async_result_body.rs.jinja"),
        ),
        (
            "rustler/service_api_entrypoint_call",
            include_str!("../src/backends/rustler/templates/service_api_entrypoint_call.rs.jinja"),
        ),
    ];

    for (name, source) in templates {
        assert!(
            source.contains("alef_nif_runtime()") && source.contains(".block_on"),
            "{name}: the body must drive the shared NIF runtime, got:\n{source}"
        );
        assert!(
            !source.contains(MULTI_THREAD_BUILDER),
            "{name}: the body must not build a runtime per call, got:\n{source}"
        );
    }

    let helper = include_str!("../src/backends/rustler/templates/nif_runtime_helper.rs.jinja");
    assert_template_widens_worker_stack("rustler/nif_runtime_helper", helper);
    assert_stack_size_is_a_named_constant("rustler/nif_runtime_helper", helper);
}

/// `block_on` polls on the calling thread, a BEAM scheduler with a small stack, so the runtime's
/// worker stack size does not cover the NIF's own future. Compile the emitted helper and bodies and
/// drive a future needing several MiB from a thread with a scheduler-sized stack: without a wide
/// stack the process dies with SIGBUS/SIGSEGV. A panic must come back as an error. ~keep
#[test]
fn elixir_rustler_async_bodies_run_a_deep_future_from_a_small_stack_thread() {
    let render = |source: &str, core_call: &str| {
        minijinja::Environment::new()
            .render_str(
                source,
                minijinja::context! { preamble => "", core_call, result_wrap => "result" },
            )
            .expect("template renders")
    };
    let result_body = include_str!("../src/backends/rustler/templates/async_result_body.rs.jinja");
    let infallible_body = include_str!("../src/backends/rustler/templates/async_infallible_body.rs.jinja");
    let fallible = render(result_body, "try_deep(&input)");
    let infallible = render(infallible_body, "deep(&input)");
    // The generator cannot see whether a core future is `Send`, so the body must accept either. ~keep
    let not_send = render(infallible_body, "deep_not_send(&input)");
    let panicking = render(infallible_body, "boom(&input)");
    let adapter = minijinja::Environment::new()
        .render_str(
            include_str!("../src/codegen/templates/adapters/async_elixir_body.rs.jinja"),
            minijinja::context! { core_call => "resource.inner.run()", map_expr => ".map(usize::from)" },
        )
        .expect("adapter renders");
    let main_rs = format!(
        r#"{helper}

#[derive(Debug)]
struct AlefNifError(String);

impl From<String> for AlefNifError {{
    fn from(message: String) -> Self {{
        Self(message)
    }}
}}

fn alef_nif_err(error: std::fmt::Error) -> AlefNifError {{
    AlefNifError(error.to_string())
}}

#[inline(never)]
fn descend(depth: usize) -> usize {{
    let frame = std::hint::black_box([1u8; 64 * 1024]);
    if depth == 0 {{
        return usize::from(frame[0]);
    }}
    descend(depth - 1) + usize::from(std::hint::black_box(frame)[1])
}}

async fn deep(input: &str) -> usize {{
    descend(input.len())
}}

async fn try_deep(input: &str) -> Result<usize, std::fmt::Error> {{
    Ok(deep(input).await)
}}

async fn deep_not_send(input: &str) -> usize {{
    let held = std::rc::Rc::new(input.len());
    tokio::task::yield_now().await;
    deep(input).await + *held - input.len()
}}

async fn boom(input: &str) -> usize {{
    panic!("boom {{input}}")
}}

fn fallible(input: String) -> Result<usize, AlefNifError> {{
{fallible}
}}

fn infallible(input: String) -> Result<usize, AlefNifError> {{
{infallible}
}}

fn locking(input: String) -> Result<usize, AlefNifError> {{
{not_send}
}}

fn panicking(input: String) -> Result<usize, AlefNifError> {{
{panicking}
}}

struct Engine;

impl Engine {{
    async fn run(&self) -> Result<u8, std::fmt::Error> {{
        Ok(u8::try_from(deep(&"x".repeat(16)).await).unwrap_or_default())
    }}
}}

struct Resource {{
    inner: Engine,
}}

fn adapted(resource: std::sync::Arc<Resource>) -> Result<usize, String> {{
{adapter}
}}

fn main() {{
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(|| {{
            let input = "x".repeat(16);
            assert_eq!(fallible(input.clone()).expect("fallible body"), 17);
            assert_eq!(infallible(input.clone()).expect("infallible body"), 17);
            assert_eq!(locking(input.clone()).expect("non-Send body"), 17);
            let AlefNifError(message) = panicking(input).expect_err("a panic is an error");
            assert!(message.contains("boom"), "{{message}}");
            let resource = std::sync::Arc::new(Resource {{ inner: Engine }});
            assert_eq!(adapted(resource).expect("adapter body"), 17);
        }})
        .expect("spawn")
        .join()
        .expect("join");
}}
"#,
        helper = include_str!("../src/backends/rustler/templates/nif_runtime_helper.rs.jinja"),
    );
    run_fixture(&main_rs, "a deep future must not overflow the calling thread");
}

/// Build and run `main_rs` as a throwaway crate that depends on tokio alone.
///
/// ~keep The workspace lockfile is copied in so the offline resolve picks the tokio this test
/// target was built with, which is therefore in the registry cache even on a cold one.
fn run_fixture(main_rs: &str, expectation: &str) {
    let dir = tempfile::tempdir().expect("tempdir must succeed");
    std::fs::create_dir_all(dir.path().join("src")).expect("src dir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        "[package]\nname = \"alef_nif_fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n\
         [dependencies]\ntokio = { version = \"1\", features = [\"rt-multi-thread\"] }\n",
    )
    .expect("Cargo.toml");
    std::fs::copy(
        concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.lock"),
        dir.path().join("Cargo.lock"),
    )
    .expect("Cargo.lock");
    std::fs::write(dir.path().join("src/main.rs"), main_rs).expect("src/main.rs");

    let output = std::process::Command::new("cargo")
        .args(["run", "--offline", "--quiet"])
        .current_dir(dir.path())
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("cargo run must run");
    assert!(
        output.status.success(),
        "{expectation}: {}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stderr),
    );
}

/// The stream opener may await a future that is not `Send`, and a poll that panics must stay a
/// failure: a later poll reporting end of stream would pass a truncated result off as complete.
/// The rustler, serde_json and futures_util items the template names are stood in for. ~keep
#[test]
fn elixir_rustler_stream_nifs_accept_non_send_openers_and_keep_poll_failures() {
    let template = minijinja::Environment::new()
        .render_str(
            include_str!("../src/codegen/templates/adapters/streaming_elixir_body.rs.jinja"),
            minijinja::context! {
                owner_type => "Engine",
                core_path => "open",
                next_fn => "engine_open_next",
                handle_struct => "EngineOpenHandle",
                core_import => "core",
                item_type => "Chunk",
                error_type => "Error",
                start_fn => "engine_open_start",
                req_param_name => "request",
                req_param_type => "String",
                bindings_block => "",
                core_call => "inner.open(request)",
            },
        )
        .expect("template renders");
    let nifs: String = template
        .lines()
        .filter(|line| !line.starts_with("#[rustler::"))
        .map(|line| format!("{line}\n"))
        .collect();
    let helper = include_str!("../src/backends/rustler/templates/nif_runtime_helper.rs.jinja");
    let main_rs = format!(
        r#"{helper}
{STREAM_STUBS}
{nifs}
fn main() {{
    let engine = rustler::ResourceArc::new(Engine {{ inner: std::sync::RwLock::new(Inner) }});
    let handle = engine_open_start(engine, "x".into()).expect("open");
    assert_eq!(engine_open_next(handle.clone()).expect("first chunk"), Some("1".to_string()));
    let AlefNifError(message) = engine_open_next(handle.clone()).expect_err("a panicking poll is an error");
    assert!(message.contains("second poll panics"), "{{message}}");
    let AlefNifError(message) = engine_open_next(handle).expect_err("a failed stream never reports end of stream");
    assert!(message.contains("second poll panics"), "{{message}}");

    let engine = rustler::ResourceArc::new(Engine {{ inner: std::sync::RwLock::new(Inner) }});
    let handle = engine_open_start(engine, "fail".into()).expect("open");
    for _ in 0..2 {{
        let AlefNifError(message) = engine_open_next(handle.clone()).expect_err("a failed item is an error");
        assert_eq!(message, "mid-stream");
    }}
    let engine = rustler::ResourceArc::new(Engine {{ inner: std::sync::RwLock::new(Inner) }});
    let Err(AlefNifError(message)) = engine_open_start(engine, "refuse".into()) else {{
        panic!("a failed open is an error");
    }};
    assert_eq!(message, "refused");
}}
"#
    );
    run_fixture(&main_rs, "stream NIF behaviour");
}

const STREAM_STUBS: &str = r#"
mod rustler {
    #[derive(Debug)]
    pub struct ResourceArc<T>(std::sync::Arc<T>);
    impl<T: Resource> ResourceArc<T> {
        pub fn new(value: T) -> Self {
            Self(std::sync::Arc::new(value))
        }
    }
    impl<T> Clone for ResourceArc<T> {
        fn clone(&self) -> Self {
            Self(self.0.clone())
        }
    }
    impl<T> std::ops::Deref for ResourceArc<T> {
        type Target = T;
        fn deref(&self) -> &T {
            &self.0
        }
    }
    pub trait Resource {}
}

mod futures_util {
    pub mod stream {
        pub type BoxStream<'a, T> = std::pin::Pin<Box<dyn Stream<Item = T> + Send + 'a>>;
        pub trait Stream: Unpin {
            type Item;
            fn pull(&mut self) -> Option<Self::Item>;
        }
    }
    pub trait StreamExt: stream::Stream {
        fn next(&mut self) -> Next<'_, Self> {
            Next(self)
        }
    }
    impl<S: stream::Stream + ?Sized> StreamExt for S {}

    /// Like the real one, borrows the stream and so holds no item that could make it non-`Send`.
    pub struct Next<'a, S: ?Sized>(&'a mut S);
    impl<S: stream::Stream + ?Sized> std::future::Future for Next<'_, S> {
        type Output = Option<S::Item>;
        fn poll(mut self: std::pin::Pin<&mut Self>, _: &mut std::task::Context<'_>) -> std::task::Poll<Self::Output> {
            std::task::Poll::Ready(self.0.pull())
        }
    }
}

mod serde_json {
    pub fn to_string(value: &std::rc::Rc<u8>) -> Result<String, std::fmt::Error> {
        Ok(value.to_string())
    }
}

mod core {
    // Neither is `Send`: a `Send` stream may still build such a value while it is polled. ~keep
    pub type Chunk = std::rc::Rc<u8>;

    #[derive(Debug)]
    pub struct Error(pub std::rc::Rc<&'static str>);

    impl std::fmt::Display for Error {
        fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str(&self.0)
        }
    }
}

#[derive(Debug)]
pub struct AlefNifError(String);

impl From<String> for AlefNifError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

fn alef_nif_err(error: core::Error) -> AlefNifError {
    AlefNifError(error.to_string())
}

struct PanicsSecond(u8);

impl futures_util::stream::Stream for PanicsSecond {
    type Item = Result<core::Chunk, core::Error>;
    fn pull(&mut self) -> Option<Self::Item> {
        self.0 += 1;
        assert!(self.0 < 2, "second poll panics");
        Some(Ok(std::rc::Rc::new(self.0)))
    }
}

struct Fails;

impl futures_util::stream::Stream for Fails {
    type Item = Result<core::Chunk, core::Error>;
    fn pull(&mut self) -> Option<Self::Item> {
        Some(Err(core::Error(std::rc::Rc::new("mid-stream"))))
    }
}

#[derive(Clone)]
struct Inner;

impl Inner {
    async fn open(
        &self,
        request: String,
    ) -> Result<futures_util::stream::BoxStream<'static, Result<core::Chunk, core::Error>>, core::Error> {
        let not_send = std::rc::Rc::new(0u8);
        tokio::task::yield_now().await;
        match request.as_str() {
            "refuse" => Err(core::Error(std::rc::Rc::new("refused"))),
            "fail" => Ok(Box::pin(Fails)),
            _ => Ok(Box::pin(PanicsSecond(*not_send))),
        }
    }
}

pub struct Engine {
    inner: std::sync::RwLock<Inner>,
}

impl rustler::Resource for Engine {}
"#;

#[test]
fn elixir_rustler_trait_sync_body_uses_runtime_independent_reply_helpers() {
    let source = include_str!("../src/backends/rustler/templates/trait_sync_method_body.rs.jinja");
    assert!(
        source.contains("std::sync::mpsc::sync_channel"),
        "the sync reply wait must use a standard channel that does not enter Tokio's blocking-region check, got:\n{source}"
    );
    assert!(
        source.contains("alef_trait_send(") && source.contains("alef_trait_wait("),
        "send and wait must go through the runtime-aware helpers, got:\n{source}"
    );
    assert!(
        !source.contains("blocking_recv"),
        "the sync body must not call Tokio's runtime-bound blocking_recv, got:\n{source}"
    );
    assert!(
        !source.contains("tokio::task::spawn_blocking"),
        "the sync body must not call spawn_blocking directly (it panics with no runtime), got:\n{source}"
    );
}

#[test]
fn elixir_rustler_trait_reply_helpers_run_without_or_inside_a_current_thread_runtime() {
    let dir = tempfile::tempdir().expect("tempdir must succeed");
    let lib_rs = format!(
        r#"#![cfg_attr(not(test), allow(dead_code))]

{helpers}

struct NifRuntime;

impl NifRuntime {{
    fn spawn_blocking<F: FnOnce() + Send + 'static>(&self, f: F) {{
        f();
    }}
}}

fn alef_nif_runtime() -> Result<&'static NifRuntime, String> {{
    static RUNTIME: NifRuntime = NifRuntime;
    Ok(&RUNTIME)
}}

mod tokio {{
    pub mod runtime {{
        use std::cell::Cell;

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum RuntimeFlavor {{
            CurrentThread,
            MultiThread,
        }}

        thread_local! {{
            static FLAVOR: Cell<Option<RuntimeFlavor>> = const {{ Cell::new(None) }};
        }}

        pub struct Handle;

        impl Handle {{
            pub fn try_current() -> Result<Handle, ()> {{
                FLAVOR.with(|flavor| flavor.get().map(|_| Handle)).ok_or(())
            }}

            pub fn runtime_flavor(&self) -> RuntimeFlavor {{
                FLAVOR.with(|flavor| flavor.get().expect("a handle implies a flavor"))
            }}
        }}

        pub fn set_current(flavor: Option<RuntimeFlavor>) {{
            FLAVOR.with(|cell| cell.set(flavor));
        }}
    }}

    pub mod task {{
        use std::cell::Cell;

        thread_local! {{
            static BLOCK_IN_PLACE: Cell<bool> = const {{ Cell::new(false) }};
            static SPAWN_BLOCKING: Cell<bool> = const {{ Cell::new(false) }};
        }}

        pub fn spawn_blocking<F: FnOnce() + Send + 'static>(f: F) {{
            if super::runtime::Handle::try_current().is_err() {{
                panic!("spawn_blocking called outside a runtime");
            }}
            SPAWN_BLOCKING.with(|called| called.set(true));
            f();
        }}

        pub fn block_in_place<F: FnOnce() -> R, R>(f: F) -> R {{
            let is_multi_thread = super::runtime::Handle::try_current()
                .is_ok_and(|handle| handle.runtime_flavor() == super::runtime::RuntimeFlavor::MultiThread);
            if !is_multi_thread {{
                panic!("block_in_place requires a multi-thread runtime");
            }}
            BLOCK_IN_PLACE.with(|called| called.set(true));
            f()
        }}

        pub fn block_in_place_was_called() -> bool {{
            BLOCK_IN_PLACE.with(|called| called.get())
        }}

        pub fn spawn_blocking_was_called() -> bool {{
            SPAWN_BLOCKING.with(|called| called.get())
        }}

        pub fn reset() {{
            BLOCK_IN_PLACE.with(|called| called.set(false));
            SPAWN_BLOCKING.with(|called| called.set(false));
        }}
    }}
}}

#[cfg(test)]
mod tests {{
    use super::*;
    use std::sync::atomic::{{AtomicBool, Ordering}};
    use std::sync::mpsc::sync_channel;
    use std::sync::Arc;

    fn round_trip() -> String {{
        let (tx, rx) = sync_channel::<Result<String, String>>(1);
        let sender = std::thread::spawn(move || {{
            tx.send(Ok("pong".to_string())).expect("send reply");
        }});
        let sent = Arc::new(AtomicBool::new(false));
        let sent_in_send = sent.clone();
        alef_trait_send(move || sent_in_send.store(true, Ordering::SeqCst));
        let reply = alef_trait_wait(|| rx.recv());
        sender.join().expect("sender thread");
        assert!(sent.load(Ordering::SeqCst), "send closure must run");
        reply.expect("reply received").expect("successful reply")
    }}

    #[test]
    fn no_runtime_sends_inline_and_waits_without_entering_a_runtime() {{
        tokio::runtime::set_current(None);
        tokio::task::reset();
        assert_eq!(round_trip(), "pong");
        assert!(!tokio::task::spawn_blocking_was_called());
        assert!(!tokio::task::block_in_place_was_called());
    }}

    #[test]
    fn current_thread_runtime_sends_on_the_blocking_pool_and_waits_directly() {{
        tokio::runtime::set_current(Some(tokio::runtime::RuntimeFlavor::CurrentThread));
        tokio::task::reset();
        assert_eq!(round_trip(), "pong");
        assert!(tokio::task::spawn_blocking_was_called());
        assert!(!tokio::task::block_in_place_was_called());
    }}

    #[test]
    fn multi_thread_runtime_moves_the_wait_into_block_in_place() {{
        tokio::runtime::set_current(Some(tokio::runtime::RuntimeFlavor::MultiThread));
        tokio::task::reset();
        assert_eq!(round_trip(), "pong");
        assert!(tokio::task::spawn_blocking_was_called());
        assert!(tokio::task::block_in_place_was_called());
    }}
}}
"#,
        helpers = include_str!("../src/backends/rustler/templates/trait_reply_helpers.rs.jinja")
    );
    std::fs::create_dir_all(dir.path().join("src")).expect("src dir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "alef_trait_reply_helpers_fixture"
version = "0.1.0"
edition = "2024"
"#,
    )
    .expect("Cargo.toml");
    std::fs::write(dir.path().join("src/lib.rs"), lib_rs).expect("src/lib.rs");

    let output = std::process::Command::new("cargo")
        .args(["test", "--offline", "--quiet"])
        .current_dir(dir.path())
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("cargo test must run");
    assert!(
        output.status.success(),
        "trait reply helpers must work with no runtime and with a current-thread runtime:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn jni_templates_drive_the_shared_wide_stack_runtime() {
    let entrypoints = [
        (
            "jni/entrypoint_run",
            include_str!("../src/backends/jni/templates/entrypoint_run.rs.jinja"),
        ),
        (
            "jni/entrypoint_finalize",
            include_str!("../src/backends/jni/templates/entrypoint_finalize.rs.jinja"),
        ),
    ];

    for (name, source) in entrypoints {
        assert!(
            source.contains("super::alef_block_on(super::runtime(), "),
            "{name}: the entrypoint must drive the shared runtime, got:\n{source}"
        );
        assert!(
            !source.contains(MULTI_THREAD_BUILDER),
            "{name}: the entrypoint must not build a runtime per call, got:\n{source}"
        );
    }

    let helper = include_str!("../src/backends/jni/templates/runtime_helpers.rs.jinja");
    assert_template_widens_worker_stack("jni/runtime_helpers", helper);
    assert_stack_size_is_a_named_constant("jni/runtime_helpers", helper);
}

#[test]
fn swift_service_wrapper_template_builds_its_runtime_with_an_explicit_worker_stack() {
    let source = include_str!("../src/backends/swift/templates/rust_service_app_wrapper.rs.jinja");
    assert_template_widens_worker_stack("swift/rust_service_app_wrapper", source);
    assert_stack_size_is_a_named_constant("swift/rust_service_app_wrapper", source);
}

#[test]
fn ffi_shared_runtime_template_builds_its_runtime_with_an_explicit_worker_stack() {
    let source = include_str!("../src/backends/ffi/templates/ffi_tokio_runtime.jinja");
    assert_template_widens_worker_stack("ffi/ffi_tokio_runtime", source);
    assert_stack_size_is_a_named_constant("ffi/ffi_tokio_runtime", source);
}

/// The Swift backend's process-wide runtime is embedded from a Rust string constant rather than
/// a template file, and every swift-bridge async wrapper drives it — so an undersized worker
/// stack there is reachable from the entire Swift surface.
#[test]
fn swift_process_wide_runtime_is_built_with_an_explicit_worker_stack() {
    let source = include_str!("../src/backends/swift/gen_rust_crate/shims.rs");
    let definition_start = source
        .find("ALEF_TOKIO_RUNTIME_DEFINITION")
        .expect("swift shims must still define the process-wide runtime snippet");
    let definition = &source[definition_start..];

    assert!(
        definition.contains(MULTI_THREAD_BUILDER),
        "swift process-wide runtime must use the multi-thread builder"
    );
    assert!(
        definition.contains(STACK_SIZE_SETTER),
        "swift process-wide runtime must set an explicit worker stack size"
    );
    assert!(
        definition.contains(EXPECTED_STACK_SIZE_LITERAL),
        "swift process-wide runtime must use the project-wide 16 MiB worker stack"
    );
}

const THREAD_BUILDER: &str = "std::thread::Builder::new()";
const CURRENT_THREAD_BUILDER: &str = "tokio::runtime::Builder::new_current_thread()";
const BARE_THREAD_SPAWN: &str = "std::thread::spawn(";

/// The Dart trait bridge originally spawned a 32 MiB OS thread per callback and built a
/// current-thread runtime to hold it. It now drives the process-wide `alef_dart_runtime()`, so the
/// stack guarantee lives in that helper; assert both the delegation and the helper's stack. ~keep
#[test]
fn dart_trait_bridge_template_delegates_to_the_shared_runtime() {
    let name = "dart/rust_trait_method_block_on";
    let source = include_str!("../src/backends/dart/templates/rust_trait_method_block_on.jinja");

    assert!(
        source.contains("alef_dart_block_on("),
        "{name}: the callback must drive the shared Dart runtime, got:\n{source}"
    );
    assert!(
        !source.contains(CURRENT_THREAD_BUILDER) && !source.contains(MULTI_THREAD_BUILDER),
        "{name}: the template must not build a runtime per callback, got:\n{source}"
    );
    assert!(
        !source.contains(THREAD_BUILDER) && !source.contains(BARE_THREAD_SPAWN),
        "{name}: the per-callback OS thread is gone; a new one must come with its own stack \
         budget, got:\n{source}"
    );

    let helper = concat!(
        include_str!("../src/backends/dart/templates/dart_runtime.rs.jinja"),
        include_str!("../src/backends/dart/templates/dart_runtime_helper.rs.jinja"),
    );
    assert_template_widens_worker_stack("dart/dart_runtime_helper", helper);
    assert_stack_size_is_a_named_constant("dart/dart_runtime_helper", helper);
}

/// The PHP extension's shared `WORKER_RUNTIME` is where every PHP async body ultimately runs,
/// so it carries the stack guarantee for the whole PHP surface.
#[test]
fn php_shared_worker_runtime_is_built_with_an_explicit_worker_stack() {
    let source = include_str!("../src/backends/php/templates/php_runtime.rs.jinja");
    assert!(
        source.contains(MULTI_THREAD_BUILDER),
        "PHP shared worker runtime must use the multi-thread builder"
    );
    assert!(
        source.contains(STACK_SIZE_SETTER),
        "PHP shared worker runtime must set an explicit worker stack size"
    );
    assert!(
        source.contains(EXPECTED_STACK_SIZE_LITERAL),
        "PHP shared worker runtime must use the project-wide 16 MiB worker stack"
    );
    assert!(
        !source.contains(BANNED_CONSTRUCTOR),
        "PHP shared worker runtime must not use tokio's default (undersized) worker stack"
    );
}
