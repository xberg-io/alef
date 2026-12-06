use std::process::Command;

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

fn generate_magnus_lib(api: &ApiSurface, extra_config: &str) -> String {
    let config_toml = format!(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "sample-core"
sources = ["src/lib.rs"]
{extra_config}
"#
    );
    let config: NewAlefConfig = toml::from_str(&config_toml).expect("test config must parse");
    MagnusBackend
        .generate_bindings(api, &config.resolve().expect("config must resolve").remove(0))
        .expect("magnus binding generation must succeed")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("magnus backend must emit lib.rs")
        .content
}

fn extract_items_by_name(source: &str, wanted_fns: &[&str]) -> String {
    let parsed = syn::parse_file(source).expect("generated Magnus lib.rs must parse");
    let mut out = String::new();
    for item in parsed.items {
        let keep = match &item {
            syn::Item::Macro(item_macro) => item_macro
                .mac
                .path
                .segments
                .last()
                .is_some_and(|seg| seg.ident == "thread_local"),
            syn::Item::Struct(item_struct) => item_struct.ident == "AlefMagnusAsyncRuntimeGuard",
            syn::Item::Impl(item_impl) => quote::quote!(#item_impl)
                .to_string()
                .contains("AlefMagnusAsyncRuntimeGuard"),
            syn::Item::Fn(item_fn) => {
                let name = item_fn.sig.ident.to_string();
                matches!(
                    name.as_str(),
                    "alef_magnus_enter_async_runtime"
                        | "alef_magnus_is_detached_ruby_thread"
                        | "alef_magnus_run_without_gvl"
                        | "alef_magnus_run_with_gvl"
                ) || wanted_fns.contains(&name.as_str())
            }
            _ => false,
        };
        if keep {
            out.push_str(&quote::quote!(#item).to_string());
            out.push('\n');
        }
    }
    out
}

#[test]
fn zero_arg_string_and_extern_c_wrappers_compile_cleanly_under_clippy_deny_warnings() {
    let api = ApiSurface {
        crate_name: "sample_core".to_string(),
        functions: vec![
            FunctionDef {
                name: "greeting".to_string(),
                rust_path: "sample_core::greeting".to_string(),
                return_type: TypeRef::String,
                ..Default::default()
            },
            FunctionDef {
                name: "abi_code".to_string(),
                rust_path: "sample_core::abi_code".to_string(),
                return_type: TypeRef::Primitive(PrimitiveType::I32),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let generated = generate_magnus_lib(&api, "");
    let extracted = extract_items_by_name(&generated, &["greeting", "abi_code"]);
    assert!(
        extracted.contains("fn greeting") && extracted.contains("fn abi_code"),
        "expected both generated wrapper functions:\n{extracted}"
    );

    let dir = tempfile::tempdir().expect("tempdir must succeed");
    std::fs::create_dir_all(dir.path().join("src")).expect("src dir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "magnus_zero_arg_clippy_fixture"
version = "0.1.0"
edition = "2024"
"#,
    )
    .expect("Cargo.toml");

    let lib_rs = format!(
        r#"
mod magnus {{
    pub struct Ruby;
    impl Ruby {{
        /// # Safety
        /// Test stub matching Magnus's signature.
        pub unsafe fn get_unchecked() -> Self {{
            Self
        }}
    }}
}}

mod rb_sys {{
    use std::ffi::c_void;

    /// # Safety
    /// Test stub invoking `func(data)` synchronously on the current OS thread.
    pub unsafe fn rb_thread_call_without_gvl(
        func: Option<extern "C" fn(*mut c_void) -> *mut c_void>,
        data: *mut c_void,
        _ubf: Option<extern "C" fn(*mut c_void)>,
        _data2: *mut c_void,
    ) -> *mut c_void {{
        func.expect("callback")(data)
    }}

    /// # Safety
    /// Test stub invoking `func(data)` synchronously on the current OS thread.
    pub unsafe fn rb_thread_call_with_gvl(
        func: Option<extern "C" fn(*mut c_void) -> *mut c_void>,
        data: *mut c_void,
    ) -> *mut c_void {{
        func.expect("callback")(data)
    }}
}}

mod sample_core {{
    pub fn greeting() -> String {{
        "hello".to_string()
    }}

    pub extern "C" fn abi_code() -> i32 {{
        42
    }}
}}

{extracted}

pub fn call_wrappers() -> (String, i32) {{
    (greeting(), abi_code())
}}

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn invokes_both_zero_arg_wrappers() {{
        assert_eq!(call_wrappers(), ("hello".to_string(), 42));
    }}
}}
"#
    );
    std::fs::write(dir.path().join("src/lib.rs"), lib_rs).expect("src/lib.rs");

    let clippy = Command::new("cargo")
        .args(["clippy", "--all-targets", "--", "-D", "warnings"])
        .current_dir(dir.path())
        .env("CARGO_INCREMENTAL", "0")
        .output()
        .expect("cargo clippy must run");
    assert!(
        clippy.status.success(),
        "generated zero-arg String + extern \"C\" wrappers must pass clippy -D warnings:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&clippy.stdout),
        String::from_utf8_lossy(&clippy.stderr),
    );

    let test = Command::new("cargo")
        .args(["test"])
        .current_dir(dir.path())
        .env("CARGO_INCREMENTAL", "0")
        .output()
        .expect("cargo test must run");
    assert!(
        test.status.success(),
        "compiled zero-arg wrappers must execute cleanly:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&test.stdout),
        String::from_utf8_lossy(&test.stderr),
    );
}

#[test]
fn detached_gvl_helper_routes_sync_callbacks_on_calling_thread_and_async_callbacks_off_thread() {
    let api = ApiSurface {
        crate_name: "sample_core".to_string(),
        types: vec![TypeDef {
            name: "CallbackHost".to_string(),
            rust_path: "sample_core::CallbackHost".to_string(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "invoke".to_string(),
                return_type: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![
            FunctionDef {
                name: "run_sync".to_string(),
                rust_path: "sample_core::run_sync".to_string(),
                params: vec![ParamDef {
                    name: "host".to_string(),
                    ty: TypeRef::Named("CallbackHost".to_string()),
                    ..Default::default()
                }],
                return_type: TypeRef::String,
                ..Default::default()
            },
            FunctionDef {
                name: "run_async".to_string(),
                rust_path: "sample_core::run_async".to_string(),
                params: vec![ParamDef {
                    name: "host".to_string(),
                    ty: TypeRef::Named("CallbackHost".to_string()),
                    ..Default::default()
                }],
                return_type: TypeRef::String,
                is_async: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let generated = generate_magnus_lib(
        &api,
        r#"
[[crates.trait_bridges]]
trait_name = "CallbackHost"
"#,
    );
    assert!(
        generated.contains("let _async_guard = alef_magnus_enter_async_runtime();"),
        "async free function must enter async runtime guard:\n{generated}"
    );
    assert!(
        generated.contains("Err(_) if alef_magnus_is_detached_ruby_thread() =>"),
        "sync trait bridge must check alef_magnus_is_detached_ruby_thread:\n{generated}"
    );

    let helper_code = extract_items_by_name(&generated, &[]);
    let dir = tempfile::tempdir().expect("tempdir must succeed");
    std::fs::create_dir_all(dir.path().join("src")).expect("src dir");
    std::fs::write(
        dir.path().join("Cargo.toml"),
        r#"[package]
name = "magnus_gvl_reentry_fixture"
version = "0.1.0"
edition = "2024"
"#,
    )
    .expect("Cargo.toml");

    let lib_rs = format!(
        r#"
use std::cell::Cell;
use std::sync::mpsc;
use std::thread;

mod magnus {{
    pub struct Ruby;
    impl Ruby {{
        /// # Safety
        /// Test stub matching Magnus's signature.
        pub unsafe fn get_unchecked() -> Self {{
            Self
        }}
    }}
}}

mod rb_sys {{
    use std::ffi::c_void;

    /// # Safety
    /// Test stub invoking `func(data)` synchronously on the current OS thread.
    pub unsafe fn rb_thread_call_without_gvl(
        func: Option<extern "C" fn(*mut c_void) -> *mut c_void>,
        data: *mut c_void,
        _ubf: Option<extern "C" fn(*mut c_void)>,
        _data2: *mut c_void,
    ) -> *mut c_void {{
        func.expect("callback")(data)
    }}

    /// # Safety
    /// Test stub invoking `func(data)` synchronously on the current OS thread.
    pub unsafe fn rb_thread_call_with_gvl(
        func: Option<extern "C" fn(*mut c_void) -> *mut c_void>,
        data: *mut c_void,
    ) -> *mut c_void {{
        func.expect("callback")(data)
    }}
}}

{helper_code}

thread_local! {{
    static IN_SINGLE_THREAD_BLOCK_ON: Cell<bool> = const {{ Cell::new(false) }};
}}

fn simulated_tokio_block_on<T>(f: impl FnOnce() -> T) -> T {{
    IN_SINGLE_THREAD_BLOCK_ON.with(|active| {{
        assert!(
            !active.replace(true),
            "Cannot start a runtime from within a runtime (nested Runtime::block_on)"
        );
    }});
    struct Reset;
    impl Drop for Reset {{
        fn drop(&mut self) {{
            IN_SINGLE_THREAD_BLOCK_ON.with(|active| active.set(false));
        }}
    }}
    let _reset = Reset;
    f()
}}

struct Dispatcher {{
    tx: mpsc::SyncSender<Box<dyn FnOnce() + Send + 'static>>,
}}

impl Dispatcher {{
    fn new() -> Self {{
        let (tx, rx) = mpsc::sync_channel::<Box<dyn FnOnce() + Send + 'static>>(8);
        thread::spawn(move || {{
            while let Ok(job) = rx.recv() {{
                job();
            }}
        }});
        Self {{ tx }}
    }}

    fn dispatch<T: Send + 'static>(&self, f: impl FnOnce() -> T + Send + 'static) -> T {{
        let (res_tx, res_rx) = mpsc::sync_channel(1);
        self.tx
            .send(Box::new(move || {{
                let _ = res_tx.send(f());
            }}))
            .expect("dispatcher alive");
        res_rx.recv().expect("dispatcher reply")
    }}
}}

fn invoke_sync_trait_bridge<T: Send + 'static>(
    dispatcher: &Dispatcher,
    callback: impl FnOnce() -> T + Send + 'static,
) -> T {{
    if alef_magnus_is_detached_ruby_thread() {{
        alef_magnus_run_with_gvl(|_ruby| callback())
    }} else {{
        dispatcher.dispatch(callback)
    }}
}}

#[cfg(test)]
mod tests {{
    use super::*;

    #[test]
    fn sync_core_control_runs_callback_on_calling_thread() {{
        let dispatcher = Dispatcher::new();
        let caller = thread::current().id();
        let callback_thread: thread::ThreadId = alef_magnus_run_without_gvl(move || {{
            invoke_sync_trait_bridge(&dispatcher, || thread::current().id())
        }});
        assert_eq!(
            callback_thread, caller,
            "sync core callback must re-acquire GVL on the calling Ruby thread"
        );
    }}

    #[test]
    fn async_core_to_sync_callback_to_async_binding_does_not_nest_block_on() {{
        let dispatcher = Dispatcher::new();
        let caller = thread::current().id();
        let (callback_thread, inner_result) = alef_magnus_run_without_gvl(move || {{
            let _async_guard = alef_magnus_enter_async_runtime();
            simulated_tokio_block_on(|| {{
                invoke_sync_trait_bridge(&dispatcher, || {{
                    let cb_thread = thread::current().id();
                    let inner = alef_magnus_run_without_gvl(|| {{
                        let _inner_guard = alef_magnus_enter_async_runtime();
                        simulated_tokio_block_on(|| "nested-async-ok")
                    }});
                    (cb_thread, inner)
                }})
            }})
        }});
        assert_ne!(
            callback_thread, caller,
            "callback inside an active async runtime must route through the dispatcher thread"
        );
        assert_eq!(inner_result, "nested-async-ok");
    }}
}}
"#
    );
    std::fs::write(dir.path().join("src/lib.rs"), lib_rs).expect("src/lib.rs");

    let test = Command::new("cargo")
        .args(["test"])
        .current_dir(dir.path())
        .env("CARGO_INCREMENTAL", "0")
        .output()
        .expect("cargo test must run");
    assert!(
        test.status.success(),
        "GVL re-entry regression harness must pass:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&test.stdout),
        String::from_utf8_lossy(&test.stderr),
    );
}
