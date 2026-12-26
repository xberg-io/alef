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

fn untagged_content() -> EnumDef {
    let variant = |name: &str, ty: TypeRef| EnumVariant {
        name: name.into(),
        is_tuple: true,
        fields: vec![field("_0", ty)],
        ..Default::default()
    };
    EnumDef {
        name: "Content".into(),
        rust_path: "sample::Content".into(),
        has_serde: true,
        serde_untagged: true,
        variants: vec![
            variant("Text", TypeRef::String),
            variant("Lines", TypeRef::Vec(Box::new(TypeRef::String))),
        ],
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

fn message_literal(payload: TypeDef, extra_types: Vec<TypeDef>, value: serde_json::Value) -> String {
    let mut types = vec![payload];
    types.extend(extra_types);
    let enums = vec![
        EnumDef {
            name: "Message".into(),
            rust_path: "sample::Message".into(),
            has_serde: true,
            serde_tag: Some("role".into()),
            serde_rename_all: Some("lowercase".into()),
            variants: vec![newtype_variant("Data", "DataMessage")],
            ..Default::default()
        },
        EnumDef {
            name: "ContentFilterKind".into(),
            rust_path: "sample::ContentFilterKind".into(),
            has_serde: true,
            serde_rename_all: Some("snake_case".into()),
            variants: vec![EnumVariant {
                name: "Bm25".into(),
                ..Default::default()
            }],
            ..Default::default()
        },
        untagged_content(),
    ];
    node_value_expression(
        &value,
        "message",
        &Default::default(),
        &Default::default(),
        &[],
        "",
        Some(&TypeRef::Named("Message".into())),
        &types,
        &enums,
        None,
        &mut Default::default(),
    )
}

/// The value reaches core as JSON, so a nested enum keeps its serde spelling; the typings name the
/// enum, which the cast satisfies.
#[test]
fn a_nested_enum_keeps_its_serde_wire_value() {
    let kind = TypeRef::Named("ContentFilterKind".into());
    let payload = typ(
        "DataMessage",
        vec![
            field("kind", kind.clone()),
            field("kinds", TypeRef::Vec(Box::new(kind))),
        ],
    );

    let literal = message_literal(
        payload,
        vec![],
        serde_json::json!({ "role": "data", "kind": "bm25", "kinds": ["bm25"] }),
    );

    assert_eq!(
        literal,
        r#"{ kind: "bm25" as never, kinds: ["bm25" as never], role: "data" }"#
    );
}

/// Flattened entries stay beside the tag, once, wherever the tag sits among them.
#[test]
fn a_flattened_map_stays_flat_around_the_tag() {
    let mut extra = field(
        "extra",
        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
    );
    extra.serde_flatten = true;
    let payload = typ("DataMessage", vec![extra]);

    let literal = message_literal(
        payload.clone(),
        vec![],
        serde_json::json!({ "a_key": "x", "role": "data", "z": "y" }),
    );
    assert_eq!(literal, r#"{ a_key: "x", role: "data", z: "y" } as never"#);

    let empty = message_literal(payload, vec![], serde_json::json!({ "role": "data" }));
    assert_eq!(empty, r#"{ role: "data" } as never"#);
}

fn string_map(name: &str) -> FieldDef {
    let ty = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String));
    let mut extra = field(name, ty);
    extra.serde_flatten = true;
    extra
}

/// The map sits two flattened levels down, so no struct on the way declares its data keys.
#[test]
fn a_key_of_a_map_inside_a_flattened_struct_stays_as_written() {
    let mut bag = field("bag", TypeRef::Named("Bag".into()));
    bag.serde_flatten = true;

    let literal = message_literal(
        typ("DataMessage", vec![bag]),
        vec![typ("Bag", vec![string_map("extra")])],
        serde_json::json!({ "a_key": "x", "role": "data" }),
    );

    assert_eq!(literal, r#"{ a_key: "x", role: "data" } as never"#);
}

#[test]
fn a_key_of_an_optional_flattened_map_stays_as_written() {
    let mut extra = string_map("extra");
    extra.ty = TypeRef::Optional(Box::new(extra.ty));

    let literal = message_literal(
        typ("DataMessage", vec![extra]),
        vec![],
        serde_json::json!({ "a_key": "x", "role": "data" }),
    );

    assert_eq!(literal, r#"{ a_key: "x", role: "data" } as never"#);
}

/// Both Rust names are declared `fooBar`, which the input mirror accepts for neither, so each
/// keeps its own wire key and the cast covers what the typings cannot say.
#[test]
fn fields_sharing_a_declared_name_keep_their_wire_keys() {
    let renamed = |name: &str, wire: &str| {
        let mut renamed = field(name, TypeRef::String);
        renamed.serde_rename = Some(wire.into());
        renamed
    };
    let payload = typ(
        "DataMessage",
        vec![renamed("foo_bar", "first"), renamed("foo__bar", "second")],
    );

    let literal = message_literal(
        payload,
        vec![],
        serde_json::json!({ "role": "data", "first": "1", "second": "2" }),
    );

    assert_eq!(literal, r#"{ first: "1", role: "data", second: "2" } as never"#);
}

fn flattened(name: &str, target: &str) -> FieldDef {
    let ty = TypeRef::Optional(Box::new(TypeRef::Named(target.into())));
    let mut flattened = field(name, ty);
    flattened.serde_flatten = true;
    flattened
}

#[test]
fn a_self_referential_flattened_struct_still_reaches_its_map() {
    let node = typ("Node", vec![flattened("next", "Node"), string_map("extra")]);

    let literal = message_literal(
        typ("DataMessage", vec![flattened("node", "Node")]),
        vec![node],
        serde_json::json!({ "a_key": "x", "role": "data" }),
    );

    assert_eq!(literal, r#"{ a_key: "x", role: "data" } as never"#);
}

/// A skipped field is not on the wire, so it declares no member and holds no map.
#[test]
fn a_skipped_flattened_field_contributes_no_member() {
    let mut hidden = flattened("hidden", "Hidden");
    hidden.serde_skip = true;
    let mut hidden_map = string_map("hidden_map");
    hidden_map.serde_skip = true;
    let mut renamed = field("renamed", TypeRef::String);
    renamed.serde_rename = Some("some_key".into());

    let literal = message_literal(
        typ("DataMessage", vec![hidden, hidden_map]),
        vec![typ("Hidden", vec![renamed])],
        serde_json::json!({ "some_key": "x", "role": "data" }),
    );

    assert_eq!(literal, r#"{ role: "data", someKey: "x" } as never"#);
}

/// An untagged enum is declared as a union of its payloads, so a value of one of those types
/// needs no cast, and `as never` on it would only mislead a reader of the snippet.
#[test]
fn an_untagged_union_member_is_written_without_a_cast() {
    let content = TypeRef::Named("Content".into());
    let payload = typ(
        "DataMessage",
        vec![
            field("text", content.clone()),
            field("lines", content.clone()),
            field("number", content),
        ],
    );

    let literal = message_literal(
        payload,
        vec![],
        serde_json::json!({ "role": "data", "text": "hi", "lines": ["a"], "number": 3 }),
    );

    assert_eq!(
        literal,
        r#"{ lines: ["a"], number: 3 as never, role: "data", text: "hi" }"#
    );
}
