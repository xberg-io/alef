//! A `from_json` of a type that holds a secret must not quote its input back
//! (xberg-io/crawlberg#835).

use super::PhpBackend;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};

const QUOTING: &str = ".map_err(|e| PhpException::from_message(e.to_string()))";

fn struct_def(name: &str, field: FieldDef) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        fields: vec![field],
        has_default: true,
        has_serde: true,
        ..Default::default()
    }
}

fn field(name: &str, ty: TypeRef, sensitive: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        sensitive,
        ..Default::default()
    }
}

/// A tagged enum, which also makes the binding crate require serde and so emit every `from_json`.
fn auth_enum() -> EnumDef {
    EnumDef {
        name: "AuthConfig".to_string(),
        rust_path: "test_lib::AuthConfig".to_string(),
        variants: vec![EnumVariant {
            name: "Bearer".to_string(),
            fields: vec![field("token", TypeRef::String, true)],
            ..Default::default()
        }],
        serde_tag: Some("type".to_string()),
        has_serde: true,
        ..Default::default()
    }
}

/// The source of `from_json` in the `impl` block of `type_name`.
fn from_json_of<'a>(lib_rs: &'a str, type_name: &str) -> &'a str {
    let start = lib_rs
        .find(&format!("impl {type_name} {{"))
        .unwrap_or_else(|| panic!("no impl for {type_name}:\n{lib_rs}"));
    let body = &lib_rs[start..];
    let tail = &body[body.find("pub fn from_json").expect("from_json is generated")..];
    let end = tail.find("\n    }").expect("from_json body ends");
    &tail[..end]
}

#[test]
fn from_json_omits_the_parser_message_for_a_type_that_reaches_a_secret() {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            struct_def(
                "BrowserConfig",
                field("endpoint_headers", TypeRef::Vec(Box::new(TypeRef::String)), true),
            ),
            struct_def(
                "CrawlConfig",
                field(
                    "browser",
                    TypeRef::Optional(Box::new(TypeRef::Named("BrowserConfig".to_string()))),
                    false,
                ),
            ),
            struct_def("PlainConfig", field("name", TypeRef::String, false)),
        ],
        enums: vec![auth_enum()],
        ..Default::default()
    };
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"php\"]\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("valid config");
    let config = config.resolve().expect("config resolves").remove(0);

    let files = PhpBackend
        .generate_bindings(&api, &config)
        .expect("generation succeeds");
    let lib_rs = &files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs is generated")
        .content;

    for type_name in ["AuthConfig", "BrowserConfig", "CrawlConfig"] {
        let from_json = from_json_of(lib_rs, type_name);
        assert!(!from_json.contains("e.to_string()"), "{from_json}");
        assert!(
            from_json.contains(&format!("invalid JSON for {type_name}")),
            "{from_json}"
        );
    }
    assert!(from_json_of(lib_rs, "PlainConfig").contains(QUOTING), "{lib_rs}");
}
