//! What the Python, Ruby and PHP backends emit around async calls: the runtime they use, where an
//! opaque owner's lock is taken and where errors are converted.

use alef::backends::magnus::MagnusBackend;
use alef::backends::php::PhpBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, MethodDef, ReceiverKind, TypeDef, TypeRef};

fn config() -> ResolvedCrateConfig {
    let source = r#"
[workspace]
languages = ["python", "ruby", "php"]
[[crates]]
name = "sample-core"
sources = []

[[crates.adapters]]
name = "events"
pattern = "streaming"
core_path = "events"
owner_type = "Client"
item_type = "Event"
error_type = "SampleError"
request_type = "sample_core::Query"

[[crates.adapters.params]]
name = "query"
type = "Query"
"#;
    toml::from_str::<NewAlefConfig>(source)
        .expect("config")
        .resolve()
        .expect("resolved")
        .remove(0)
}

fn async_method(name: &str, error_type: Option<&str>) -> MethodDef {
    MethodDef {
        name: name.into(),
        is_async: true,
        receiver: Some(ReceiverKind::RefMut),
        return_type: TypeRef::String,
        error_type: error_type.map(Into::into),
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    ApiSurface {
        crate_name: "sample-core".into(),
        types: vec![TypeDef {
            name: "Client".into(),
            rust_path: "sample_core::Client".into(),
            is_opaque: true,
            methods: vec![
                async_method("refresh", None),
                async_method("try_refresh", Some("SampleError")),
                async_method("events", Some("SampleError")),
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn native_source(backend: &dyn Backend) -> String {
    let files = backend.generate_bindings(&api(), &config()).expect("bindings");
    files
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("native source")
        .content
}

#[test]
fn python_default_runtime_widens_worker_stacks_and_refuses_a_forked_child() {
    let source = native_source(&Pyo3Backend);
    assert!(source.contains("alef_default_runtime::configure();"), "{source}");
    assert!(
        source.contains("thread_stack_size(WORKER_STACK_SIZE_BYTES)"),
        "{source}"
    );
    assert!(
        source.contains("crate::alef_default_runtime::future_into_py("),
        "{source}"
    );
    assert!(source.contains("after fork"), "{source}");
}

#[test]
fn python_streams_lock_their_owner_and_surface_a_panicked_producer() {
    let source = native_source(&Pyo3Backend);
    assert!(source.contains("let opened = inner.lock().await.events("), "{source}");
    assert!(source.contains("if e.is_panic()"), "{source}");
}

#[test]
fn ruby_async_methods_lock_inside_the_detached_closure_and_wrap_infallible_results() {
    let source = native_source(&MagnusBackend);
    let start = source.find("fn refresh_async(").expect("async method");
    let body = &source[start..start + source[start..].find("fn try_refresh_async(").expect("next method")];
    let detached = body.find("alef_magnus_block_on(move ||").expect("detached call");
    let locked = body.find("alef_magnus_hold(&inner)").expect("lock");
    assert!(
        detached < locked,
        "the lock must not be taken with the GVL held: {body}"
    );
    assert!(body.contains("Ok(result)"), "{body}");
    assert!(
        source.contains("inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).events("),
        "{source}"
    );
}

#[test]
fn php_converts_errors_on_the_php_stack_and_locks_stream_owners() {
    let source = native_source(&PhpBackend);
    assert!(
        source.contains(".block_on(async { self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).try_refresh().await })?\n"),
        "building a PHP exception on the future's stack fails: {source}"
    );
    assert!(
        source.contains("self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).events("),
        "{source}"
    );
}
