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

/// A `Map<_, Vec<f32>>` field is not covered: the napi binding declares it with `Float32Array`
/// values and does not compile.
#[test]
fn a_node_float32_field_is_a_typed_array_and_other_arrays_stay_plain() {
    let expression = build(
        "Embedding",
        serde_json::json!({
            "data": [1, 0.5],
            "rows": [[1], []],
            "maybe": null,
            "wide": [2],
        }),
    );

    for expected in [
        "data: Float32Array.from([1, 0.5])",
        "rows: [Float32Array.from([1]), Float32Array.from([])]",
        "maybe: null",
        "wide: [2]",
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

/// A fixture may spell a key as the binding does. It names the same field, so it is accepted and
/// typed like it.
#[test]
fn a_node_key_in_binding_spelling_is_accepted_and_typed() {
    let type_defs = [TypeDef {
        name: "Weights".into(),
        fields: vec![field("token_weights", floats())],
        ..Default::default()
    }];
    crate::e2e::codegen::fixture_refusal::take();

    let expression = node_typed_value_expression(
        &serde_json::json!({"tokenWeights": [1]}),
        "Weights",
        &Default::default(),
        &Default::default(),
        &type_defs,
        &[],
        &mut Default::default(),
    );

    assert_eq!(expression, "{ tokenWeights: Float32Array.from([1]) }");
    assert!(crate::e2e::codegen::fixture_refusal::take().is_empty());
}

/// A DTO whose `cfg`-gated fields were stripped from the IR has no complete field set to refuse
/// against.
#[test]
fn a_node_key_is_not_refused_on_a_type_with_stripped_fields() {
    let type_defs = [TypeDef {
        name: "Gated".into(),
        has_stripped_cfg_fields: true,
        ..Default::default()
    }];
    crate::e2e::codegen::fixture_refusal::take();

    node_typed_value_expression(
        &serde_json::json!({"gated": 1}),
        "Gated",
        &Default::default(),
        &Default::default(),
        &type_defs,
        &[],
        &mut Default::default(),
    );

    assert!(crate::e2e::codegen::fixture_refusal::take().is_empty());
}
