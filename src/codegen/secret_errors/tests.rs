use super::*;
use crate::core::ir::{EnumDef, TypeDef};

fn type_with(name: &str, field: FieldDef) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        fields: vec![field],
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let secret = FieldDef {
        sensitive: true,
        ..Default::default()
    };
    let sanitized = FieldDef {
        ty: TypeRef::String,
        sanitized: true,
        original_type: Some("Vec<(String, test_lib::Credentials)>".to_string()),
        ..Default::default()
    };
    let plain = FieldDef {
        ty: TypeRef::String,
        original_type: Some("CredentialsName".to_string()),
        ..Default::default()
    };
    ApiSurface {
        types: vec![
            type_with("Credentials", secret),
            type_with("Holder", sanitized),
            type_with("Plain", plain),
        ],
        enums: vec![EnumDef {
            name: "Auth".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn a_sanitized_field_reaches_the_secret_its_original_type_names() {
    let _secrets = record_secret_bearing_types(&api());

    assert!(is_secret_bearing("Holder"));
    assert!(is_secret_bearing("Option<Vec<test_lib::Credentials>>"));
    assert!(!is_secret_bearing("Plain"), "a longer identifier is another type");
    assert!(!is_secret_bearing("Auth"));
}

#[test]
fn filters_add_nothing_for_a_type_without_a_secret() {
    let _secrets = record_secret_bearing_types(&api());

    assert_eq!(redact_json("Plain"), "");
    assert_eq!(redact_serde("Plain"), "");
    assert_eq!(redact_value("Plain"), "");
    assert_eq!(
        redact_value("Vec<Credentials>"),
        ".map_err(|_| String::from(\"invalid value for Credentials (details omitted: they can quote a secret)\"))"
    );
}

#[test]
fn the_record_ends_with_its_guard() {
    drop(record_secret_bearing_types(&api()));

    assert!(!has_secret_bearing_types());
}
