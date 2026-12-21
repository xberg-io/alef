//! R may only be called from its own thread, and that thread has a small stack. Generated async
//! exports therefore drive their futures through `alef_r_block_on`, which leaves the R thread free
//! to serve the callbacks that `alef_r_call` hands back to it.

use alef::backends::extendr::ExtendrBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

fn config() -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["r"]
[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]
[[crates.trait_bridges]]
trait_name = "Processor"
super_trait = "Plugin"
registry_getter = "test_lib::get_registry"
register_fn = "register_processor"
"#,
    )
    .expect("valid config");
    cfg.resolve().expect("resolves").remove(0)
}

fn method(name: &str, return_type: TypeRef, is_async: bool) -> MethodDef {
    MethodDef {
        name: name.to_owned(),
        return_type,
        is_async,
        receiver: Some(ReceiverKind::Ref),
        error_type: Some("Error".to_owned()),
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let counter = TypeDef {
        name: "Counter".to_owned(),
        rust_path: "test_lib::Counter".to_owned(),
        is_opaque: true,
        methods: vec![method("current", TypeRef::Primitive(PrimitiveType::U64), true)],
        ..Default::default()
    };
    let processor = TypeDef {
        name: "Processor".to_owned(),
        rust_path: "test_lib::Processor".to_owned(),
        is_trait: true,
        methods: vec![
            method("process", TypeRef::String, true),
            method("describe", TypeRef::String, false),
        ],
        ..Default::default()
    };
    let echo = FunctionDef {
        name: "echo".to_owned(),
        rust_path: "test_lib::echo".to_owned(),
        params: vec![ParamDef {
            name: "text".to_owned(),
            ty: TypeRef::String,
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
        types: vec![counter, processor],
        functions: vec![echo],
        ..Default::default()
    }
}

fn library() -> String {
    let files = ExtendrBackend.generate_bindings(&api(), &config()).expect("generates");
    let found = files.iter().find(|f| f.path.ends_with("lib.rs"));
    found
        .expect("lib.rs")
        .content
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn async_exports_run_off_the_r_thread_on_one_widened_runtime() {
    let lib = library();

    assert!(lib.contains("fn alef_r_block_on<F, Fut>(make: F)"), "{lib}");
    assert!(lib.contains("thread_stack_size(R_RUNTIME_STACK_SIZE_BYTES)"), "{lib}");
    assert_eq!(lib.matches("new_multi_thread()").count(), 1, "{lib}");
    assert!(!lib.contains("Runtime::new()"), "{lib}");
    for call in ["test_lib::echo(", "inner.current().await"] {
        assert!(lib.contains(call), "{call}: {lib}");
    }
    assert_eq!(lib.matches("alef_r_block_on(move || async move {").count(), 2, "{lib}");
    assert!(
        lib.contains("let inner = self.inner.clone(); let result = alef_r_block_on"),
        "{lib}"
    );
    // R has no unsigned 64-bit integer, so the async return is cast like the sync one.
    assert!(lib.contains("result as f64"), "{lib}");
}

#[test]
fn host_callbacks_run_on_the_r_thread() {
    let lib = library();

    // `process` and `describe`.
    assert!(lib.matches("crate::alef_r_call(move || {").count() >= 2, "{lib}");
    assert!(lib.contains("crate::alef_r_remember_thread();"), "{lib}");
    assert!(!lib.contains("spawn_blocking(move || { let r_obj"), "{lib}");
    assert!(!lib.contains("SendRobj"), "{lib}");
}
