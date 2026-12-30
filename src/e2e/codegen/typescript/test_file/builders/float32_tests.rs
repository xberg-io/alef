//! A `Vec<f32>` struct field crosses the Node boundary as a `Float32Array`; a plain array fails
//! there with `Get TypedArray info failed`.

use super::*;
use crate::core::ir::{EnumVariant, FieldDef, PrimitiveType};

fn floats() -> TypeRef {
    TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F32)))
}

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn type_defs() -> Vec<TypeDef> {
    let embedding = TypeDef {
        name: "Embedding".into(),
        fields: vec![
            field("data", floats()),
            field("rows", TypeRef::Vec(Box::new(floats()))),
            field("maybe", TypeRef::Optional(Box::new(floats()))),
            field("wide", TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F64)))),
            field("named", TypeRef::Map(Box::new(TypeRef::String), Box::new(floats()))),
        ],
        ..Default::default()
    };
    let query = TypeDef {
        name: "Query".into(),
        fields: vec![
            field("query", TypeRef::Named("Embedding".into())),
            field("documents", TypeRef::Vec(Box::new(TypeRef::Named("Embedding".into())))),
        ],
        ..Default::default()
    };
    vec![embedding, query]
}

fn build(type_name: &str, value: serde_json::Value) -> String {
    ts_builder_expression(
        value.as_object().expect("object"),
        type_name,
        &Default::default(),
        "node",
        &Default::default(),
        &Default::default(),
        &type_defs(),
        &[],
        "",
        &[],
        &mut Default::default(),
    )
}

#[test]
fn a_node_float32_field_is_a_typed_array_and_other_arrays_stay_plain() {
    let expression = build(
        "Embedding",
        serde_json::json!({
            "data": [1, 0.5],
            "rows": [[1], []],
            "maybe": null,
            "wide": [2],
            "named": {"a": [3]},
        }),
    );

    for expected in [
        "data: Float32Array.from([1, 0.5])",
        "rows: [Float32Array.from([1]), Float32Array.from([])]",
        "maybe: null",
        "wide: [2]",
        "named: { a: [3] }",
    ] {
        assert!(expression.contains(expected), "missing `{expected}`: {expression}");
    }
}

#[test]
fn a_node_float32_field_is_a_typed_array_in_a_nested_dto_and_a_list_of_dtos() {
    let expression = build(
        "Query",
        serde_json::json!({"query": {"data": [1]}, "documents": [{"data": [2]}]}),
    );

    assert_eq!(
        expression,
        "{ documents: [{ data: Float32Array.from([2]) }], query: { data: Float32Array.from([1]) } } as Query"
    );
}

/// A newtype payload's fields are flattened onto the tagged enum's object, whose vectors the
/// binding declares as `Array<number>`.
#[test]
fn a_node_float32_field_flattened_onto_a_tagged_enum_stays_a_plain_array() {
    let enums = [EnumDef {
        name: "Input".into(),
        serde_tag: Some("kind".into()),
        serde_rename_all: Some("snake_case".into()),
        variants: vec![
            EnumVariant {
                name: "Dense".into(),
                is_tuple: true,
                fields: vec![field("_0", TypeRef::Named("Embedding".into()))],
                ..Default::default()
            },
            EnumVariant {
                name: "Text".into(),
                fields: vec![field("text", TypeRef::String)],
                ..Default::default()
            },
        ],
        ..Default::default()
    }];
    let value = serde_json::json!({"kind": "dense", "data": [1]});

    let expression = ts_builder_expression(
        value.as_object().expect("object"),
        "Input",
        &Default::default(),
        "node",
        &Default::default(),
        &Default::default(),
        &type_defs(),
        &enums,
        "",
        &[],
        &mut Default::default(),
    );

    assert!(expression.contains("data: [1]"), "{expression}");
}
