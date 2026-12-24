//! A dataclass the library hands back declares a required Rust field as required.
//!
//! A struct-typed field has no literal default, so `options.py` wrote `Msg | None = None` for it.
//! That is what a caller building an input needs, but the same class annotates return values,
//! where the field always holds a `Msg`: `reply.message.content` failed pyright and mypy. ~keep

use crate::core::backend::Backend;
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

fn config(extra: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "_test_lib"

[crates.python.stubs]
output = "packages/python/test_lib"
{extra}
"#
    ))
    .expect("fixture alef.toml parses");
    cfg.resolve().expect("fixture alef.toml resolves").remove(0)
}

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn named(name: &str) -> TypeRef {
    TypeRef::Named(name.to_string())
}

fn record(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        has_default: true,
        has_serde: true,
        fields,
        ..Default::default()
    }
}

/// `Client::chat(Request) -> Reply`, where `Reply` reaches `Choice` only through a `Vec`.
fn surface() -> ApiSurface {
    let mut hidden = field("secret", named("Msg"));
    hidden.sensitive = true;
    let client = TypeDef {
        name: "Client".to_string(),
        rust_path: "test_lib::Client".to_string(),
        is_opaque: true,
        methods: vec![MethodDef {
            name: "chat".to_string(),
            is_async: true,
            params: vec![ParamDef {
                name: "request".to_string(),
                ty: named("Request"),
                ..Default::default()
            }],
            return_type: named("Reply"),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        }],
        ..Default::default()
    };
    let reply = record(
        "Reply",
        vec![
            field("message", named("Msg")),
            field("choices", TypeRef::Vec(Box::new(named("Choice")))),
            field("elapsed", TypeRef::Duration),
            hidden,
        ],
    );
    ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            client,
            reply,
            record("Choice", vec![field("message", named("Msg"))]),
            record("Msg", vec![field("content", TypeRef::String)]),
            record("Request", vec![field("prompt", named("Msg"))]),
            record("Chunk", vec![field("delta", named("Msg"))]),
            record(
                "Usage",
                vec![
                    field("total", TypeRef::Primitive(PrimitiveType::U32)),
                    field("last", named("Msg")),
                ],
            ),
        ],
        functions: vec![FunctionDef {
            name: "usage".to_string(),
            rust_path: "test_lib::usage".to_string(),
            return_type: TypeRef::Optional(Box::new(named("Usage"))),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn options_py(config: &ResolvedCrateConfig) -> String {
    crate::backends::pyo3::Pyo3Backend
        .generate_public_api(&surface(), config)
        .expect("public API generation succeeds")
        .into_iter()
        .find(|file| file.path.ends_with("options.py"))
        .expect("options.py is generated")
        .content
}

fn class_body<'a>(options_py: &'a str, name: &str) -> &'a str {
    let start = options_py
        .find(&format!("class {name}:"))
        .unwrap_or_else(|| panic!("class {name} is generated:\n{options_py}"));
    let rest = &options_py[start..];
    &rest[..rest.find("\n@dataclass").unwrap_or(rest.len())]
}

#[test]
fn returned_dataclasses_declare_required_struct_fields_without_none() {
    let options_py = options_py(&config(""));

    for (class, declaration) in [
        ("Reply", "    message: Msg = _OMITTED\n"),
        ("Reply", "    secret: Msg = field(default=_OMITTED, repr=False)\n"),
        ("Choice", "    message: Msg = _OMITTED\n"),
        ("Usage", "    last: Msg = _OMITTED\n"),
    ] {
        assert!(
            class_body(&options_py, class).contains(declaration),
            "{class} must declare `{declaration}`:\n{options_py}"
        );
    }
    assert!(
        options_py.contains("_OMITTED: Any = None\n"),
        "the default must be defined, and be None at run time:\n{options_py}"
    );
}

/// The native getter of a `Duration` on a `Default` type is `int | None`, so the dataclass is too.
#[test]
fn returned_dataclasses_keep_a_duration_as_optional_as_the_native_getter() {
    let options_py = options_py(&config(""));

    assert!(
        class_body(&options_py, "Reply").contains("    elapsed: int | None = None\n"),
        "{options_py}"
    );
}

#[test]
fn input_only_dataclasses_still_accept_none() {
    let options_py = options_py(&config(""));

    for (class, declaration) in [
        ("Request", "    prompt: Msg | None = None\n"),
        ("Chunk", "    delta: Msg | None = None\n"),
    ] {
        assert!(class_body(&options_py, class).contains(declaration), "{options_py}");
    }
}

#[test]
fn a_streaming_adapter_item_is_a_returned_dataclass() {
    let options_py = options_py(&config(
        r#"
[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "test_lib::Client::chat_stream"
owner_type = "Client"
item_type = "Chunk"
"#,
    ));

    assert!(
        class_body(&options_py, "Chunk").contains("    delta: Msg = _OMITTED\n"),
        "{options_py}"
    );
}
