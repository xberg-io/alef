//! A `from_json` of a type that holds a secret must not quote its input back.

use super::PhpBackend;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};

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

fn generate(api: &ApiSurface) -> String {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"php\"]\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("valid config");
    let config = config.resolve().expect("config resolves").remove(0);

    let files = PhpBackend.generate_bindings(api, &config).expect("generation succeeds");
    files
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs is generated")
        .content
}

fn unit_variant(name: &str) -> EnumVariant {
    EnumVariant {
        name: name.to_string(),
        ..Default::default()
    }
}

#[test]
fn from_json_does_not_echo_the_tag_of_a_secret_bearing_enum() {
    let plain = EnumDef {
        name: "Mode".to_string(),
        rust_path: "test_lib::Mode".to_string(),
        variants: vec![EnumVariant {
            name: "Fast".to_string(),
            fields: vec![field("label", TypeRef::String, false)],
            ..Default::default()
        }],
        serde_tag: Some("type".to_string()),
        has_serde: true,
        ..Default::default()
    };
    let lib_rs = generate(&ApiSurface {
        crate_name: "test-lib".to_string(),
        enums: vec![auth_enum(), plain],
        ..Default::default()
    });

    let secret = from_json_of(&lib_rs, "AuthConfig");
    assert!(secret.contains("\"Invalid AuthConfig tag\".to_string()"), "{secret}");
    assert!(!secret.contains("value.type_tag,"), "{secret}");
    let plain = from_json_of(&lib_rs, "Mode");
    assert!(plain.contains("Invalid Mode tag: {}"), "{plain}");
}

#[test]
fn an_enum_parameter_does_not_echo_the_text_of_a_secret_bearing_enum() {
    let secret = EnumDef {
        name: "KeyKind".to_string(),
        rust_path: "test_lib::KeyKind".to_string(),
        variants: vec![EnumVariant {
            sensitive: true,
            ..unit_variant("Primary")
        }],
        has_serde: true,
        ..Default::default()
    };
    let plain = EnumDef {
        name: "Mode".to_string(),
        rust_path: "test_lib::Mode".to_string(),
        variants: vec![unit_variant("Fast")],
        has_serde: true,
        ..Default::default()
    };
    let function = FunctionDef {
        name: "select".to_string(),
        rust_path: "test_lib::select".to_string(),
        params: vec![
            ParamDef {
                name: "key_kind".to_string(),
                ty: TypeRef::Named("KeyKind".to_string()),
                ..Default::default()
            },
            ParamDef {
                name: "mode".to_string(),
                ty: TypeRef::Named("Mode".to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let lib_rs = generate(&ApiSurface {
        crate_name: "test-lib".to_string(),
        enums: vec![secret, plain],
        functions: vec![function],
        ..Default::default()
    });

    assert!(lib_rs.contains("|_| panic!(\"invalid `keyKind`\")"), "{lib_rs}");
    assert!(!lib_rs.contains("invalid `keyKind`: {e}"), "{lib_rs}");
    assert!(lib_rs.contains("invalid `mode`: {e}"), "{lib_rs}");
}

#[test]
fn a_sanitized_vec_parameter_is_bound_under_its_own_name_and_redacted() {
    let pairs = ParamDef {
        name: "pairs".to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::String)),
        sanitized: true,
        original_type: Some("Vec<(String, test_lib::Credentials)>".to_string()),
        ..Default::default()
    };
    let function = FunctionDef {
        name: "connect".to_string(),
        rust_path: "test_lib::connect".to_string(),
        params: vec![pairs],
        sanitized: true,
        error_type: Some("Error".to_string()),
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        types: vec![struct_def("Credentials", field("token", TypeRef::String, true))],
        functions: vec![function],
        ..Default::default()
    };
    let params = &api.functions[0].params;

    let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(&api);
    let bindings = crate::backends::php::gen_bindings::helpers::gen_php_named_let_bindings(
        params,
        &Default::default(),
        &Default::default(),
        "test_lib",
        None,
    );

    assert!(
        bindings.contains("let pairs_core: Vec<_> = pairs.into_iter()"),
        "{bindings}"
    );
    assert!(bindings.contains("invalid JSON for Credentials"), "{bindings}");
}
