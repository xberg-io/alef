//! Compile and execute the generated Dart trait-bridge delegate for a trait
//! combining a defaulted `&self` method with required `&mut self`, owned `self`
//! and static methods.
//!
//! The generator output is extracted into a standalone crate with a tiny core
//! trait and `DartFnFuture` stub and type-checked by `rustc`, so an uncompilable
//! `Trait::method(self.0, ...)` delegate fails here rather than only looking wrong
//! in a substring assertion.

use std::process::Command;

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::{TraitBridgeConfig, new_config::NewAlefConfig};
use alef::core::ir::{ApiSurface, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn method(name: &str, receiver: Option<ReceiverKind>, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params: vec![ParamDef {
            name: "value".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        return_type,
        receiver,
        ..Default::default()
    }
}

fn generated_lib() -> String {
    let mut render_result = method("render_result", Some(ReceiverKind::Ref), TypeRef::String);
    render_result.params[0].name = "result".to_string();
    let mut capabilities = method("capabilities", Some(ReceiverKind::Ref), TypeRef::String);
    capabilities.params.clear();
    capabilities.has_default_impl = true;
    let bump = method("bump", Some(ReceiverKind::RefMut), TypeRef::Unit);
    let mut consume = method("consume", Some(ReceiverKind::Owned), TypeRef::String);
    consume.params.clear();
    let mut version = method("version", None, TypeRef::String);
    version.is_static = true;
    version.params.clear();

    lib_for(vec![render_result, capabilities, bump, consume, version])
}

fn lib_for(methods: Vec<MethodDef>) -> String {
    let trait_def = TypeDef {
        name: "Renderer".to_string(),
        rust_path: "demo_crate::Renderer".to_string(),
        methods,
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
        trait_name: "Renderer".to_string(),
        ..Default::default()
    }]);
    DartBackend
        .generate_bindings(&api, &config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("packages/dart/rust/src/lib.rs"))
        .expect("generated lib.rs")
        .content
}

fn extract_brace_block(source: &str, marker: &str) -> String {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("marker `{marker}` not found in generated lib.rs"));
    let rest = &source[start..];
    let end = rest
        .find("\n}\n")
        .unwrap_or_else(|| panic!("closing brace for `{marker}` not found"))
        + 2;
    rest[..end].to_string()
}

fn extract_delegate_struct(lib: &str) -> String {
    let start = lib
        .find("struct RendererDartCallbacksDefaultCapabilities")
        .expect("default delegate struct missing");
    let rest = &lib[start..];
    let end = rest.find(";\n").expect("delegate struct terminator missing") + 2;
    rest[..end].to_string()
}

#[test]
fn generated_delegate_compiles_and_forwards_required_methods() {
    let lib = generated_lib();
    syn::parse_file(&lib).expect("generated lib.rs must be syntactically valid");
    assert!(
        !lib.contains("pub struct RendererDartCallbacks {"),
        "callback storage must stay private so FRB does not walk boxed DartFn fields:\n{lib}"
    );

    let callback_struct = format!(
        "#[derive(Clone)]\n{}",
        extract_brace_block(&lib, "struct RendererDartCallbacks {")
    );
    let wrapper_impl = extract_brace_block(&lib, "impl demo_crate::Renderer for RendererDartCallbacks {");
    let delegate_struct = extract_delegate_struct(&lib);
    let delegate_impl = extract_brace_block(
        &lib,
        "impl demo_crate::Renderer for RendererDartCallbacksDefaultCapabilities {",
    );
    // One-line forwards: repeating the callback bodies grows the output with the square of the
    // method count.
    for forward in [
        "demo_crate::Renderer::render_result(&self.0, result)",
        "demo_crate::Renderer::bump(&mut self.0, value)",
        "demo_crate::Renderer::consume(self.0)",
    ] {
        assert!(delegate_impl.contains(forward), "missing `{forward}`:\n{delegate_impl}");
    }
    assert!(!delegate_impl.contains("alef_dart_block_on"), "{delegate_impl}");

    let source = format!(
        r#"
macro_rules! __alef_warn {{
    ($($tt:tt)*) => {{ let _ = stringify!($($tt)*); }};
}}

fn alef_dart_block_on<F: std::future::Future>(future: F) -> F::Output {{
    use std::{{future::Future, pin::pin, sync::Arc, task::{{Context, Poll, Wake, Waker}}}};
    struct Noop;
    impl Wake for Noop {{ fn wake(self: Arc<Self>) {{}} }}
    let waker = Waker::from(Arc::new(Noop));
    let mut cx = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {{
        match future.as_mut().poll(&mut cx) {{
            Poll::Ready(value) => return value,
            Poll::Pending => std::thread::yield_now(),
        }}
    }}
}}

pub type DartFnFuture<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'static>>;

mod demo_crate {{
    pub type Result<T> = std::result::Result<T, String>;
    pub trait Renderer: 'static {{
        fn render_result(&self, result: String) -> String;
        fn bump(&mut self, delta: String);
        fn consume(self) -> String;
        fn version() -> String where Self: Sized;
        fn capabilities(&self) -> String {{
            self.render_result("default".to_string())
        }}
    }}
}}

{callback_struct}

{wrapper_impl}

{delegate_struct}

{delegate_impl}

fn main() {{
    use demo_crate::Renderer;
    use std::sync::{{atomic::{{AtomicUsize, Ordering}}, Arc}};
    let counter = Arc::new(AtomicUsize::new(0));
    let callbacks = RendererDartCallbacks {{
        render_result: std::sync::Arc::new(|result: String| -> DartFnFuture<String> {{
            Box::pin(async move {{ format!("rendered:{{result}}") }})
        }}),
        bump: std::sync::Arc::new({{
            let counter = counter.clone();
            move |delta: String| -> DartFnFuture<()> {{
                let counter = counter.clone();
                Box::pin(async move {{
                    counter.fetch_add(delta.len(), Ordering::SeqCst);
                }})
            }}
        }}),
        consume: std::sync::Arc::new({{
            let counter = counter.clone();
            move || -> DartFnFuture<String> {{
                let counter = counter.clone();
                Box::pin(async move {{
                    counter.fetch_add(100, Ordering::SeqCst);
                    "consumed".to_string()
                }})
            }}
        }}),
        capabilities: None,
    }};

    assert_eq!(
        <RendererDartCallbacks as demo_crate::Renderer>::capabilities(&callbacks),
        "rendered:default"
    );
    let mut delegate = RendererDartCallbacksDefaultCapabilities(callbacks.clone());
    delegate.bump("abc".to_string());
    assert_eq!(counter.load(Ordering::SeqCst), 3);
    let delegate = RendererDartCallbacksDefaultCapabilities(callbacks.clone());
    assert_eq!(delegate.consume(), "consumed");
    assert_eq!(counter.load(Ordering::SeqCst), 103);

    let overridden = RendererDartCallbacks {{
        render_result: std::sync::Arc::new(|result: String| -> DartFnFuture<String> {{
            Box::pin(async move {{ result }})
        }}),
        bump: std::sync::Arc::new(|_: String| -> DartFnFuture<()> {{ Box::pin(async {{}}) }}),
        consume: std::sync::Arc::new(|| -> DartFnFuture<String> {{ Box::pin(async {{ "unused".to_string() }}) }}),
        capabilities: Some(std::sync::Arc::new(|| -> DartFnFuture<String> {{
            Box::pin(async {{ "override".to_string() }})
        }})),
    }};
    assert_eq!(
        <RendererDartCallbacks as demo_crate::Renderer>::capabilities(&overridden),
        "override"
    );
    println!("delegate_compile_ok");
}}
"#
    );
    compile_and_run(&source);
}

/// Type-check and run an extracted probe crate; it must print `delegate_compile_ok` once.
fn compile_and_run(source: &str) {
    let dir = tempfile::tempdir().unwrap();
    let probe = dir.path().join("probe.rs");
    let binary = dir.path().join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&probe, source.replace("tracing::warn!", "__alef_warn!")).unwrap();
    let compile = Command::new("rustc")
        .args(["--edition=2024"])
        .arg(&probe)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("rustc must be available for the delegate compile probe");
    assert!(
        compile.status.success(),
        "generated delegate probe failed to compile:\n{}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = Command::new(&binary).output().expect("run delegate probe");
    assert!(
        run.status.success(),
        "generated delegate probe failed:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&run.stdout),
        String::from_utf8_lossy(&run.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&run.stdout)
            .matches("delegate_compile_ok")
            .count(),
        1
    );
}

#[test]
fn defaulted_mut_and_owned_receivers_are_bridged_and_fall_back_to_the_rust_default() {
    let mut visit_text = method("visit_text", Some(ReceiverKind::RefMut), TypeRef::String);
    visit_text.has_default_impl = true;
    let mut finish = method("finish", Some(ReceiverKind::Owned), TypeRef::String);
    finish.has_default_impl = true;
    finish.params.clear();
    let lib = lib_for(vec![visit_text, finish]);
    syn::parse_file(&lib).expect("generated lib.rs must be syntactically valid");

    let callback_struct = format!(
        "#[derive(Clone)]\n{}",
        extract_brace_block(&lib, "struct RendererDartCallbacks {")
    );
    for field in ["visit_text:", "finish:"] {
        assert!(
            callback_struct.contains(field),
            "`{field}` was dropped:\n{callback_struct}"
        );
    }
    let mut blocks = vec![
        callback_struct,
        extract_brace_block(&lib, "impl demo_crate::Renderer for RendererDartCallbacks {"),
    ];
    for name in ["VisitText", "Finish"] {
        let delegate = format!("RendererDartCallbacksDefault{name}");
        let declaration = lib
            .find(&format!("struct {delegate}"))
            .expect("default delegate struct missing");
        // Include the attributes above the struct: a `Debug` supertrait needs its derive.
        let start = lib[..declaration].rfind("\n\n").expect("delegate preamble") + 2;
        let end = lib[declaration..].find(";\n").expect("delegate struct terminator") + declaration + 1;
        blocks.push(lib[start..end].to_string());
        blocks.push(extract_brace_block(
            &lib,
            &format!("impl demo_crate::Renderer for {delegate} {{"),
        ));
    }
    let generated = blocks.join("\n\n");

    let source = format!(
        r#"
macro_rules! __alef_warn {{
    ($($tt:tt)*) => {{ let _ = stringify!($($tt)*); }};
}}

fn alef_dart_block_on<F: std::future::Future>(future: F) -> F::Output {{
    use std::{{pin::pin, task::{{Context, Poll, Waker}}}};
    let mut cx = Context::from_waker(Waker::noop());
    let mut future = pin!(future);
    loop {{
        if let Poll::Ready(value) = future.as_mut().poll(&mut cx) {{
            return value;
        }}
    }}
}}

pub type DartFnFuture<T> = std::pin::Pin<Box<dyn std::future::Future<Output = T> + Send + 'static>>;

mod demo_crate {{
    pub trait Renderer: std::fmt::Debug + 'static {{
        fn visit_text(&mut self, value: String) -> String {{
            format!("rust-default:{{value}}")
        }}
        fn finish(self) -> String
        where
            Self: Sized,
        {{
            "rust-finish".to_string()
        }}
    }}
}}

impl std::fmt::Debug for RendererDartCallbacks {{
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {{
        f.write_str("RendererDartCallbacks")
    }}
}}

{generated}

fn main() {{
    use demo_crate::Renderer;
    let mut omitted = RendererDartCallbacks {{ visit_text: None, finish: None }};
    assert_eq!(omitted.visit_text("a".to_string()), "rust-default:a");
    assert_eq!(omitted.finish(), "rust-finish");

    let mut given = RendererDartCallbacks {{
        visit_text: Some(std::sync::Arc::new(|value: String| -> DartFnFuture<String> {{
            Box::pin(async move {{ format!("host:{{value}}") }})
        }})),
        finish: Some(std::sync::Arc::new(|| -> DartFnFuture<String> {{ Box::pin(async {{ "host-finish".to_string() }}) }})),
    }};
    assert_eq!(given.visit_text("b".to_string()), "host:b");
    assert_eq!(given.finish(), "host-finish");
    println!("delegate_compile_ok");
}}
"#
    );
    compile_and_run(&source);
}
