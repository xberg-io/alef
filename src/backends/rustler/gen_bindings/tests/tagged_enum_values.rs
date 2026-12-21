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
