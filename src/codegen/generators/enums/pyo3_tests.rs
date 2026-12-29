use super::*;
use crate::core::ir::{NewtypeContainer, NewtypeWrapper, NewtypeWrapperMetadata, ParamDef, TypeRef};

fn wrapper(paths: Vec<Vec<NewtypeContainer>>) -> String {
    NewtypeWrapper::encode_explicit(
        &paths
            .into_iter()
            .map(|containers| {
                NewtypeWrapperMetadata::transparent_string("toolkit::SecretString", "from", "into_inner", containers)
            })
            .collect::<Vec<_>>(),
    )
}

#[test]
fn factory_preserves_transparent_wrappers_and_boxes() {
    let required = ParamDef {
        name: "value".to_string(),
        ty: TypeRef::String,
        newtype_wrapper: Some(wrapper(vec![vec![]])),
        ..ParamDef::default()
    };
    assert_eq!(
        pyo3_variant_field_init(&required, false, true),
        "Box::new(toolkit::SecretString::from(value))"
    );
    let optional = ParamDef {
        optional: true,
        newtype_wrapper: Some(wrapper(vec![vec![NewtypeContainer::Optional]])),
        ..required.clone()
    };
    assert_eq!(
        pyo3_variant_field_init(&optional, false, true),
        "(value).map(|value| toolkit::SecretString::from(value)).map(Box::new)"
    );
    assert_eq!(
        pyo3_variant_field_init(&required, true, true),
        "Box::new(toolkit::SecretString::from(value.unwrap_or_default()))"
    );
}

#[test]
fn factory_converts_nested_wrapper_paths_and_preserves_plain_fields() {
    let wrapped = ParamDef {
        name: "values".to_string(),
        ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        newtype_wrapper: Some(wrapper(vec![
            vec![NewtypeContainer::MapKey],
            vec![NewtypeContainer::MapValue],
        ])),
        ..ParamDef::default()
    };
    assert_eq!(
        pyo3_variant_field_init(&wrapped, false, false),
        "(values).into_iter().map(|(key, value)| (toolkit::SecretString::from(key), toolkit::SecretString::from(value))).collect()"
    );
    let plain = ParamDef {
        name: "value".to_string(),
        ty: TypeRef::String,
        ..ParamDef::default()
    };
    assert_eq!(
        pyo3_variant_field_init(&plain, false, false),
        variant_field_init(&plain, false, false, false, false)
    );
}

#[test]
fn factory_composes_non_serde_wrapper_keys_with_dto_value_coercion() {
    let param = ParamDef {
        name: "values".to_string(),
        ty: TypeRef::Map(
            Box::new(TypeRef::String),
            Box::new(TypeRef::Named("Config".to_string())),
        ),
        newtype_wrapper: Some(wrapper(vec![vec![NewtypeContainer::MapKey]])),
        ..ParamDef::default()
    };
    let coerced = crate::codegen::generators::dto_coercion::coercible_field_init(
        "values",
        "Config",
        crate::codegen::generators::dto_coercion::CoercibleShape::Map,
        false,
        false,
    );
    assert_eq!(
        pyo3_variant_field_init_with_coercion(&param, false, false, Some(coerced)),
        "(__alef_coerce_dto_map(py, values, __ALEF_WIRE_CONFIG)?).into_iter().map(|(key, value)| (toolkit::SecretString::from(key), value)).collect()"
    );
}

#[test]
fn data_enum_supports_owned_extraction_with_pyo3_030() {
    let definition = EnumDef {
        name: "Selection".to_string(),
        rust_path: "crate::Selection".to_string(),
        variants: vec![EnumVariant {
            name: "Named".to_string(),
            fields: vec![crate::core::ir::FieldDef {
                name: "value".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let generated = gen_pyo3_data_enum(&definition, "sample_core");
    assert!(generated.contains("#[pyclass(frozen, from_py_object)]"), "{generated}");
}

#[test]
fn a_static_str_variant_field_keeps_its_payload_getter() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(
        &source,
        "#[derive(Clone)]\npub enum Event {\n    Named { label: &'static str },\n    Empty,\n}\n",
    )
    .unwrap();
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();

    let generated = gen_pyo3_data_enum(&api.enums[0], "sample_core");

    assert!(generated.contains("#[getter]\n    fn named_payload<"), "{generated}");
    assert!(generated.contains("\"label\""), "{generated}");
}
