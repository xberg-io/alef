use alef::backends::kotlin::KotlinBackend;
use alef::backends::kotlin_android::KotlinAndroidBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
use regex::Regex;

fn config(extra: &str) -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["kotlin_android", "kotlin", "java", "ffi"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.demo"

[crates.kotlin]
ffi_style = "jni"

[crates.kotlin_android]
package = "dev.demo.android"
namespace = "dev.demo.android"
artifact_id = "demo-android"
group_id = "dev.demo"

[[crates.adapters]]
name = "events"
pattern = "streaming"
core_path = "events"
owner_type = "Client"
item_type = "AuthConfig"
error_type = "DemoError"
request_type = "demo::PlainConfig"

[[crates.adapters.params]]
name = "req"
type = "PlainConfig"
{extra}
"#
    ))
    .expect("valid config");
    config.resolve().expect("resolved config").remove(0)
}

fn method(name: &str, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.into(),
        receiver: Some(ReceiverKind::Ref),
        return_type,
        error_type: Some("DemoError".into()),
        ..Default::default()
    }
}

fn record(name: &str, field: FieldDef, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("demo::{name}"),
        fields: vec![field],
        methods,
        has_serde: true,
        is_clone: true,
        is_return_type: true,
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let auth = || TypeRef::Named("AuthConfig".into());
    let list = |ty| TypeRef::Vec(Box::new(ty));
    let field = |name: &str, sensitive| FieldDef {
        name: name.into(),
        ty: TypeRef::String,
        sensitive,
        ..Default::default()
    };
    let function = |name: &str, return_type, is_async| FunctionDef {
        name: name.into(),
        rust_path: format!("demo::{name}"),
        return_type,
        is_async,
        error_type: Some("DemoError".into()),
        ..Default::default()
    };
    let render = MethodDef {
        params: vec![ParamDef {
            name: "auth".into(),
            ty: auth(),
            ..Default::default()
        }],
        ..method("render", TypeRef::String)
    };
    ApiSurface {
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            record("AuthConfig", field("token", true), vec![method("rotated", auth())]),
            record("PlainConfig", field("name", false), vec![]),
            TypeDef {
                name: "Client".into(),
                rust_path: "demo::Client".into(),
                is_opaque: true,
                methods: vec![method("auth", auth()), method("all_auth", list(auth()))],
                ..Default::default()
            },
            TypeDef {
                name: "Renderer".into(),
                rust_path: "demo::Renderer".into(),
                methods: vec![render],
                is_opaque: true,
                is_trait: true,
                ..Default::default()
            },
        ],
        functions: vec![
            function("load", auth(), false),
            function("load_all", list(auth()), false),
            function("fetch", auth(), true),
            function("fetch_all", list(auth()), true),
            function("plain", TypeRef::Named("PlainConfig".into()), false),
        ],
        ..Default::default()
    }
}

/// Every line of the generated Kotlin that reads JSON into a type which holds a secret.
fn secret_decodes(backend: &dyn Backend) -> Vec<String> {
    let config = config(
        r#"
[[crates.trait_bridges]]
trait_name = "Renderer"
register_fn = "register_renderer"
"#,
    );
    let decode = Regex::new(r"\b(readValue|convertValue|readTree)\b").expect("decode regex");
    backend
        .generate_bindings(&api(), &config)
        .expect("generate Kotlin")
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "kt"))
        .filter(|file| !file.path.components().any(|part| part.as_os_str() == "test"))
        .flat_map(|file| {
            file.content
                .lines()
                .filter(|line| decode.is_match(line))
                .filter(|line| line.contains("AuthConfig") || line.contains("argsJson") || line.contains("chunkJson"))
                .map(|line| format!("{}: {}", file.path.display(), line.trim()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn assert_redacted(backend: &dyn Backend, at_least: usize) {
    let decodes = secret_decodes(backend);
    assert!(
        decodes.len() >= at_least,
        "only {} secret decodes:\n{}",
        decodes.len(),
        decodes.join("\n")
    );
    let quoting: Vec<&String> = decodes
        .iter()
        .filter(|line| !line.contains("details omitted: they can quote a secret"))
        .collect();
    assert!(quoting.is_empty(), "{quoting:#?}");
}

#[test]
fn kotlin_jni_client_decodes_omit_the_parser_message_for_secret_bearing_types() {
    assert_redacted(&KotlinBackend, 3);
}

#[test]
fn kotlin_android_decodes_omit_the_parser_message_for_secret_bearing_types() {
    assert_redacted(&KotlinAndroidBackend, 8);
}
