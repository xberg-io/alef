use std::collections::BTreeMap;

use serde_json::{Value, json};

use super::samples;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..FieldDef::default()
    }
}

fn api() -> ApiSurface {
    let point = TypeDef {
        name: "Point".into(),
        has_serde: true,
        serde_rename_all: Some("camelCase".into()),
        fields: vec![
            field("x_pos", TypeRef::Primitive(PrimitiveType::I32)),
            FieldDef {
                optional: true,
                ..field("next", TypeRef::Named("Point".into()))
            },
        ],
        ..TypeDef::default()
    };
    let timer = TypeDef {
        name: "Timer".into(),
        has_serde: true,
        fields: vec![field("after", TypeRef::Duration)],
        ..TypeDef::default()
    };
    let shape = EnumDef {
        name: "Shape".into(),
        has_serde: true,
        serde_tag: Some("kind".into()),
        serde_rename_all: Some("snake_case".into()),
        variants: vec![
            EnumVariant {
                name: "BigDot".into(),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Line".into(),
                fields: vec![field("length", TypeRef::Primitive(PrimitiveType::F64))],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    };
    ApiSurface {
        types: vec![point, timer],
        enums: vec![shape],
        ..ApiSurface::default()
    }
}

#[test]
fn cases_use_wire_names_and_end_recursion() {
    let out = samples(&api(), &BTreeMap::new(), "t").expect("samples");
    let value = |label: &str| -> Value {
        let case = out.cases.iter().find(|c| c.label == label).expect(label);
        serde_json::from_str(&case.json).expect("JSON")
    };
    assert_eq!(value("Point")["xPos"], 7);
    assert_eq!(value("Point")["next"]["next"]["xPos"], 7);
    assert!(value("Point").to_string().len() < 400);
    assert_eq!(value("Shape.BigDot"), json!({"kind": "big_dot"}));
    assert_eq!(value("Shape.Line"), json!({"kind": "line", "length": 0.5}));
    assert!(out.not_covered["Timer"].contains("duration"), "{:?}", out.not_covered);
}

#[test]
fn a_skipped_type_is_named_and_an_unknown_skip_fails() {
    let skips = BTreeMap::from([("Point".to_string(), "free-form".to_string())]);
    let out = samples(&api(), &skips, "t").expect("samples");
    assert!(out.cases.iter().all(|c| c.type_name != "Point"));
    assert_eq!(out.not_covered["Point"], "free-form");
    let error = samples(&api(), &BTreeMap::from([("Nope".into(), "x".into())]), "t")
        .err()
        .expect("unknown skip");
    assert!(error.to_string().contains("Nope"), "{error}");
}
