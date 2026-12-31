//! A trait bridge's configured `register_fn` names the FFI export; host packages derive their own
//! registry names from the trait. Every package must bind the one and call the other.

use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, TypeDef};

fn generate(backend: &dyn Backend) -> String {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi", "java", "csharp"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"

[[crates.trait_bridges]]
trait_name = "OcrBackend"
super_trait = "Plugin"
register_fn = "install_backend"
unregister_fn = "drop_backend"
"#,
    )
    .expect("config");
    let config = config.resolve().expect("resolves").remove(0);
    let api = ApiSurface {
        crate_name: "sample".to_string(),
        types: vec![TypeDef {
            name: "OcrBackend".to_string(),
            rust_path: "sample::OcrBackend".to_string(),
            is_trait: true,
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };
    let bindings = backend.generate_bindings(&api, &config).expect("bindings");
    bindings
        .into_iter()
        .chain(backend.generate_public_api(&api, &config).expect("public API"))
        .map(|file| file.content)
        .collect()
}

#[test]
fn java_facade_calls_the_bridge_method_and_binds_the_configured_symbol() {
    let java = generate(&alef::backends::java::JavaBackend);
    assert!(java.contains("sample_install_backend"), "{java}");
    assert!(java.contains("OcrBackendBridge.registerOcrBackend("), "{java}");
    assert!(java.contains("OcrBackendBridge.unregisterOcrBackend("), "{java}");
    assert!(!java.contains("OcrBackendBridge.installBackend("), "{java}");
    assert!(!java.contains("OcrBackendBridge.dropBackend("), "{java}");
}

#[test]
fn csharp_binds_the_configured_register_symbol() {
    let csharp = generate(&alef::backends::csharp::CsharpBackend);
    assert!(csharp.contains("\"sample_install_backend\""), "{csharp}");
    assert!(!csharp.contains("\"sample_register_ocr_backend\""), "{csharp}");
}
