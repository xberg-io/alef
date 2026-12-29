use super::render_snippet_body_with_ir;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{FieldDef, FunctionDef, ParamDef, PrimitiveType, TypeDef, TypeRef};
use crate::e2e::config::{ArgMapping, E2eConfig};
use crate::e2e::fixture::Fixture;

fn type_def(name: &str, fields: Vec<(&str, TypeRef)>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("sample::{name}"),
        has_serde: true,
        has_default: true,
        fields: fields
            .into_iter()
            .map(|(name, ty)| FieldDef {
                name: name.to_string(),
                ty,
                ..FieldDef::default()
            })
            .collect(),
        ..TypeDef::default()
    }
}

fn arg(name: &str, field: &str, arg_type: &str, optional: bool) -> ArgMapping {
    ArgMapping {
        name: name.into(),
        field: field.into(),
        arg_type: arg_type.into(),
        optional,
        owned: true,
        element_type: None,
        go_type: None,
        vec_inner_is_ref: false,
        trait_name: None,
    }
}

/// A call with a `config` argument and no `options_type`, against a core function that takes an
/// optional config struct.
fn render(input: serde_json::Value) -> String {
    let types = [
        type_def(
            "ExtractionConfig",
            vec![(
                "transcription",
                TypeRef::Optional(Box::new(TypeRef::Named("TranscriptionConfig".to_string()))),
            )],
        ),
        type_def(
            "TranscriptionConfig",
            vec![
                ("enabled", TypeRef::Primitive(PrimitiveType::Bool)),
                ("max_duration_ms", TypeRef::Primitive(PrimitiveType::U64)),
            ],
        ),
    ];
    let functions = [FunctionDef {
        name: "extract".to_string(),
        rust_path: "sample::extract".to_string(),
        params: vec![
            ParamDef {
                name: "uri".to_string(),
                ty: TypeRef::String,
                ..ParamDef::default()
            },
            ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("ExtractionConfig".to_string()),
                optional: true,
                ..ParamDef::default()
            },
        ],
        ..FunctionDef::default()
    }];
    let mut e2e = E2eConfig::default();
    e2e.call.function = "extract".into();
    e2e.call.args = vec![
        arg("uri", "input.uri", "string", false),
        arg("config", "config", "json_object", true),
    ];
    let fixture = Fixture {
        id: "transcribe".into(),
        input,
        ..Fixture::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..ResolvedCrateConfig::default()
    };
    render_snippet_body_with_ir(&fixture, &e2e, &config, &types, &[], &functions).expect("snippet renders")
}

#[test]
fn a_config_without_an_options_type_is_built_from_the_declared_dto() {
    let body = render(serde_json::json!({
        "uri": "a.flac",
        "config": {"transcription": {"enabled": true, "max_duration_ms": 50}}
    }));
    assert!(
        body.contains(
            "$config = \\Sample\\ExtractionConfig::from_json(json_encode([\"transcription\" => [\"enabled\" => true, \"maxDurationMs\" => 50]]));"
        ),
        "{body}"
    );
    assert!(body.contains("Sample::extract(\"a.flac\", $config)"), "{body}");
}

#[test]
fn an_omitted_config_stays_omitted() {
    let body = render(serde_json::json!({ "uri": "a.flac" }));
    assert!(body.contains("Sample::extract(\"a.flac\", null)"), "{body}");
    assert!(!body.contains("ExtractionConfig"), "{body}");
}
