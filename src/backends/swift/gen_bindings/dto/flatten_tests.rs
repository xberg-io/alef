//! `#[serde(flatten)]` support in the emitted Swift `Codable` structs.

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
        false,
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

/// Only a `serde_json::Value` or a string-keyed map of them absorbs arbitrary sibling keys;
/// anything else would silently drop or misplace keys, so generation must fail instead.
#[test]
fn a_flattened_field_that_cannot_absorb_arbitrary_keys_is_rejected() {
    let string_map = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String));
    for ty in [TypeRef::String, TypeRef::Optional(Box::new(TypeRef::Json)), string_map] {
        let mut ty = serde_struct(
            "Merged",
            vec![named_field("kind", TypeRef::String), named_field("rest", ty)],
        );
        ty.fields[1].serde_flatten = true;
        let error = emit(&ty).expect_err("a field that cannot absorb arbitrary keys must not be emitted");
        assert!(
            error.to_string().contains("serde(flatten)"),
            "the diagnostic must name the flatten contract: {error}"
        );
    }
}

fn json_map() -> TypeRef {
    TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json))
}

/// The three shapes a flattened `serde_json::Value` map takes: required beside named fields,
/// optional beside a renamed field, and the only field of its struct.
fn flattened_map_types() -> [TypeDef; 3] {
    let flattened = |name: &str, ty: TypeRef, optional: bool| FieldDef {
        serde_flatten: true,
        serde_skip_serializing_if: true,
        optional,
        ..named_field(name, ty)
    };
    let kind = FieldDef {
        serde_rename: Some("type".to_string()),
        ..named_field("kind", TypeRef::String)
    };
    [
        serde_struct(
            "Problem",
            vec![
                named_field("title", TypeRef::String),
                flattened("extensions", json_map(), false),
            ],
        ),
        serde_struct("Tagged", vec![kind, flattened("rest", json_map(), true)]),
        serde_struct("Bag", vec![flattened("entries", json_map(), false)]),
    ]
}

/// The public struct alone: the FFI conversions after it need the `RustBridge` module.
fn public_struct(ty: &TypeDef) -> String {
    let out = emit(ty).expect("a flattened JSON map is representable");
    let end = out
        .find("// MARK: - Internal FFI conversions")
        .expect("conversion marker");
    out[..end].to_string()
}

#[test]
fn a_flattened_json_map_is_a_json_value_dictionary() {
    let [problem, tagged, _] = flattened_map_types().map(|ty| public_struct(&ty));

    assert!(
        problem.contains("public let extensions: [String: JSONValue]\n"),
        "{problem}"
    );
    assert!(problem.contains("self.extensions = __alef_flattened\n"), "{problem}");
    assert!(tagged.contains("public let rest: [String: JSONValue]?\n"), "{tagged}");
    assert!(tagged.contains("if let __alef_flattened = rest {"), "{tagged}");
}

#[test]
fn flattened_json_maps_round_trip_unknown_sibling_keys_in_swift() {
    let directory = tempfile::tempdir().expect("swift fixture");
    let Ok(swiftc) = which::which_in("swiftc", std::env::var_os("PATH"), directory.path()) else {
        assert!(std::env::var_os("ALEF_REQUIRE_SWIFT").is_none(), "swiftc required");
        return;
    };
    let json_value =
        crate::backends::swift::template_env::render("swift_json_value_type.swift.jinja", crate::alef_context! {});
    let structs: String = flattened_map_types().iter().map(public_struct).collect();
    let main = include_str!("flatten_probe.swift");
    let source = directory.path().join("main.swift");
    std::fs::write(&source, format!("import Foundation\n{json_value}\n{structs}\n{main}")).expect("swift source");
    let binary = directory.path().join("probe");
    let compiled = std::process::Command::new(swiftc)
        .current_dir(directory.path())
        .arg("-warnings-as-errors")
        .arg(&source)
        .arg("-o")
        .arg(&binary)
        .output()
        .expect("run swiftc");
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = std::process::Command::new(binary).output().expect("run probe");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "flattened maps: 9 checks passed\n"
    );
}
