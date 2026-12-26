//! An assertion must never address a field the first-class Swift struct omits.
//!
//! The binding drops a field whose type cannot be represented as a stored property while keeping
//! the containing type a struct (see `gen_bindings::dto::first_class_field_emitted`). The e2e
//! navigation map must learn the same fact: `result.marker` against `struct Envelope { let label:
//! String }` is a Swift compile error, and the omitted field is not a getter either. This file
//! pins the shared omitted-field set, the filtered navigation edge, and the assertions on the
//! `JSONValue?` that stands in for such a field.
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, TypeDef, TypeRef};
use crate::e2e::config::{CallConfig, E2eConfig};
use crate::e2e::fixture::{Assertion, Fixture};
use std::collections::HashSet;

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

/// `Envelope` is first-class through `label`; `marker` names a type that never becomes a
/// first-class struct, and `citations` is a leaf `Json` array. Both are optional here (the
/// required-field rule would otherwise keep the owner on the opaque alias), and both are omitted.
fn type_defs() -> Vec<TypeDef> {
    vec![
        TypeDef {
            name: "Envelope".to_string(),
            has_serde: true,
            fields: vec![
                field("label", TypeRef::String),
                field(
                    "marker",
                    TypeRef::Optional(Box::new(TypeRef::Named("OpaqueMarker".to_string()))),
                ),
                field(
                    "citations",
                    TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Json)))),
                ),
            ],
            ..TypeDef::default()
        },
        TypeDef {
            name: "OpaqueMarker".to_string(),
            has_serde: true,
            fields: vec![field("payload", TypeRef::Duration)],
            ..TypeDef::default()
        },
    ]
}

fn functions() -> Vec<FunctionDef> {
    vec![FunctionDef {
        name: "make_envelope".to_string(),
        return_type: TypeRef::Named("Envelope".to_string()),
        ..FunctionDef::default()
    }]
}

fn e2e_config() -> E2eConfig {
    let mut e2e_config = E2eConfig::default();
    e2e_config.calls.insert(
        "make_envelope".to_string(),
        CallConfig {
            function: "make_envelope".to_string(),
            result_var: "result".to_string(),
            ..CallConfig::default()
        },
    );
    e2e_config
}

fn render(field: &str) -> String {
    let type_defs = type_defs();
    let functions = functions();
    let e2e_config = e2e_config();
    let call = e2e_config.calls["make_envelope"].clone();
    let map = super::values::build_swift_first_class_map(&type_defs, &[], &e2e_config, &call);
    let fixture = Fixture {
        id: format!("omitted_{field}_smoke"),
        description: "omitted-field navigation smoke".to_string(),
        call: Some("make_envelope".to_string()),
        assertions: vec![Assertion {
            assertion_type: "equals".to_string(),
            field: Some(field.to_string()),
            value: Some(serde_json::Value::String("x".to_string())),
            ..Assertion::default()
        }],
        ..Fixture::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample".into(),
        ..ResolvedCrateConfig::default()
    };
    let mut out = String::new();
    super::test_method::render_test_method(
        &mut out,
        &fixture,
        &e2e_config,
        "make_envelope",
        "result",
        &[],
        false,
        None,
        &map,
        "Sample",
        &config,
        &type_defs,
        &[],
        &functions,
        &[],
    );
    out
}

/// The binding and e2e classifiers must agree that the omitted fields do not demote the owner,
/// so this test is parity on a type that is genuinely first-class.
#[test]
fn the_representable_field_keeps_the_owner_first_class_on_both_sides() {
    let type_defs = type_defs();
    let api = ApiSurface {
        types: type_defs.clone(),
        ..ApiSurface::default()
    };
    let binding_known = crate::backends::swift::gen_bindings::dto::compute_first_class_dto_names(&api, &HashSet::new());
    let binding_first_class: HashSet<String> = type_defs
        .iter()
        .filter(|ty| binding_known.contains(&ty.name))
        .map(|ty| ty.name.clone())
        .collect();

    let e2e_config = e2e_config();
    let call = e2e_config.calls["make_envelope"].clone();
    let map = super::values::build_swift_first_class_map(&type_defs, &[], &e2e_config, &call);

    assert_eq!(
        binding_first_class, map.first_class_types,
        "binding and e2e must agree on the first-class set"
    );
    assert!(
        map.is_first_class(Some("Envelope")),
        "Envelope must stay a struct via label"
    );
    assert!(
        !map.is_first_class(Some("OpaqueMarker")),
        "the Duration-only marker type is not a struct"
    );
}

#[test]
fn the_navigation_map_and_omitted_field_set_drop_both_unrepresentable_fields() {
    let type_defs = type_defs();
    let e2e_config = e2e_config();
    let call = e2e_config.calls["make_envelope"].clone();
    let map = super::values::build_swift_first_class_map(&type_defs, &[], &e2e_config, &call);

    let omitted_fields = super::values::omitted_fields_by_type(&type_defs, &map.first_class_types, &[]);
    let omitted = omitted_fields
        .get("Envelope")
        .expect("Envelope must record its omitted fields");
    assert!(
        omitted.contains("marker"),
        "the opaque Named field is omitted: {omitted:?}"
    );
    assert!(
        omitted.contains("citations"),
        "the Json array field is omitted: {omitted:?}"
    );
    assert!(
        !omitted.contains("label"),
        "the represented scalar must not be recorded as omitted: {omitted:?}"
    );
    assert!(
        map.field_types
            .get("Envelope")
            .is_none_or(|fields| !fields.contains_key("marker")),
        "navigation must not hold an edge into an omitted field: {:?}",
        map.field_types.get("Envelope")
    );
}

/// The struct holds both as `JSONValue?`, so the whole value is asserted and a path into it is not.
#[test]
fn assertions_read_the_stand_in_value_and_skip_paths_into_it() {
    for stand_in in ["marker", "citations"] {
        let out = render(stand_in);
        assert!(
            out.contains(&format!(
                "XCTAssertEqual(result.{stand_in}, try JSONDecoder().decode(JSONValue.self"
            )),
            "`{stand_in}` must be compared as a JSONValue, got:\n{out}"
        );
    }
    let out = render("marker.payload");
    assert!(
        out.contains("skipped: field 'marker.payload' references a field or type excluded from the Swift binding"),
        "{out}"
    );
    assert!(!out.contains("result.marker"), "{out}");
}
