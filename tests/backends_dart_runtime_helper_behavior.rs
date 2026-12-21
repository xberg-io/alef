//! Compile and execute the generated Dart runtime wait helper against a minimal
//! in-test Tokio stub.
//!
//! This is a behavior check rather than a substring check: it exercises the
//! no-runtime, current-thread and multi-thread branches, verifies that the
//! nested-runtime waits actually move the future to a different (widened) thread,
//! records that `block_in_place` is used only for the multi-thread flavor, checks
//! the process-wide runtime's stack-size argument, and touches a multi-megabyte
//! stack frame in the scoped wait thread so a regression back to Rust's default
//! 2 MiB stack fails.

use std::process::Command;

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::{TraitBridgeConfig, new_config::NewAlefConfig};
use alef::core::ir::{ApiSurface, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

const TOKIO_STUB: &str = r#"
mod tokio {
    pub mod runtime {
        use std::cell::Cell;
        use std::future::Future;
        use std::pin::pin;
        use std::sync::Arc;
        use std::sync::atomic::AtomicUsize;
        use std::task::{Context, Poll, Wake, Waker};

        pub static BLOCK_IN_PLACE_CALLS: AtomicUsize = AtomicUsize::new(0);

        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum RuntimeFlavor {
            MultiThread,
            CurrentThread,
        }

        thread_local! {
            static FLAVOR: Cell<Option<RuntimeFlavor>> = const { Cell::new(None) };
        }

        pub fn enter_flavor(flavor: RuntimeFlavor) {
            FLAVOR.with(|cell| cell.set(Some(flavor)));
        }

        pub fn leave_flavor() {
            FLAVOR.with(|cell| cell.set(None));
        }

        pub struct Runtime {
            pub stack_size: usize,
        }

        impl Runtime {
            pub fn block_on<F: Future>(&self, future: F) -> F::Output {
                struct NoopWaker;
                impl Wake for NoopWaker {
                    fn wake(self: Arc<Self>) {}
                }
                let waker = Waker::from(Arc::new(NoopWaker));
                let mut cx = Context::from_waker(&waker);
                let mut future = pin!(future);
                loop {
                    match future.as_mut().poll(&mut cx) {
                        Poll::Ready(value) => return value,
                        Poll::Pending => std::thread::yield_now(),
                    }
                }
            }
        }

        pub struct Builder {
            stack_size: usize,
        }

        impl Builder {
            pub fn new_multi_thread() -> Self {
                Self { stack_size: 0 }
            }

            pub fn enable_all(self) -> Self {
                self
            }

            pub fn thread_stack_size(mut self, size: usize) -> Self {
                self.stack_size = size;
                self
            }

            pub fn build(self) -> Result<Runtime, &'static str> {
                Ok(Runtime { stack_size: self.stack_size })
            }
        }

        #[derive(Clone, Copy)]
        pub struct Handle {
            flavor: RuntimeFlavor,
        }

        impl Handle {
            pub fn try_current() -> Result<Self, &'static str> {
                FLAVOR.with(|cell| {
                    cell.get()
                        .map(|flavor| Self { flavor })
                        .ok_or("not in a runtime")
                })
            }

            pub fn runtime_flavor(&self) -> RuntimeFlavor {
                self.flavor
            }
        }
    }

    pub mod task {
        use std::sync::atomic::Ordering;

        pub fn block_in_place<F, R>(f: F) -> R
        where
            F: FnOnce() -> R,
        {
            super::runtime::BLOCK_IN_PLACE_CALLS.fetch_add(1, Ordering::SeqCst);
            f()
        }
    }
}
"#;

const PROBE: &str = r#"
fn main() {
    let runtime = alef_dart_runtime();
    assert_eq!(runtime.stack_size, 16 * 1024 * 1024, "shared runtime stack size");

    // No runtime: direct block_on on the calling thread.
    let main_thread = std::thread::current().id();
    let no_runtime_thread = alef_dart_block_on(async { std::thread::current().id() });
    assert_eq!(no_runtime_thread, main_thread, "no-runtime wait must stay on the caller thread");
    assert_eq!(tokio::runtime::BLOCK_IN_PLACE_CALLS.load(std::sync::atomic::Ordering::SeqCst), 0);

    // Current-thread runtime: cannot block_in_place; must use a widened scoped thread.
    tokio::runtime::enter_flavor(tokio::runtime::RuntimeFlavor::CurrentThread);
    let current_thread = alef_dart_block_on(async {
        let mut frame = [0u8; 3 * 1024 * 1024];
        frame[0] = 7;
        std::hint::black_box(&frame);
        std::thread::current().id()
    });
    tokio::runtime::leave_flavor();
    assert_ne!(current_thread, main_thread, "current-thread wait must move to a scoped thread");
    assert_eq!(tokio::runtime::BLOCK_IN_PLACE_CALLS.load(std::sync::atomic::Ordering::SeqCst), 0);

    // Multi-thread runtime: frees the worker with block_in_place, then also runs the
    // future on the widened scoped thread instead of the host worker's own stack.
    tokio::runtime::enter_flavor(tokio::runtime::RuntimeFlavor::MultiThread);
    let multi_thread = alef_dart_block_on(async {
        let mut frame = [0u8; 3 * 1024 * 1024];
        frame[0] = 9;
        std::hint::black_box(&frame);
        std::thread::current().id()
    });
    tokio::runtime::leave_flavor();
    assert_ne!(multi_thread, main_thread, "multi-thread wait must run on the widened scoped thread");
    assert_eq!(tokio::runtime::BLOCK_IN_PLACE_CALLS.load(std::sync::atomic::Ordering::SeqCst), 1);

    // Representative generated FRB return types satisfy the helper's Send bounds.
    let text: String = alef_dart_block_on(async { String::from("ok") });
    assert_eq!(text, "ok");
    let bytes: Vec<u8> = alef_dart_block_on(async { vec![1, 2] });
    assert_eq!(bytes, vec![1, 2]);
    let optional: Option<i64> = alef_dart_block_on(async { Some(7) });
    assert_eq!(optional, Some(7));
    let map: std::collections::HashMap<String, String> = alef_dart_block_on(async { std::collections::HashMap::new() });
    assert!(map.is_empty());

    println!("dart_runtime_helper_branches_ok");
}
"#;

fn method(name: &str) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params: vec![ParamDef {
            name: "value".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        return_type: TypeRef::Primitive(PrimitiveType::Bool),
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    }
}

fn generated_lib() -> String {
    let trait_def = TypeDef {
        name: "Validator".to_string(),
        rust_path: "demo_crate::Validator".to_string(),
        methods: vec![method("validate")],
        is_trait: true,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        ..Default::default()
    };
    let toml = r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let mut config = cfg.resolve().expect("test config must resolve").remove(0);
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        trait_name: "Validator".to_string(),
        ..Default::default()
    }]);
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    files
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("packages/dart/rust/src/lib.rs"))
        .expect("generated lib.rs")
        .content
}

#[test]
fn dart_runtime_helper_executes_all_runtime_flavors_on_widened_threads() {
    let lib = generated_lib();
    let helper = ["dart_runtime", "dart_runtime_helper"]
        .map(|name| {
            std::fs::read_to_string(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join(format!("src/backends/dart/templates/{name}.rs.jinja")),
            )
            .expect("runtime template")
        })
        .concat();
    assert!(
        lib.contains("fn alef_dart_wait_on_widened_stack<F, T>")
            && lib.contains(".stack_size(DART_RUNTIME_STACK_SIZE_BYTES)"),
        "generated lib.rs must embed the widened wait helper"
    );
    let source = format!("{helper}\n{TOKIO_STUB}\n{PROBE}");
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("probe.rs");
    let binary = dir.path().join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&probe, source).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024"])
        .arg(&probe)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("rustc must be available to run the runtime-helper probe");
    assert!(
        compile.status.success(),
        "runtime helper probe failed to compile:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&binary).output().expect("run runtime helper probe");
    assert!(
        run.status.success(),
        "runtime helper probe failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout)
            .matches("dart_runtime_helper_branches_ok")
            .count(),
        1
    );
}
