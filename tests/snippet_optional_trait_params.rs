//! A documentation snippet that implements a trait declares an optional scalar parameter as the
//! binding does (#1277): optional for a host behind the C vtable.

use alef::core::config::NewAlefConfig;
use alef::core::config::e2e::SnippetConfig;
use alef::core::ir::{MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};
use alef::e2e::fixture::Fixture;

/// The trait as extraction records `fn process(&self, page: Option<u32>)`.
fn ocr_backend() -> TypeDef {
    TypeDef {
        name: "OcrBackend".to_string(),
        rust_path: "sample::OcrBackend".to_string(),
        is_trait: true,
        methods: vec![MethodDef {
            name: "process".to_string(),
            params: vec![ParamDef {
                name: "page".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                optional: true,
                ..Default::default()
            }],
            return_type: TypeRef::String,
            receiver: Some(ReceiverKind::Ref),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn snippet(language: &str) -> String {
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "OcrBackend"
super_trait = "Plugin"
register_fn = "register_ocr_backend"

[crates.java]
package = "dev.sample"
group_id = "dev.sample"

[crates.e2e.call]
function = "register_ocr_backend"
module = "sample"
returns_void = true
[[crates.e2e.call.args]]
name = "backend"
field = "input.backend"
type = "test_backend"
trait = "OcrBackend"
"#
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "register_backend", "description": "Register a backend",
        "input": {"backend": {"type": "test-backend"}},
        "docs": {"topic": "plugins", "stem": "register"}
    }))
    .expect("fixture parses");
    let snippets = SnippetConfig {
        output: "snippets".into(),
        ..SnippetConfig::default()
    };
    let files = alef::e2e::snippets::generate_snippets(
        &[fixture],
        &[language.to_string()],
        &e2e,
        &snippets,
        &resolved,
        &[ocr_backend()],
        &[],
        &[],
    )
    .expect("snippets generate");
    files.into_iter().map(|file| file.content).collect()
}

#[test]
fn a_snippet_stub_takes_the_optional_parameter_the_binding_passes() {
    for (language, declared) in [
        ("java", "Integer page"),
        ("go", "page *uint32"),
        ("csharp", "uint? page"),
    ] {
        let content = snippet(language);
        assert!(content.contains(declared), "{language}: {content}");
    }
}
