//! Internally tagged enums: serde's map form is accepted wherever the enum is decoded, and a
//! function returning one hands back that form instead of an atom that has lost its tag.

use super::{test_api, test_config};
use crate::backends::rustler::RustlerBackend;
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, ParamDef, TypeRef};

fn tagged_api() -> ApiSurface {
    let mut api = test_api();
    api.enums.push(EnumDef {
        name: "Strategy".to_string(),
        rust_path: "my_lib::Strategy".to_string(),
        serde_tag: Some("mode".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        has_serde: true,
        variants: vec![
            EnumVariant {
                name: "Auto".to_string(),
                is_default: true,
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Pages".to_string(),
                fields: vec![FieldDef {
                    name: "minimum".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                }],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    });
    api.functions.push(FunctionDef {
        name: "describe".to_string(),
        rust_path: "my_lib::describe".to_string(),
        params: vec![ParamDef {
            name: "strategy".to_string(),
            ty: TypeRef::Named("Strategy".to_string()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("Strategy".to_string()),
        ..FunctionDef::default()
    });
    api
}

fn generated(suffix: &str) -> String {
    let api = tagged_api();
    let mut files = RustlerBackend
        .generate_bindings(&api, &test_config())
        .expect("generate bindings");
    files.extend(
        RustlerBackend
            .generate_public_api(&api, &test_config())
            .expect("generate public api"),
    );
    files
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with(suffix))
        .unwrap_or_else(|| panic!("no generated file ends with {suffix}"))
        .content
}

#[test]
fn the_nif_enum_decodes_the_serde_tagged_map() {
    let lib = generated("lib.rs");

    assert!(lib.contains("::rustler::Decoder<'a> for Strategy"), "{lib}");
    assert!(lib.contains("alef_field(term, \"mode\")"), "{lib}");
    assert!(!lib.contains("rustler::NifTaggedEnum"), "{lib}");
}

#[test]
fn a_single_enum_parameter_reaches_the_nif_as_a_term() {
    let facade = generated("my_lib.ex");

    assert!(facade.contains("Native.describe(strategy)"), "{facade}");
}

#[test]
fn a_returned_enum_keeps_its_tag() {
    let facade = generated("my_lib.ex");

    assert!(
        facade.contains("|> then(fn value -> MyLib.Strategy.to_json(value) end)"),
        "{facade}"
    );
    assert!(facade.contains(":: map()"), "{facade}");
}

fn codec_lib(enum_def: EnumDef) -> String {
    let mut api = test_api();
    api.enums.push(enum_def);
    let files = RustlerBackend
        .generate_bindings(&api, &test_config())
        .expect("generate bindings");
    files
        .into_iter()
        .find(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs")
        .content
}

fn tagged_enum(name: &str, variants: Vec<EnumVariant>) -> EnumDef {
    EnumDef {
        name: name.to_string(),
        rust_path: format!("my_lib::{name}"),
        serde_tag: Some("kind".to_string()),
        has_serde: true,
        variants,
        ..EnumDef::default()
    }
}

fn field(name: &str, rename: Option<&str>, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        serde_rename: rename.map(str::to_string),
        ty,
        ..FieldDef::default()
    }
}

#[test]
fn a_wire_name_with_a_quote_is_emitted_as_an_escaped_rust_literal() {
    let lib = codec_lib(tagged_enum(
        "Quoted",
        vec![EnumVariant {
            name: "Plain".to_string(),
            serde_rename: Some("a\"b".to_string()),
            ..EnumVariant::default()
        }],
    ));

    assert!(lib.contains(r#""a\"b" => "plain""#), "{lib}");
}

#[test]
fn a_serde_wire_name_wins_over_another_variants_runtime_alias() {
    let lib = codec_lib(tagged_enum(
        "Swapped",
        vec![
            EnumVariant {
                name: "First".to_string(),
                serde_rename: Some("third".to_string()),
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Second".to_string(),
                serde_rename: Some("first".to_string()),
                ..EnumVariant::default()
            },
        ],
    ));

    assert!(lib.contains(r#""third" => "first","#), "{lib}");
    assert!(lib.contains(r#""first" => "second","#), "{lib}");
    assert!(!lib.contains(r#""third" | "first""#), "{lib}");
}

#[test]
fn a_serde_map_payload_is_read_by_wire_field_names() {
    let mut data = tagged_enum(
        "Data",
        vec![EnumVariant {
            name: "Page".to_string(),
            fields: vec![
                field("page_count", None, TypeRef::String),
                field("a", Some("b"), TypeRef::String),
                field("b", Some("a"), TypeRef::String),
            ],
            ..EnumVariant::default()
        }],
    );
    data.rename_all_fields = Some("camelCase".to_string());
    let lib = codec_lib(data);

    assert!(
        lib.contains(r#"if serde_map { "pageCount" } else { "page_count" }"#),
        "{lib}"
    );
    assert!(lib.contains(r#"if serde_map { "b" } else { "a" }"#), "{lib}");
    assert!(lib.contains(r#"if serde_map { "a" } else { "b" }"#), "{lib}");
}

#[test]
fn a_json_field_accepts_the_decoded_form_a_returned_enum_carries() {
    let lib = codec_lib(tagged_enum(
        "Carrier",
        vec![EnumVariant {
            name: "Data".to_string(),
            fields: vec![field("payload", None, TypeRef::Json)],
            ..EnumVariant::default()
        }],
    ));

    assert!(lib.contains("fn alef_json_text("), "{lib}");
    assert!(lib.contains("alef_json_text(alef_field(payload,"), "{lib}");
}
