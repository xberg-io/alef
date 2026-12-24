use crate::backends::java::JavaBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn config() -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi", "java"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.java]
package = "dev.example"
"#,
    )
    .expect("configuration");
    raw.resolve().expect("resolved configuration").remove(0)
}

fn text_param() -> ParamDef {
    ParamDef {
        name: "text".to_string(),
        ty: TypeRef::String,
        ..ParamDef::default()
    }
}

fn api(is_async: bool) -> ApiSurface {
    ApiSurface {
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Client".to_string(),
            rust_path: "my_lib::Client".to_string(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "fetch".to_string(),
                params: vec![text_param()],
                return_type: TypeRef::String,
                is_async,
                error_type: Some("MyError".to_string()),
                receiver: Some(ReceiverKind::Ref),
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        }],
        functions: vec![FunctionDef {
            name: "download".to_string(),
            rust_path: "my_lib::download".to_string(),
            params: vec![text_param()],
            return_type: TypeRef::String,
            is_async,
            error_type: Some("MyError".to_string()),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    }
}

/// Every generated source, bindings and facade, with whitespace removed so that line wrapping
/// cannot split a match.
fn generate(api: &ApiSurface) -> String {
    let config = config();
    let mut files = JavaBackend.generate_bindings(api, &config).expect("Java bindings");
    files.extend(JavaBackend.generate_public_api(api, &config).expect("Java facade"));
    files
        .iter()
        .map(|file| file.content.as_str())
        .collect::<String>()
        .split_whitespace()
        .collect()
}

#[test]
fn should_add_a_token_overload_beside_each_async_call() {
    let code = generate(&api(true));

    assert_eq!(
        code.matches("finalStringtext,finalNativeCancellationTokencancellationToken)")
            .count(),
        3,
        "the method, the FFI-class function and the facade:\n{code}"
    );
    for handle in [
        "NativeLib.ML_CLIENT_FETCH_CANCELLABLE.invoke(",
        "NativeLib.ML_DOWNLOAD_CANCELLABLE.invoke(",
    ] {
        let call = code.find(handle).unwrap_or_else(|| panic!("{handle}:\n{code}"));
        let arguments = &code[call..call + code[call..].find(';').expect("statement end")];
        assert!(arguments.ends_with(",cancellationToken.handle())"), "{arguments}");
    }
    for symbol in [
        "ml_client_fetch_cancellable",
        "ml_download_cancellable",
        "ml_cancel_token_new",
        "ml_cancel_token_cancel",
        "ml_cancel_token_free",
    ] {
        assert!(code.contains(&format!("LIB.find(\"{symbol}\")")), "{symbol}:\n{code}");
    }
    assert!(
        code.contains("publicfinalclassNativeCancellationTokenimplementsAutoCloseable"),
        "{code}"
    );
}

#[test]
fn should_keep_the_length_companion_on_the_primary_arguments() {
    let code = generate(&api(true));

    let calls: Vec<&str> = code.split("NativeLib.ML_DOWNLOAD_LEN.invoke(").skip(1).collect();
    assert_eq!(calls.len(), 2, "{code}");
    for call in calls {
        let arguments = &call[..call.find(';').expect("statement end")];
        assert!(!arguments.contains("cancellationToken"), "{arguments}");
    }
}

#[test]
fn should_emit_nothing_for_a_blocking_call() {
    let code = generate(&api(false));

    assert!(!code.contains("NativeCancellationToken"), "{code}");
    assert!(!code.contains("_cancellable"), "{code}");
    assert!(!code.contains("cancel_token"), "{code}");
}
