//! `#[serde(flatten)] serde_json::Value` support in the emitted Swift `Codable` structs.

use super::*;

fn named_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn serde_struct(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        has_serde: true,
        fields,
        ..Default::default()
    }
}

fn classifier_for_types(types: &[TypeDef]) -> FirstClassClassifier {
    FirstClassClassifier::classify(types, &[], &HashSet::new())
}

fn emit(ty: &TypeDef) -> anyhow::Result<String> {
    let mut out = String::new();
    emit_first_class_struct(
        ty,
        &SwiftMapper,
        &HashSet::new(),
        &classifier_for_types(std::slice::from_ref(ty)),
        &InlineRecursion::default(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        "DemoError",
        &HashSet::new(),
        &Default::default(),
        "AlefWireKey",
        &mut out,
    )?;
    Ok(out)
}

/// A `#[serde(flatten)] serde_json::Value` field holds every sibling key the struct does not
/// name. Swift's `Codable` has no flatten attribute, so a literal `case config = "config"` makes
/// every real payload (`{"type":"function","name":"get_weather",...}`) throw `keyNotFound`. The
/// struct must instead decode the unclaimed keys into the `JSONValue` bag and spread them back at
/// the top level on encode.
#[test]
fn a_flattened_json_value_decodes_and_encodes_the_unclaimed_keys() {
    let ty = serde_struct(
        "ResponseTool",
        vec![
            FieldDef {
                name: "tool_type".to_string(),
                ty: TypeRef::String,
                serde_rename: Some("type".to_string()),
                ..Default::default()
            },
            named_field("config", TypeRef::Json),
        ],
    );
    let mut ty = ty;
    ty.fields[1].serde_flatten = true;

    let out = emit(&ty).expect("a required Json flatten field is representable");

    assert!(
        out.contains("public let config: JSONValue"),
        "the bag must stay a JSONValue property:\n{out}"
    );
    assert!(
        !out.contains("case config = \"config\""),
        "a flattened bag is not decoded from a literal 'config' key:\n{out}"
    );
    assert!(
        out.contains("let __alef_known_keys: Set<String> = [\"type\"]"),
        "the decoder must leave the named wire key to its property:\n{out}"
    );
    assert!(
        out.contains("self.config = .object(__alef_flattened)"),
        "the unclaimed keys must land in the bag:\n{out}"
    );
    assert!(
        out.contains("public func encode(to encoder: any Encoder) throws"),
        "spreading the bag back needs a custom encoder:\n{out}"
    );
    assert!(
        out.contains("try __alef_named.encode(toolType, forKey: .toolType)"),
        "the named field must still encode under its wire key:\n{out}"
    );
    assert!(
        out.contains("try __alef_extra.encode(__alef_value, forKey: AlefFlattenKey(stringValue: __alef_key)!)"),
        "the bag keys must be written at the top level:\n{out}"
    );
}

/// Only a required `serde_json::Value` has a structural Swift flatten form; anything else would
/// silently drop or misplace keys, so generation must fail instead.
#[test]
fn a_flattened_field_that_is_not_a_required_json_value_is_rejected() {
    for ty in [TypeRef::String, TypeRef::Optional(Box::new(TypeRef::Json))] {
        let mut ty = serde_struct(
            "Merged",
            vec![named_field("kind", TypeRef::String), named_field("rest", ty)],
        );
        ty.fields[1].serde_flatten = true;
        let error = emit(&ty).expect_err("a non-required-Json flatten field must not be emitted");
        assert!(
            error.to_string().contains("serde(flatten)"),
            "the diagnostic must name the flatten contract: {error}"
        );
    }
}
