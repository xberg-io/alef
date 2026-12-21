//! A handle with `&mut self` methods is an `Arc<std::sync::Mutex<_>>` in the Node and wasm
//! bindings. Its async calls must go through the lock, and must neither require a `Send` future
//! (Node) nor lock twice on one thread (wasm).

use alef::backends::dart::DartBackend;
use alef::backends::magnus::MagnusBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn config() -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["dart", "node", "wasm"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[[crates.adapters]]
name = "count_stream"
pattern = "streaming"
core_path = "count_stream"
owner_type = "Counter"
item_type = "Chunk"
[[crates.adapters.params]]
name = "limit"
type = "u32"
"#,
    )
    .expect("valid config");
    cfg.resolve().expect("resolves").remove(0)
}

fn method(name: &str, receiver: ReceiverKind) -> MethodDef {
    MethodDef {
        name: name.to_owned(),
        return_type: TypeRef::String,
        is_async: true,
        receiver: Some(receiver),
        error_type: Some("Error".to_owned()),
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let counter = TypeDef {
        name: "Counter".to_owned(),
        rust_path: "test_lib::Counter".to_owned(),
        is_opaque: true,
        methods: vec![
            method("add", ReceiverKind::RefMut),
            method("current", ReceiverKind::Ref),
            // A stream's signature is not bindable as written, so the adapter supplies the body.
            MethodDef {
                sanitized: true,
                ..method("count_stream", ReceiverKind::Ref)
            },
        ],
        ..Default::default()
    };
    let read = FunctionDef {
        name: "read_counter".to_owned(),
        rust_path: "test_lib::read_counter".to_owned(),
        params: vec![ParamDef {
            name: "counter".to_owned(),
            ty: TypeRef::Named("Counter".to_owned()),
            is_ref: true,
            ..Default::default()
        }],
        return_type: TypeRef::String,
        is_async: true,
        error_type: Some("Error".to_owned()),
        ..Default::default()
    };
    ApiSurface {
        crate_name: "test-lib".to_owned(),
        version: "0.1.0".to_owned(),
        types: vec![counter],
        functions: vec![read],
        ..Default::default()
    }
}

fn generated(backend: &dyn Backend, file: &str) -> String {
    let files = backend.generate_bindings(&api(), &config()).expect("generates");
    let found = files.iter().find(|f| f.path.ends_with(file));
    found
        .unwrap_or_else(|| panic!("no {file}"))
        .content
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

const GUARD: &str = "lock().unwrap_or_else(std::sync::PoisonError::into_inner)";

#[test]
fn node_drives_locked_calls_off_the_send_runtime() {
    let lib = generated(&NapiBackend, "lib.rs");

    assert!(lib.contains("fn alef_init_async_runtime()"), "{lib}");
    assert!(
        lib.contains("async fn alef_run_local<F, Fut>(mut handles: Vec<usize>, make: F)"),
        "{lib}"
    );
    for call in [".add().await })", ".current().await })", ".count_stream("] {
        assert!(lib.contains(&format!("inner.{GUARD}{call}")), "{call}: {lib}");
    }
    assert!(lib.contains("let counter_inner = counter.inner.clone();"), "{lib}");
    assert!(
        lib.contains(&format!("read_counter(&counter_inner.{GUARD}).await")),
        "{lib}"
    );
}

#[test]
fn wasm_queues_overlapping_calls_on_one_handle() {
    let lib = generated(&WasmBackend, "lib.rs");

    assert!(lib.contains("async fn alef_wasm_turn<T>"), "{lib}");
    // `add`, `current` and `count_stream`.
    assert_eq!(lib.matches("alef_wasm_turn(&self.inner).await;").count(), 3, "{lib}");
    assert!(lib.contains("alef_wasm_turn(&counter.inner).await;"), "{lib}");
    assert!(lib.contains(&format!("read_counter(&counter.inner.{GUARD})")), "{lib}");
    assert!(lib.contains(&format!("self.inner.{GUARD}.count_stream(")), "{lib}");
}

#[test]
fn wasm_declares_the_crates_it_names_and_widens_the_linear_stack() {
    let manifest = generated(&WasmBackend, "Cargo.toml");
    let build_script = generated(&WasmBackend, "build.rs");

    assert!(manifest.contains("futures = \"0.3\""), "{manifest}");
    assert!(
        build_script.contains("-zstack-size={STACK_SIZE_BYTES}"),
        "{build_script}"
    );
}

#[test]
fn synchronous_methods_of_an_awaited_handle_throw_instead_of_waiting() {
    let mut api = api();
    api.types[0].methods.push(MethodDef {
        is_async: false,
        ..method("peek", ReceiverKind::Ref)
    });
    let generate = |backend: &dyn Backend| {
        let files = backend.generate_bindings(&api, &config()).expect("generates");
        let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).expect("lib.rs");
        lib.content.split_whitespace().collect::<Vec<_>>().join(" ")
    };

    assert!(generate(&NapiBackend).contains("alef_lock_now(&self.inner)?.peek()"));
    assert!(generate(&WasmBackend).contains("alef_wasm_lock(&self.inner)?.peek()"));
}

#[test]
fn calls_naming_two_handles_lock_each_distinct_one_once() {
    let mut api = api();
    let counter = api.functions[0].params[0].clone();
    api.functions[0].params = ["left", "right"]
        .map(|name| ParamDef {
            name: name.to_owned(),
            ..counter.clone()
        })
        .to_vec();
    let generate = |backend: &dyn Backend| {
        let files = backend.generate_bindings(&api, &config()).expect("generates");
        let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).expect("lib.rs");
        lib.content.split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let locks = "let left_guards = alef_lock_distinct(left_handles);";

    let node = generate(&NapiBackend);
    assert!(node.contains("alef_run_local(vec![alef_handle_key(&left_inner), alef_handle_key(&right_inner)]"));
    assert!(node.contains(locks), "{node}");
    let wasm = generate(&WasmBackend);
    assert!(wasm.contains("alef_wasm_turns(vec![alef_wasm_key(&left.inner), alef_wasm_key(&right.inner)]).await;"));
    assert!(wasm.contains(locks), "{wasm}");
}

/// flutter_rust_bridge's default handler has 2 MiB threads; declaring the handler replaces it.
#[test]
fn dart_runs_async_exports_and_streams_on_one_widened_runtime() {
    let lib = generated(&DartBackend, "src/lib.rs");

    assert!(lib.contains("static ref FLUTTER_RUST_BRIDGE_HANDLER"), "{lib}");
    assert!(lib.contains("alef_dart_runtime().spawn(future)"), "{lib}");
    assert!(lib.contains("let _rt = alef_dart_runtime();"), "{lib}");
    assert_eq!(lib.matches("new_multi_thread()").count(), 1, "{lib}");
}

fn ruby_config() -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ruby"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
"#,
    )
    .expect("valid config");
    cfg.resolve().expect("resolves").remove(0)
}

#[test]
fn ruby_busy_check_needs_an_async_instance_method() {
    let mut api = api();
    api.functions.clear();
    api.types[0].methods = vec![
        MethodDef {
            is_async: false,
            ..method("bump", ReceiverKind::RefMut)
        },
        MethodDef {
            is_static: true,
            receiver: None,
            ..method("open", ReceiverKind::Ref)
        },
    ];
    let files = MagnusBackend
        .generate_bindings(&api, &ruby_config())
        .expect("generates");
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).expect("lib.rs");

    assert!(!lib.content.contains("alef_magnus_lock_now"), "{}", lib.content);
    assert!(!lib.content.contains("alef_magnus_busy"), "{}", lib.content);
}

#[test]
fn node_async_variant_of_a_synchronous_method_waits_for_the_lock() {
    let mut api = api();
    api.types[0].methods.push(MethodDef {
        is_async: false,
        params: vec![ParamDef {
            name: "value".to_owned(),
            ty: TypeRef::Primitive(alef::core::ir::PrimitiveType::U64),
            ..Default::default()
        }],
        ..method("set_limit", ReceiverKind::RefMut)
    });
    let files = NapiBackend.generate_bindings(&api, &config()).expect("generates");
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).expect("lib.rs");
    let lib = lib.content.split_whitespace().collect::<Vec<_>>().join(" ");
    let (sync, variant) = lib.split_once("fn set_limit_async").expect("async variant");

    assert!(sync.contains("alef_lock_now"), "{lib}");
    assert!(
        !variant.split("#[napi").next().unwrap().contains("alef_lock_now"),
        "{lib}"
    );
}

#[test]
fn lock_locals_do_not_shadow_parameters() {
    let mut api = api();
    let counter = api.functions[0].params[0].clone();
    api.functions[0].params = vec![
        ParamDef {
            name: "a".to_owned(),
            ..counter.clone()
        },
        ParamDef {
            name: "b".to_owned(),
            ..counter.clone()
        },
        ParamDef {
            name: "a_handles".to_owned(),
            ty: TypeRef::Primitive(alef::core::ir::PrimitiveType::U32),
            is_ref: false,
            ..Default::default()
        },
        ParamDef {
            name: "a_guards".to_owned(),
            ty: TypeRef::Primitive(alef::core::ir::PrimitiveType::U32),
            is_ref: false,
            ..Default::default()
        },
        ParamDef {
            name: "_turns".to_owned(),
            ty: TypeRef::Primitive(alef::core::ir::PrimitiveType::U32),
            is_ref: false,
            ..Default::default()
        },
    ];
    for backend in [&NapiBackend as &dyn Backend, &WasmBackend] {
        let files = backend.generate_bindings(&api, &config()).expect("generates");
        let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).expect("lib.rs");
        let lib = lib.content.split_whitespace().collect::<Vec<_>>().join(" ");
        for local in ["let a_handles =", "let a_guards ="] {
            assert!(!lib.contains(local), "{local} shadows a parameter: {lib}");
        }
    }
    let files = WasmBackend.generate_bindings(&api, &config()).expect("generates");
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).expect("lib.rs");
    let lib = lib.content.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(lib.contains("let _turns_ = alef_wasm_turns("), "{lib}");
    assert!(!lib.contains("let _turns = alef_wasm_turns("), "{lib}");
}
