//! alef#1246: a flat data enum is a `NifStruct`, so decoding it with the derived decoder rejected
//! the atom, the wire string and serde's map form. Every decode site must go through `from_term`.

use super::{RustlerBackend, test_api, test_config};
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};

fn output() -> TypeRef {
    TypeRef::Named("Output".to_string())
}

fn field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn param(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn mixed_enum_api_surface() -> ApiSurface {
    let mut api = test_api();
    api.enums.push(EnumDef {
        name: "Output".to_string(),
        rust_path: "my_lib::Output".to_string(),
        serde_rename_all: Some("lowercase".to_string()),
        has_serde: true,
        variants: vec![
            EnumVariant {
                name: "Markdown".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                is_tuple: true,
                serde_untagged: true,
                fields: vec![field("_0", TypeRef::String, false)],
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "Settings".to_string(),
        rust_path: "my_lib::Settings".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![
            field("required", output(), false),
            field("maybe", output(), true),
            field("many", TypeRef::Vec(Box::new(output())), false),
            field("maybe_many", TypeRef::Vec(Box::new(output())), true),
            field(
                "by_name",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(output())),
                false,
            ),
        ],
        ..Default::default()
    });
    api.functions.push(FunctionDef {
        name: "render".to_string(),
        rust_path: "my_lib::render".to_string(),
        params: vec![
            param("settings", TypeRef::Named("Settings".to_string()), false),
            param("format", output(), false),
            param("fallback", output(), true),
        ],
        return_type: TypeRef::Unit,
        error_type: Some("MyError".to_string()),
        ..Default::default()
    });
    api
}

fn generated_lib() -> String {
    RustlerBackend
        .generate_bindings(&mixed_enum_api_surface(), &test_config())
        .expect("generate bindings")
        .into_iter()
        .map(|file| file.content)
        .collect()
}

#[test]
fn struct_fields_decode_a_flat_data_enum_through_from_term() {
    let content = generated_lib();
    let element = |key: &str| {
        format!(
            "value.decode::<rustler::ListIterator>().map_err(|_| \"{key}: expected a list of Output\".to_string())?\
             .map(|item| Output::from_term(item).map_err(|error| format!(\"{key}: {{error}}\")))\
             .collect::<Result<Vec<Output>, String>>()?"
        )
    };
    let expected = [
        "Some(value) => Output::from_term(value).map_err(|error| format!(\"required: {error}\"))?,".to_string(),
        "Some(value) => Some(Output::from_term(value).map_err(|error| format!(\"maybe: {error}\"))?),".to_string(),
        format!("Some(value) => {},", element("many")),
        format!("Some(value) => Some({}),", element("maybe_many")),
        "Some(value) => value.decode::<HashMap<String, Output>>()\
         .map_err(|_| \"by_name: expected HashMap<String, Output>\".to_string())?,"
            .to_string(),
    ];

    for line in expected {
        assert!(content.contains(&line), "missing `{line}` in:\n{content}");
    }
}

/// Parameters and map values go through rustler's `Decoder`, so that must be `from_term` too.
#[test]
fn flat_data_enum_decoder_delegates_to_from_term() {
    let content = generated_lib();

    for expected in [
        "rustler::NifStruct)]\n#[rustler(encode)]\n",
        "impl<'a> ::rustler::Decoder<'a> for Output {",
        "Self::from_term(term).map_err(|error| ::rustler::Error::RaiseTerm(Box::new(error)))",
        "format: Output",
        "fallback: Option<Output>",
    ] {
        assert!(content.contains(expected), "missing `{expected}` in:\n{content}");
    }
}

/// Decoding the value is not enough: the binding-to-core `From` must carry it into the core struct.
#[test]
fn struct_conversion_to_core_keeps_flat_data_enum_fields() {
    let content = generated_lib();
    let conversion = content
        .split("impl From<Settings> for my_lib::Settings {")
        .nth(1)
        .and_then(|rest| rest.split("\n}\n").next())
        .unwrap_or_else(|| panic!("no binding-to-core conversion in:\n{content}"));

    for expected in ["required: val.required.into(),", "maybe: val.maybe.map(Into::into),"] {
        assert!(conversion.contains(expected), "missing `{expected}` in:\n{conversion}");
    }
}
