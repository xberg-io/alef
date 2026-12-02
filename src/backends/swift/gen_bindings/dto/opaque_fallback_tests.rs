//! Regression tests for the opaque-fallback path: a field that references a trait or another
//! opaque handle must keep the whole containing type a `RustBridge.X` typealias instead of being
//! skipped or failing generation, while a genuine skippable leaf stays a skipped field.
use super::*;
use crate::backends::swift::gen_bindings::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};

fn swift_config() -> ResolvedCrateConfig {
    let toml_src =
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"test-lib\"\nsources = [\"src/lib.rs\"]\n";
    let cfg: NewAlefConfig = toml::from_str(toml_src).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn generated_swift_module(api: &ApiSurface, marker: &str) -> String {
    let files = SwiftBackend
        .generate_bindings(api, &swift_config())
        .expect("swift generation must succeed");
    files
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "swift"))
        .find(|file| file.content.contains(marker))
        .unwrap_or_else(|| panic!("no emitted Swift file contains {marker:?}"))
        .content
}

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

/// An opaque reference is a different failure from an unrepresentable leaf. A trait handle has no
/// Swift stored-property form either, but dropping the field would make the only handle to the
/// opaque value unreachable, so the whole type must fall back to `RustBridge.X` exactly as it did
/// before field skipping existed — and it must not trip the "no representable fields" bail.
#[test]
fn an_opaque_trait_reference_keeps_the_type_alias_instead_of_failing() {
    let trait_def = TypeDef {
        name: "SampleVisitor".to_string(),
        rust_path: "demo::SampleVisitor".to_string(),
        is_trait: true,
        ..Default::default()
    };
    let visitor_field = TypeRef::Optional(Box::new(TypeRef::Named("SampleVisitor".to_string())));
    let options = serde_struct("SampleOptions", vec![named_field("visitor", visitor_field.clone())]);
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![trait_def, options],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    let classifier = FirstClassClassifier::classify(&api.types, &api.enums, &HashSet::new());
    let recursion = InlineRecursion::new(api.types.iter());
    assert!(
        field_requires_opaque_bridge(&visitor_field, "SampleOptions", &classifier),
        "a `Named` outside the first-class set is an opaque reference"
    );
    assert!(
        !field_requires_opaque_bridge(
            &TypeRef::Vec(Box::new(TypeRef::Named("SampleOptions".to_string()))),
            "SampleOptions",
            &classifier
        ),
        "the owner reached through `Vec` is legal indirection, not an opaque reference"
    );
    assert!(
        !known.contains("SampleOptions"),
        "an opaque reference must keep the type out of the set"
    );
    assert!(
        !can_emit_first_class_struct(&api.types[1], &SwiftMapper, &HashSet::new(), &classifier, &recursion),
        "the type cannot become a struct that drops its only opaque handle"
    );
    assert!(
        !has_no_representable_fields(&api.types[1], &classifier, &recursion),
        "an opaque reference must fall through to the typealias, not fail generation"
    );

    let module = generated_swift_module(&api, "public typealias SampleOptions = RustBridge.SampleOptions");
    assert!(
        module.contains("public typealias SampleOptions = RustBridge.SampleOptions"),
        "the opaque handle must stay reachable through the bridge alias:\n{module}"
    );
}

/// The #988 behaviour must survive: a skippable leaf (`serde_json::Value`) next to a representable
/// field is omitted while the type stays a first-class Codable struct.
#[test]
fn a_string_and_json_struct_stays_first_class_and_skips_the_json_field() {
    let ty = serde_struct(
        "PageMeta",
        vec![
            named_field("url", TypeRef::String),
            named_field("payload", TypeRef::Json),
        ],
    );
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![ty],
        ..Default::default()
    };

    let known = compute_first_class_dto_names(&api, &HashSet::new());
    assert!(
        known.contains("PageMeta"),
        "a skippable leaf must not keep the type out of the first-class set: {known:?}"
    );

    let module = generated_swift_module(&api, "public struct PageMeta");
    assert!(
        module.contains("public struct PageMeta: Codable, Sendable, Hashable"),
        "the type must stay a first-class struct:\n{module}"
    );
    assert!(
        module.contains("public let url: String"),
        "the representable field must survive:\n{module}"
    );
    assert!(
        !module.contains("payload"),
        "the `Json` field must be omitted from every emitted layer:\n{module}"
    );
    assert!(
        !module.contains("public typealias PageMeta = "),
        "a skippable leaf must never alias the whole type:\n{module}"
    );
}
