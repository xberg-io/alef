//! Storage enums for carried skipped fields: coverage of omitted variants and availability of
//! the conversion back to the core type.

use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::ir::*;

fn carried(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        binding_excluded: true,
        binding_exclusion_reason: Some("alef(skip)".into()),
        carried_core_eligible: Some(true),
        ..Default::default()
    }
}

fn variant(name: &str, fields: Vec<FieldDef>) -> EnumVariant {
    EnumVariant {
        name: name.into(),
        is_tuple: true,
        fields,
        ..Default::default()
    }
}

fn plain(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        optional,
        ..Default::default()
    }
}

/// `E { Data(Plain), Nested(Option<Option<String>>) }`, carried by `Holder::items`.
fn api(non_exhaustive: bool, takes_holder: bool) -> ApiSurface {
    let function = |name: &str, params: Vec<ParamDef>, return_type: TypeRef| FunctionDef {
        name: name.into(),
        rust_path: format!("fixture::{name}"),
        params,
        return_type,
        ..Default::default()
    };
    let holder = TypeRef::Named("Holder".into());
    let functions = if takes_holder {
        vec![function(
            "round_trip",
            vec![ParamDef {
                name: "value".into(),
                ty: holder.clone(),
                ..Default::default()
            }],
            holder,
        )]
    } else {
        vec![function("load", Vec::new(), holder)]
    };
    ApiSurface {
        crate_name: "fixture".into(),
        types: vec![
            TypeDef {
                name: "Plain".into(),
                rust_path: "fixture::Plain".into(),
                has_serde: true,
                is_clone: true,
                fields: vec![plain("name", TypeRef::String, false)],
                ..Default::default()
            },
            TypeDef {
                name: "Holder".into(),
                rust_path: "fixture::Holder".into(),
                has_serde: true,
                is_clone: true,
                fields: vec![
                    plain("title", TypeRef::String, false),
                    carried("items", TypeRef::Vec(Box::new(TypeRef::Named("E".into())))),
                ],
                ..Default::default()
            },
        ],
        enums: vec![EnumDef {
            name: "E".into(),
            rust_path: "fixture::E".into(),
            is_clone: true,
            is_non_exhaustive: non_exhaustive,
            variants: vec![
                variant("Data", vec![plain("_0", TypeRef::Named("Plain".into()), false)]),
                variant(
                    "Nested",
                    vec![plain("_0", TypeRef::Optional(Box::new(TypeRef::String)), true)],
                ),
            ],
            ..Default::default()
        }],
        functions,
        ..Default::default()
    }
}

fn rust_crate(api: &ApiSurface) -> String {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"dart\"]\n[[crates]]\nname = \"fixture\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    DartBackend
        .generate_bindings(api, &config.resolve().unwrap().remove(0))
        .unwrap()
        .iter()
        .filter(|file| file.path.to_string_lossy().ends_with("lib.rs"))
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn an_exhaustive_enum_gets_a_storage_enum_that_converts_both_ways() {
    let lib = rust_crate(&api(false, true));
    assert!(lib.contains("pub enum AlefCarriedE"), "{lib}");
    assert!(lib.contains("impl From<AlefCarriedE> for fixture::E"), "{lib}");
}

#[test]
fn a_non_exhaustive_enum_gets_no_storage_enum_whose_match_could_miss_a_variant() {
    let lib = rust_crate(&api(true, true));
    assert!(!lib.contains("pub enum AlefCarriedE"), "{lib}");
}

#[test]
fn an_enum_with_excluded_variants_gets_no_storage_enum() {
    let mut surface = api(false, true);
    surface.enums[0].excluded_variants.push(variant("Hidden", Vec::new()));
    let lib = rust_crate(&surface);
    assert!(!lib.contains("pub enum AlefCarriedE"), "{lib}");
}

#[test]
fn an_output_only_holder_gets_no_conversion_back_to_a_core_enum_that_needs_missing_ones() {
    let lib = rust_crate(&api(false, false));
    assert!(lib.contains("pub enum AlefCarriedE"), "{lib}");
    assert!(!lib.contains("impl From<AlefCarriedE> for fixture::E"), "{lib}");
}
