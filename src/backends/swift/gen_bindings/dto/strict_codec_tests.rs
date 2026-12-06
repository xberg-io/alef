//! A strict (`deny_unknown_fields`) DTO whose field codecs Swift cannot reproduce must keep the
//! opaque `RustBridge` alias instead of failing generation (alef #1028).

use super::FirstClassClassifier;
use super::*;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::{FieldDef, TypeDef, TypeRef};

fn swift_config() -> ResolvedCrateConfig {
    let toml_src =
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n";
    let cfg: NewAlefConfig = toml::from_str(toml_src).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn strict_struct(name: &str, unsupported: &[&str]) -> TypeDef {
    let mut ty = TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        has_serde: true,
        fields: vec![FieldDef {
            name: "value".to_string(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    };
    ty.serde_deserialization.deny_unknown_fields = true;
    ty.serde_deserialization.unsupported_field_attributes =
        unsupported.iter().map(|name| (*name).to_string()).collect();
    ty
}

fn is_first_class(ty: &TypeDef) -> bool {
    FirstClassClassifier::classify(std::slice::from_ref(ty), &[], &HashSet::new()).is_first_class_struct(ty)
}

#[test]
fn a_strict_dto_with_a_field_codec_stays_opaque() {
    for attribute in ["with", "deserialize_with"] {
        let ty = strict_struct("BrowserConfig", &[attribute]);
        assert!(
            !is_first_class(&ty),
            "a strict DTO with a `{attribute}` field cannot preserve its key contract in Codable"
        );
    }
}

#[test]
fn a_strict_dto_with_only_modeled_fields_stays_first_class() {
    let ty = strict_struct("PlainConfig", &[]);
    assert!(
        is_first_class(&ty),
        "a strict DTO Swift can represent stays a Codable struct"
    );
}

#[test]
fn a_permissive_dto_with_a_field_codec_stays_first_class() {
    let mut ty = strict_struct("LenientConfig", &["with"]);
    ty.serde_deserialization.deny_unknown_fields = false;
    assert!(
        is_first_class(&ty),
        "the opaque fallback is for strict contracts only; a permissive type keeps its previous shape"
    );
}

#[test]
fn a_strict_dto_with_a_flattened_bag_stays_opaque() {
    let mut ty = strict_struct("Merged", &[]);
    ty.fields.push(FieldDef {
        name: "rest".to_string(),
        ty: TypeRef::Json,
        serde_flatten: true,
        ..Default::default()
    });
    assert!(
        !is_first_class(&ty),
        "a strict decoder rejects the siblings a flatten bag absorbs"
    );
}

/// The shipped defect: `alef all` stopped with a hard error instead of leaving the type opaque.
#[test]
fn a_strict_dto_with_a_field_codec_generates_instead_of_failing() {
    let ty = strict_struct("BrowserConfig", &["with"]);
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };
    let files = crate::backends::swift::gen_bindings::SwiftBackend
        .generate_bindings(&api, &swift_config())
        .expect("a strict DTO Swift cannot reproduce must stay opaque, not fail generation");
    assert!(
        files.iter().any(|file| file
            .content
            .contains("typealias BrowserConfig = RustBridge.BrowserConfig")),
        "the type must keep the opaque alias"
    );
}

fn strict_struct_with_unrepresentable_field(name: &str, optional: bool) -> TypeDef {
    let mut ty = strict_struct(name, &[]);
    ty.fields.push(FieldDef {
        name: "css_file".to_string(),
        ty: TypeRef::Path,
        optional,
        ..Default::default()
    });
    ty
}

#[test]
fn a_strict_dto_with_an_unrepresentable_field_stays_opaque() {
    for optional in [true, false] {
        let ty = strict_struct_with_unrepresentable_field("HtmlOutputConfig", optional);
        assert!(
            !is_first_class(&ty),
            "omitting `css_file` would make the strict decoder reject a valid Rust key (optional={optional})"
        );
    }
}

#[test]
fn a_permissive_dto_with_an_unrepresentable_field_stays_first_class() {
    let mut ty = strict_struct_with_unrepresentable_field("LenientOutput", true);
    ty.serde_deserialization.deny_unknown_fields = false;
    assert!(
        is_first_class(&ty),
        "a permissive decoder tolerates the omitted key, so the type stays a struct"
    );
}

#[test]
fn a_strict_dto_with_an_unrepresentable_field_generates_instead_of_failing() {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![strict_struct_with_unrepresentable_field("HtmlOutputConfig", true)],
        ..Default::default()
    };
    let files = crate::backends::swift::gen_bindings::SwiftBackend
        .generate_bindings(&api, &swift_config())
        .expect("a strict DTO with an unrepresentable field must stay opaque, not fail generation");
    assert!(
        files.iter().any(|file| file
            .content
            .contains("typealias HtmlOutputConfig = RustBridge.HtmlOutputConfig")),
        "the type must keep the opaque alias"
    );
}
