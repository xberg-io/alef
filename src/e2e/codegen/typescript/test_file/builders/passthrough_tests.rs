use super::*;
use crate::core::ir::{EnumVariant, FieldDef};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn typ(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("sample::{name}"),
        has_serde: true,
        fields,
        ..Default::default()
    }
}

fn newtype_variant(name: &str, payload: &str) -> EnumVariant {
    EnumVariant {
        name: name.into(),
        is_tuple: true,
        fields: vec![field("_0", TypeRef::Named(payload.into()))],
        ..Default::default()
    }
}

/// A chat-style message list: internally tagged, every payload flattened, so the binding takes
/// it as a raw JSON value while its `.d.ts` union declares camelCase members.
#[test]
fn a_passthrough_tagged_enum_is_keyed_the_way_its_typings_declare_it() {
    let mut call_type = field("call_type", TypeRef::String);
    call_type.serde_rename = Some("type".into());
    let types = vec![
        typ("ToolCall", vec![field("id", TypeRef::String), call_type]),
        typ(
            "AssistantMessage",
            vec![field(
                "tool_calls",
                TypeRef::Vec(Box::new(TypeRef::Named("ToolCall".into()))),
            )],
        ),
        typ("ToolMessage", vec![field("tool_call_id", TypeRef::String)]),
    ];
    let enums = vec![EnumDef {
        name: "Message".into(),
        rust_path: "sample::Message".into(),
        has_serde: true,
        serde_tag: Some("role".into()),
        serde_rename_all: Some("lowercase".into()),
        variants: vec![
            newtype_variant("Assistant", "AssistantMessage"),
            newtype_variant("Tool", "ToolMessage"),
        ],
        ..Default::default()
    }];
    let value = serde_json::json!([
        { "role": "assistant", "tool_calls": [{ "id": "call_1", "type": "function" }] },
        { "role": "tool", "tool_call_id": "call_1" },
    ]);

    let literal = node_value_expression(
        &value,
        "messages",
        &Default::default(),
        &[],
        "",
        Some(&TypeRef::Vec(Box::new(TypeRef::Named("Message".into())))),
        &types,
        &enums,
        None,
        &mut Default::default(),
    );

    assert_eq!(
        literal,
        r#"[{ role: "assistant", toolCalls: [{ id: "call_1", callType: "function" }] }, { role: "tool", toolCallId: "call_1" }]"#
    );
}
