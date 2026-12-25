use super::with_token_parameter;
use crate::backends::csharp::CsharpBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};

fn config() -> ResolvedCrateConfig {
    let raw: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi", "csharp"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.csharp]
namespace = "MyLib"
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

fn generate(api: &ApiSurface) -> String {
    CsharpBackend
        .generate_bindings(api, &config())
        .expect("C# bindings")
        .iter()
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn should_add_a_token_overload_beside_each_async_call() {
    let code = generate(&api(true));

    assert_eq!(
        code.matches("global::System.Threading.CancellationToken cancellationToken)")
            .count(),
        2,
        "one overload for the method and one for the function:\n{code}"
    );
    for symbol in ["ml_client_fetch_cancellable", "ml_download_cancellable"] {
        assert!(
            code.contains(&format!("EntryPoint = \"{symbol}\"")),
            "{symbol}:\n{code}"
        );
    }
    for native in [
        "NativeMethods.ClientFetchCancellable(",
        "NativeMethods.DownloadCancellable(",
    ] {
        let call = code.find(native).unwrap_or_else(|| panic!("{native}:\n{code}"));
        let rest = &code[call..];
        let arguments = &rest[..rest.find(");").expect("call end")];
        assert!(arguments.trim_end().ends_with("cancelScope.Token"), "{arguments}");
        assert!(
            rest[arguments.len()..]
                .trim_start_matches(");")
                .trim_start()
                .starts_with("cancelScope.ThrowIfCancelled();"),
            "the cancel check must run before the result is judged:\n{rest}"
        );
    }
    assert!(
        code.contains("internal sealed class NativeCancelScope : IDisposable"),
        "{code}"
    );
    assert!(code.contains("EntryPoint = \"ml_cancel_token_new\""), "{code}");
}

#[test]
fn should_keep_the_signature_without_a_token() {
    let code = generate(&api(true));

    assert!(code.contains("FetchAsync(string text)"), "{code}");
    assert!(code.contains("DownloadAsync(string text)"), "{code}");
}

#[test]
fn should_emit_nothing_for_a_blocking_call() {
    let code = generate(&api(false));

    assert!(!code.contains("CancellationToken"), "{code}");
    assert!(!code.contains("NativeCancelScope"), "{code}");
    assert!(!code.contains("cancel_token"), "{code}");
}

#[test]
fn should_keep_optional_parameters_nullable_beside_the_token() {
    let mut surface = api(true);
    let limit = ParamDef {
        name: "limit".to_string(),
        ty: TypeRef::Primitive(PrimitiveType::U32),
        optional: true,
        ..ParamDef::default()
    };
    surface.functions[0].params.push(limit.clone());
    surface.types[0].methods[0].params.push(limit);

    let code = generate(&surface);

    assert_eq!(
        code.matches("uint? limit, global::System.Threading.CancellationToken cancellationToken)")
            .count(),
        2,
        "{code}"
    );
}

#[test]
fn the_token_parameter_goes_last() {
    assert_eq!(
        with_token_parameter("static extern int F();\n"),
        "static extern int F(\n        ulong cancelToken\n    );\n"
    );
    assert_eq!(
        with_token_parameter("static extern int F(\n        out UIntPtr outCap\n    );\n"),
        "static extern int F(\n        out UIntPtr outCap,\n        ulong cancelToken\n    );\n"
    );
}

#[test]
fn should_release_constructor_parameter_handles_however_the_call_ends() {
    let mut surface = api(true);
    surface.types[0].methods.push(MethodDef {
        name: "new".to_string(),
        params: vec![ParamDef {
            name: "seeds".to_string(),
            ty: TypeRef::Vec(Box::new(TypeRef::String)),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("Client".to_string()),
        is_async: true,
        is_static: true,
        error_type: Some("MyError".to_string()),
        ..MethodDef::default()
    });

    let code = generate(&surface);

    let constructors: Vec<&str> = code
        .split("public Client(")
        .skip(1)
        .map(|rest| rest.split("\n    }\n").next().expect("constructor body"))
        .collect();
    assert_eq!(constructors.len(), 2, "{code}");
    for body in constructors {
        assert!(body.contains("finally\n"), "{body}");
    }
}
