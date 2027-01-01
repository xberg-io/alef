use super::*;
use crate::core::ir::{FieldDef, PrimitiveType, TypeDef, TypeRef};

fn record(name: &str, fields: Vec<(&str, TypeRef)>, opaque: bool) -> TypeDef {
    TypeDef {
        name: name.into(),
        has_serde: true,
        is_opaque: opaque,
        fields: fields
            .into_iter()
            .map(|(name, ty)| FieldDef {
                name: name.into(),
                optional: matches!(&ty, TypeRef::Optional(_)),
                ty,
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    }
}

#[test]
fn indexed_json_bridge_presentation_is_valid_and_deduplicated() {
    let types = vec![
        record(
            "Response",
            vec![("choices", TypeRef::Vec(Box::new(TypeRef::Named("Choice".into()))))],
            true,
        ),
        record("Choice", vec![("message", TypeRef::Named("Message".into()))], true),
        record(
            "Message",
            vec![(
                "tool_calls",
                TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named("Tool".into()))))),
            )],
            true,
        ),
        record("Tool", vec![("name", TypeRef::String)], false),
    ];
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "tool_choice", "input": null, "docs": {"topic": "chat", "shows": [
            "choices[0].message.tool_calls", "choices[0].message.tool_calls[0].name"
        ]}
    }))
    .expect("fixture");
    let mut e2e = E2eConfig::default();
    e2e.call.function = "chat".into();
    e2e.call.overrides.insert(
        "swift".into(),
        serde_json::from_value(serde_json::json!({"result_type": "Response"})).expect("override"),
    );
    e2e.result_fields.insert("choices".into());
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..Default::default()
    };
    let rendered = render(&fixture, &e2e, &config, &types, &[]).expect("snippet");
    assert_eq!(rendered.matches("debugPrint(").count(), 1, "{rendered}");
    assert!(
        rendered.contains("result.choices()[0].message().toolCalls()"),
        "{rendered}"
    );
    assert!(!rendered.contains("result.choices().message()"), "{rendered}");
}

fn usage_snippet(streaming: bool) -> String {
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "usage", "input": null, "docs": {"topic": "streaming", "shows": ["usage.total_tokens"]}
    }))
    .expect("fixture");
    let mut e2e = E2eConfig::default();
    e2e.call.function = "stream_items".into();
    e2e.call.result_var = "response".into();
    e2e.call.r#async = true;
    e2e.call.streaming = Some(crate::core::config::e2e::StreamingConfig::Enabled(streaming));
    e2e.call.overrides.insert(
        "swift".into(),
        serde_json::from_value(serde_json::json!({"result_type": "StreamItem"})).expect("override"),
    );
    e2e.result_fields.insert("usage".into());
    e2e.fields_optional.insert("usage".into());
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        adapters: vec![serde_json::from_value(serde_json::json!({
            "name": "stream_items", "pattern": "streaming", "core_path": "sample::stream_items", "item_type": "StreamItem"
        })).expect("adapter")],
        ..Default::default()
    };
    let types = vec![
        record(
            "StreamItem",
            vec![("usage", TypeRef::Optional(Box::new(TypeRef::Named("Usage".into()))))],
            false,
        ),
        record(
            "Usage",
            vec![("total_tokens", TypeRef::Primitive(PrimitiveType::I64))],
            false,
        ),
    ];
    render(&fixture, &e2e, &config, &types, &[]).expect("snippet")
}

#[test]
fn stream_presentation_uses_collected_items_once_with_optional_access() {
    let rendered = usage_snippet(true);
    assert_eq!(rendered.matches("for try await").count(), 1, "{rendered}");
    assert!(rendered.contains("for responseChunk in chunks {"), "{rendered}");
    assert!(
        rendered.contains("debugPrint(responseChunk.usage?.totalTokens as Any)"),
        "{rendered}"
    );
    assert!(!rendered.contains("debugPrint(response.usage"), "{rendered}");
}

#[test]
fn nonstream_presentation_keeps_the_direct_optional_result_access() {
    let rendered = usage_snippet(false);
    assert!(
        rendered.contains("debugPrint(response.usage?.totalTokens as Any)"),
        "{rendered}"
    );
    assert!(!rendered.contains("for responseChunk"), "{rendered}");
    assert!(!rendered.contains("for try await"), "{rendered}");
}

fn excluded_leaf_snippet(excluded: &[String]) -> String {
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "excluded_leaf", "input": null, "docs": {"topic": "chat", "shows": ["leaf.name"]}
    }))
    .expect("fixture");
    let mut e2e = E2eConfig::default();
    e2e.call.function = "load".into();
    e2e.call.overrides.insert(
        "swift".into(),
        serde_json::from_value(serde_json::json!({"result_type": "Parent"})).expect("override"),
    );
    e2e.result_fields.insert("leaf".into());
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..Default::default()
    };
    let leaf = record("ExcludedLeaf", vec![("name", TypeRef::String)], false);
    let parent = record("Parent", vec![("leaf", TypeRef::Named("ExcludedLeaf".into()))], false);
    let types = vec![leaf, parent];
    let session =
        crate::e2e::codegen::SnippetRenderSession::new(&types, &[], &[], &[]).with_excluded_type_names(excluded);
    render_in_session(&fixture, &e2e, &config, &session).expect("snippet")
}

#[test]
fn snippet_reads_fields_of_a_bridge_aliased_type_as_methods() {
    let rendered = excluded_leaf_snippet(&["ExcludedLeaf".to_string()]);
    assert!(rendered.contains("result.leaf().name()"), "{rendered}");
}

#[test]
fn snippet_reads_fields_of_a_first_class_type_as_properties() {
    let rendered = excluded_leaf_snippet(&[]);
    assert!(rendered.contains("result.leaf"), "{rendered}");
    assert!(!rendered.contains("result.leaf()"), "{rendered}");
}

#[test]
fn bridge_aliased_string_fields_are_shown_as_swift_strings() {
    let mut types = vec![
        record(
            "Response",
            vec![
                ("title", TypeRef::String),
                ("note", TypeRef::Optional(Box::new(TypeRef::String))),
                ("names", TypeRef::Vec(Box::new(TypeRef::String))),
                ("tags", TypeRef::Vec(Box::new(TypeRef::String))),
                ("items", TypeRef::Vec(Box::new(TypeRef::Named("Item".into())))),
            ],
            true,
        ),
        record("Item", vec![("label", TypeRef::String)], true),
    ];
    types[0]
        .fields
        .iter_mut()
        .find(|field| field.name == "tags")
        .expect("tags field")
        .optional = true;
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "strings", "input": null, "docs": {"topic": "load", "presentation": {"operations": [
            {"op": "show", "path": "title", "display": true},
            {"op": "show", "path": "note"},
            {"op": "show", "path": "names"},
            {"op": "show", "path": "tags"},
            {"op": "iterate", "path": "items", "item": "item", "fields": ["label"]}
        ]}}
    }))
    .expect("fixture");
    let mut e2e = E2eConfig::default();
    e2e.call.function = "load".into();
    e2e.call.overrides.insert(
        "swift".into(),
        serde_json::from_value(serde_json::json!({"result_type": "Response"})).expect("override"),
    );
    e2e.result_fields = ["title", "note", "names", "tags", "items"]
        .map(String::from)
        .into_iter()
        .collect();
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..Default::default()
    };

    let functions = [crate::core::ir::FunctionDef {
        name: "load".into(),
        return_type: TypeRef::Named("Response".into()),
        ..Default::default()
    }];
    let rendered = render_with_ir(&fixture, &e2e, &config, &types, &[], &functions).expect("snippet");

    for expected in [
        "print(result.title().toString())",
        "debugPrint(result.note().toString())",
        "debugPrint(result.names().map { $0.as_str().toString() })",
        "debugPrint(result.tags().toString())",
        "debugPrint(item.label().toString())",
    ] {
        assert!(rendered.contains(expected), "missing `{expected}`:\n{rendered}");
    }
}

fn doctor_snippet(check_is_opaque: bool) -> String {
    let fixture: Fixture = serde_json::from_value(serde_json::json!({
        "id": "doctor", "input": null, "docs": {"topic": "api", "presentation": {"operations": [
            {"op": "iterate", "path": "checks", "item": "check", "fields": ["name", "status"]}
        ]}}
    }))
    .expect("fixture");
    let mut e2e = E2eConfig::default();
    e2e.call.function = "doctor".into();
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..Default::default()
    };
    let types = vec![
        record(
            "DoctorReport",
            vec![("checks", TypeRef::Vec(Box::new(TypeRef::Named("DoctorCheck".into()))))],
            false,
        ),
        record(
            "DoctorCheck",
            vec![
                ("name", TypeRef::String),
                ("status", TypeRef::Named("ProbeStatus".into())),
            ],
            check_is_opaque,
        ),
    ];
    let enums = vec![crate::core::ir::EnumDef {
        name: "ProbeStatus".into(),
        has_serde: true,
        variants: vec![crate::core::ir::EnumVariant {
            name: "Ok".into(),
            ..Default::default()
        }],
        ..Default::default()
    }];
    let functions = vec![crate::core::ir::FunctionDef {
        name: "doctor".into(),
        return_type: TypeRef::Named("DoctorReport".into()),
        ..Default::default()
    }];
    let session = crate::e2e::codegen::SnippetRenderSession::new(&types, &enums, &functions, &[]);
    render_in_session(&fixture, &e2e, &config, &session).expect("snippet")
}

#[test]
fn snippet_reads_owned_dto_elements_as_properties() {
    let rendered = doctor_snippet(false);
    assert!(rendered.contains("check.name)"), "{rendered}");
    assert!(rendered.contains("check.status.rawValue)"), "{rendered}");
    assert!(!rendered.contains("check.name()"), "{rendered}");
}

#[test]
fn snippet_reads_bridge_aliased_elements_as_methods() {
    let rendered = doctor_snippet(true);
    assert!(rendered.contains("check.name()"), "{rendered}");
    assert!(!rendered.contains("rawValue"), "{rendered}");
}
