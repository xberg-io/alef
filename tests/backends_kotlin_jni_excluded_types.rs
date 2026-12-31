//! The Kotlin JVM JNI bridge declares no native method the JNI crate does not export (#1450).

use alef::backends::jni::JniBackend;
use alef::backends::kotlin::KotlinBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{ApiSurface, FunctionDef, MethodDef, ReceiverKind, TypeDef, TypeRef};

fn client(name: &str) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        is_opaque: true,
        methods: vec![MethodDef {
            name: "ping".to_string(),
            return_type: TypeRef::String,
            receiver: Some(ReceiverKind::Ref),
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    }
}

#[test]
fn an_excluded_type_leaves_no_external_fun_behind() {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["kotlin", "ffi"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.ffi]
exclude_types = ["Hidden"]

[crates.kotlin]
package = "dev.sample_crate"
ffi_style = "jni"
"#,
    )
    .expect("config parses");
    let config = config.resolve().expect("config resolves").remove(0);
    let function = |name: &str, type_name: &str| FunctionDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        return_type: TypeRef::Named(type_name.to_string()),
        ..FunctionDef::default()
    };
    let api = ApiSurface {
        crate_name: "demo".to_string(),
        types: vec![client("Shown"), client("Hidden")],
        functions: vec![function("open_shown", "Shown"), function("open_hidden", "Hidden")],
        ..ApiSurface::default()
    };

    let kotlin: String = KotlinBackend
        .generate_bindings(&api, &config)
        .expect("kotlin")
        .into_iter()
        .map(|file| file.content)
        .collect();
    let jni: String = JniBackend
        .generate_bindings(&api, &config)
        .expect("jni")
        .into_iter()
        .map(|file| file.content)
        .collect();

    let externals: Vec<&str> = kotlin
        .split("external fun ")
        .skip(1)
        .filter_map(|rest| rest.split('(').next())
        .collect();
    assert!(externals.iter().any(|name| name.contains("Shown")), "{externals:?}");
    for name in externals {
        assert!(jni.contains(&format!("_{name}")), "`{name}` is not exported:\n{jni}");
        assert!(!name.contains("Hidden"), "`{name}` belongs to an excluded type");
    }
}
