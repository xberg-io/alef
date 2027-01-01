use std::process::Command;

use alef::backends::magnus::MagnusBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::{ApiSurface, FunctionDef, MethodDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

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

fn extract_items_by_name(source: &str, wanted_fns: &[&str], wanted_type_substrings: &[&str]) -> String {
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
            syn::Item::Const(item_const) => item_const.ident == "MAGNUS_RUNTIME_STACK_SIZE_BYTES",
            syn::Item::Type(item_type) => {
                let name = item_type.ident.to_string();
                name == "AlefMagnusReliefStarter" || wanted_type_substrings.iter().any(|needle| name.contains(needle))
            }
            syn::Item::Struct(item_struct) => {
                let name = item_struct.ident.to_string();
                name == "AlefMagnusAsyncRuntimeGuard"
                    || name == "AlefMagnusDispatchedGuard"
                    || name == "AlefMagnusRelief"
                    || wanted_type_substrings.iter().any(|needle| name.contains(needle))
            }
            syn::Item::Impl(item_impl) => {
                let tokens = quote::quote!(#item_impl).to_string();
                tokens.contains("AlefMagnusAsyncRuntimeGuard")
                    || tokens.contains("Drop for AlefMagnusDispatchedGuard")
                    || tokens.contains("Drop for AlefMagnusRelief")
                    || wanted_type_substrings.iter().any(|needle| tokens.contains(needle))
            }
            syn::Item::Fn(item_fn) => {
                let name = item_fn.sig.ident.to_string();
                matches!(
                    name.as_str(),
                    "alef_magnus_enter_async_runtime"
                        | "alef_magnus_is_detached_ruby_thread"
                        | "alef_magnus_run_without_gvl"
                        | "alef_magnus_enter_dispatched_callback"
                        | "alef_magnus_run_with_gvl"
                        | "alef_magnus_runtime"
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
    let extracted = extract_items_by_name(&generated, &["greeting", "abi_code"], &[]);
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
fn generated_bridge_and_wrappers_route_sync_callbacks_on_calling_thread_and_async_callbacks_off_thread() {
    let api = ApiSurface {
        crate_name: "sample_core".to_string(),
        types: vec![TypeDef {
            name: "CallbackHost".to_string(),
            rust_path: "sample_core::CallbackHost".to_string(),
            is_trait: true,
            methods: vec![MethodDef {
                name: "invoke".to_string(),
                return_type: TypeRef::String,
                receiver: Some(ReceiverKind::Ref),
                ..Default::default()
            }],
            ..Default::default()
        }],
        functions: vec![
            FunctionDef {
                name: "run_sync".to_string(),
                rust_path: "sample_core::run_sync".to_string(),
                return_type: TypeRef::String,
                ..Default::default()
            },
            FunctionDef {
                name: "run_async".to_string(),
                rust_path: "sample_core::run_async".to_string(),
                return_type: TypeRef::String,
                is_async: true,
                ..Default::default()
            },
            FunctionDef {
                name: "nested_async".to_string(),
                rust_path: "sample_core::nested_async".to_string(),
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
register_fn = "register_host"
"#,
    );
    let extracted = extract_items_by_name(
        &generated,
        &[
            "register_host",
            "run_sync",
            "run_async",
            "nested_async",
            "alef_magnus_block_on",
            "alef_magnus_relieve_dispatcher",
        ],
        &["CallbackHost"],
    );
    assert!(
        extracted.contains("fn register_host")
            && extracted.contains("fn run_sync")
            && extracted.contains("fn run_async")
            && extracted.contains("fn nested_async")
            && extracted.contains("impl sample_core :: CallbackHost for"),
        "expected generated registration, wrappers, and trait bridge:\n{extracted}"
    );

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
#![allow(dead_code, unused_imports, unused_variables)]

use std::sync::Arc;

use magnus::{{Error, Ruby}};
use magnus::value::InnerValue as _;

mod tracing {{
    macro_rules! warn_impl {{
        ($($tt:tt)*) => {{}};
    }}
    pub(crate) use warn_impl as warn;
}}

mod rb_sys {{
    use std::cell::Cell;
    use std::ffi::c_void;

    thread_local! {{
        static GVL_HELD: Cell<bool> = const {{ Cell::new(true) }};
    }}

    pub fn is_gvl_held() -> bool {{
        GVL_HELD.with(Cell::get)
    }}

    struct GvlGuard(bool);
    impl GvlGuard {{
        fn set(held: bool) -> Self {{
            let prev = GVL_HELD.with(|cell| cell.replace(held));
            Self(prev)
        }}
    }}
    impl Drop for GvlGuard {{
        fn drop(&mut self) {{
            GVL_HELD.with(|cell| cell.set(self.0));
        }}
    }}

    /// # Safety
    /// Test shim toggling the thread-local GVL flag around `func(data)`.
    pub unsafe fn rb_thread_call_without_gvl(
        func: Option<extern "C" fn(*mut c_void) -> *mut c_void>,
        data: *mut c_void,
        _ubf: Option<extern "C" fn(*mut c_void)>,
        _data2: *mut c_void,
    ) -> *mut c_void {{
        let _guard = GvlGuard::set(false);
        func.expect("callback")(data)
    }}

    /// # Safety
    /// Test shim toggling the thread-local GVL flag around `func(data)`.
    pub unsafe fn rb_thread_call_without_gvl2(
        func: Option<unsafe extern "C" fn(*mut c_void) -> *mut c_void>,
        data: *mut c_void,
        _ubf: Option<extern "C" fn(*mut c_void)>,
        _data2: *mut c_void,
    ) -> *mut c_void {{
        let _guard = GvlGuard::set(false);
        unsafe {{ func.expect("callback")(data) }}
    }}

    /// # Safety
    /// Test shim restoring the thread-local GVL flag around `func(data)`.
    pub unsafe fn rb_thread_call_with_gvl(
        func: Option<extern "C" fn(*mut c_void) -> *mut c_void>,
        data: *mut c_void,
    ) -> *mut c_void {{
        let _guard = GvlGuard::set(true);
        func.expect("callback")(data)
    }}
}}

mod magnus {{
    use std::fmt;
    use std::sync::{{Mutex, OnceLock}};

    #[derive(Debug)]
    pub struct Error(pub String);

    impl Error {{
        pub fn new(_exc: (), msg: impl Into<String>) -> Self {{
            Self(msg.into())
        }}
    }}

    impl fmt::Display for Error {{
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {{
            f.write_str(&self.0)
        }}
    }}

    pub struct Ruby;

    impl Ruby {{
        pub fn get() -> Result<Self, Error> {{
            if crate::rb_sys::is_gvl_held() {{
                Ok(Self)
            }} else {{
                Err(Error("GVL not held on current thread".to_string()))
            }}
        }}

        /// # Safety
        /// Test shim matching Magnus's signature.
        pub unsafe fn get_unchecked() -> Self {{
            Self
        }}

        pub fn exception_runtime_error(&self) -> () {{}}

        pub fn thread_create_from_fn<F>(&self, f: F) -> ThreadHandle
        where
            F: FnOnce(&Ruby) + Send + 'static,
        {{
            std::thread::spawn(move || {{
                let ruby = Ruby;
                f(&ruby);
            }});
            ThreadHandle
        }}

        pub fn thread_check_ints(&self) -> Result<(), Error> {{
            Ok(())
        }}
    }}

    pub struct ThreadHandle;

    pub trait Object {{
        fn ivar_set(&self, _name: &str, _val: Value) -> Result<(), Error>;
    }}

    impl Object for ThreadHandle {{
        fn ivar_set(&self, _name: &str, _val: Value) -> Result<(), Error> {{
            Ok(())
        }}
    }}

    type HostCallback = Box<dyn Fn() -> String + Send + Sync + 'static>;

    static CALLBACKS: OnceLock<Mutex<Vec<HostCallback>>> = OnceLock::new();
    static STRINGS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();

    #[derive(Copy, Clone)]
    pub enum Value {{
        Host(usize),
        Str(usize),
    }}

    impl Value {{
        pub fn from_host_callback(cb: impl Fn() -> String + Send + Sync + 'static) -> Self {{
            let mut callbacks = CALLBACKS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
            let idx = callbacks.len();
            callbacks.push(Box::new(cb));
            Self::Host(idx)
        }}

        pub fn respond_to(&self, method: &str, _include_all: bool) -> Result<bool, Error> {{
            Ok(matches!(self, Self::Host(_)) && method == "invoke")
        }}

        pub fn funcall<M, A, R>(&self, _method: M, _args: A) -> Result<R, Error>
        where
            R: From<Value>,
        {{
            assert!(
                crate::rb_sys::is_gvl_held(),
                "Ruby funcall must execute with the GVL held"
            );
            let Self::Host(idx) = *self else {{
                return Err(Error("not a host object".to_string()));
            }};
            let result = {{
                let callbacks = CALLBACKS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
                callbacks[idx]()
            }};
            let mut strings = STRINGS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
            let str_idx = strings.len();
            strings.push(result);
            Ok(R::from(Self::Str(str_idx)))
        }}
    }}

    pub trait TryConvert: Sized {{
        fn try_convert(val: Value) -> Result<Self, Error>;
    }}

    impl TryConvert for String {{
        fn try_convert(val: Value) -> Result<Self, Error> {{
            match val {{
                Value::Str(idx) => {{
                    let strings = STRINGS.get_or_init(|| Mutex::new(Vec::new())).lock().unwrap();
                    Ok(strings[idx].clone())
                }}
                Value::Host(_) => Err(Error("expected String value".to_string())),
            }}
        }}
    }}

    pub mod value {{
        use super::{{Ruby, Value}};

        #[derive(Copy, Clone)]
        pub struct Opaque<T>(T);

        impl<T> From<T> for Opaque<T> {{
            fn from(value: T) -> Self {{
                Self(value)
            }}
        }}

        pub trait InnerValue {{
            type Value;
            fn get_inner_with(&self, _ruby: &Ruby) -> Self::Value;
        }}

        impl InnerValue for Opaque<Value> {{
            type Value = Value;
            fn get_inner_with(&self, _ruby: &Ruby) -> Value {{
                self.0
            }}
        }}
    }}
}}

// The fixture has no dependencies; the real stack switch is covered by `scripting_async_runtime_test`.
mod stacker {{
    pub fn grow<R>(_size: usize, callback: impl FnOnce() -> R) -> R {{
        callback()
    }}
}}

mod tokio {{
    pub mod task {{
        pub fn block_in_place<R>(callback: impl FnOnce() -> R) -> R {{
            callback()
        }}
    }}

    pub mod runtime {{
        use std::cell::Cell;
        use std::future::Future;
        use std::pin::pin;
        use std::task::{{Context, Poll, Waker}};

        thread_local! {{
            static IN_SINGLE_THREAD_BLOCK_ON: Cell<bool> = const {{ Cell::new(false) }};
        }}

        #[derive(PartialEq)]
        pub enum RuntimeFlavor {{
            MultiThread,
        }}

        pub struct Handle;

        impl Handle {{
            pub fn try_current() -> Result<Self, ()> {{
                Err(())
            }}

            pub fn runtime_flavor(&self) -> RuntimeFlavor {{
                RuntimeFlavor::MultiThread
            }}
        }}

        pub struct Builder;

        impl Builder {{
            pub fn new_current_thread() -> Self {{
                Self
            }}

            pub fn new_multi_thread() -> Self {{
                Self
            }}

            pub fn enable_all(&mut self) -> &mut Self {{
                self
            }}

            pub fn thread_stack_size(&mut self, _size: usize) -> &mut Self {{
                self
            }}

            pub fn build(&mut self) -> Result<Runtime, std::io::Error> {{
                Ok(Runtime)
            }}
        }}

        pub struct Runtime;

        impl Runtime {{
            pub fn block_on<F: Future>(&self, future: F) -> F::Output {{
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
                let mut future = pin!(future);
                let mut cx = Context::from_waker(Waker::noop());
                match future.as_mut().poll(&mut cx) {{
                    Poll::Ready(output) => output,
                    Poll::Pending => panic!("test future must resolve immediately"),
                }}
            }}
        }}
    }}
}}

mod sample_core {{
    use std::sync::{{Arc, Mutex, OnceLock}};

    pub trait CallbackHost: Send + Sync {{
        fn invoke(&self) -> String;
    }}

    static HOST: OnceLock<Mutex<Option<Arc<dyn CallbackHost>>>> = OnceLock::new();

    pub mod plugins {{
        use super::{{Arc, CallbackHost, HOST, Mutex}};

        pub fn register_host(host: Arc<dyn CallbackHost>) -> Result<(), String> {{
            *HOST.get_or_init(|| Mutex::new(None)).lock().unwrap() = Some(host);
            Ok(())
        }}
    }}

    pub fn run_sync() -> String {{
        assert!(
            !crate::rb_sys::is_gvl_held(),
            "generated sync wrapper must release the GVL before calling core"
        );
        let host = HOST
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap()
            .clone()
            .expect("host registered");
        host.invoke()
    }}

    pub async fn run_async() -> String {{
        assert!(
            !crate::rb_sys::is_gvl_held(),
            "generated async wrapper must release the GVL before calling core"
        );
        let host = HOST
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap()
            .clone()
            .expect("host registered");
        host.invoke()
    }}

    pub async fn nested_async() -> String {{
        "nested-async-ok".to_string()
    }}
}}

{extracted}

#[cfg(test)]
mod tests {{
    use super::*;
    use std::sync::Mutex;
    use std::thread::{{self, ThreadId}};

    #[test]
    fn sync_core_control_and_async_reentry_both_route_through_generated_bridge() {{
        let caller = thread::current().id();
        let observed = Arc::new(Mutex::new(Vec::<(String, ThreadId)>::new()));

        let observed_sync = Arc::clone(&observed);
        let sync_host = magnus::Value::from_host_callback(move || {{
            observed_sync
                .lock()
                .unwrap()
                .push(("sync".to_string(), thread::current().id()));
            "sync-ok".to_string()
        }});
        register_host(sync_host, "sync-host".to_string()).expect("register sync host");
        assert_eq!(run_sync(), "sync-ok");

        let observed_async = Arc::clone(&observed);
        let async_host = magnus::Value::from_host_callback(move || {{
            observed_async
                .lock()
                .unwrap()
                .push(("async".to_string(), thread::current().id()));
            nested_async().expect("nested async binding must succeed on dispatcher thread")
        }});
        register_host(async_host, "async-host".to_string()).expect("register async host");
        let async_out = run_async().expect("generated async wrapper must succeed");
        assert_eq!(async_out, "nested-async-ok");

        let entries = observed.lock().unwrap();
        assert_eq!(entries.len(), 2);
        assert_eq!(
            entries[0].1, caller,
            "sync core callback must re-acquire GVL on the calling Ruby thread"
        );
        assert_ne!(
            entries[1].1, caller,
            "async core callback must route through the generated dispatcher thread"
        );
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
        "generated bridge & wrapper GVL re-entry harness must pass:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&test.stdout),
        String::from_utf8_lossy(&test.stderr),
    );
}
