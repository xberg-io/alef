use super::schema_salt::{SALT_MARKER, extract_salt, layout_digest, salt_dart_content_hash, salt_rust_content_hash};
use crate::core::config::{DartConfig, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..Default::default()
    }
}

fn dto(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("sample::{name}"),
        fields,
        ..Default::default()
    }
}

fn api(types: Vec<TypeDef>, enums: Vec<EnumDef>) -> ApiSurface {
    ApiSurface {
        crate_name: "sample".into(),
        version: "1.0.0".into(),
        types,
        enums,
        ..Default::default()
    }
}

fn config() -> ResolvedCrateConfig {
    ResolvedCrateConfig {
        name: "sample".into(),
        ..Default::default()
    }
}

fn string_field(name: &str) -> FieldDef {
    field(name, TypeRef::String)
}

#[test]
fn identical_surfaces_produce_the_same_digest() {
    let surface = api(
        vec![dto(
            "ExtractInputWithOptions",
            vec![string_field("url"), string_field("format")],
        )],
        vec![],
    );
    assert_eq!(
        layout_digest(&surface, &config()),
        layout_digest(&surface, &config()),
        "a deterministic digest is required for two identical generation runs"
    );
}

#[test]
fn adding_a_field_changes_the_digest() {
    let before = api(vec![dto("ExtractInputWithOptions", vec![string_field("url")])], vec![]);
    let after = api(
        vec![dto(
            "ExtractInputWithOptions",
            vec![string_field("url"), string_field("format")],
        )],
        vec![],
    );
    assert_ne!(
        layout_digest(&before, &config()),
        layout_digest(&after, &config()),
        "adding a DTO field changes the wire layout, so it must change the salt"
    );
}

#[test]
fn field_order_is_codec_relevant_and_changes_the_digest() {
    // FRB's SSE codec encodes and decodes struct fields positionally, so swapping two fields
    // changes the wire layout even though the set of names is unchanged.
    let first = api(
        vec![dto(
            "ExtractInputWithOptions",
            vec![string_field("url"), string_field("format")],
        )],
        vec![],
    );
    let second = api(
        vec![dto(
            "ExtractInputWithOptions",
            vec![string_field("format"), string_field("url")],
        )],
        vec![],
    );
    assert_ne!(
        layout_digest(&first, &config()),
        layout_digest(&second, &config()),
        "field order defines the SSE wire order, so it is part of the layout"
    );
}

#[test]
fn top_level_type_order_is_codec_irrelevant_and_keeps_the_digest() {
    // Each mirror is emitted and encoded independently, so the order of types in the surface
    // cannot change any struct's wire layout.
    let alpha = dto("Alpha", vec![string_field("value")]);
    let beta = dto("Beta", vec![string_field("value")]);
    let first = api(vec![alpha.clone(), beta.clone()], vec![]);
    let second = api(vec![beta, alpha], vec![]);
    assert_eq!(
        layout_digest(&first, &config()),
        layout_digest(&second, &config()),
        "the digest sorts top-level types before hashing"
    );
}

#[test]
fn optionality_is_part_of_the_layout() {
    let required = api(vec![dto("Input", vec![field("format", TypeRef::String)])], vec![]);
    let optional = api(
        vec![dto(
            "Input",
            vec![field("format", TypeRef::Optional(Box::new(TypeRef::String)))],
        )],
        vec![],
    );
    assert_ne!(
        layout_digest(&required, &config()),
        layout_digest(&optional, &config()),
        "Option<T> and T encode differently"
    );
}

#[test]
fn field_name_is_part_of_the_layout() {
    let before = api(vec![dto("Input", vec![string_field("url")])], vec![]);
    let after = api(vec![dto("Input", vec![string_field("source")])], vec![]);
    assert_ne!(
        layout_digest(&before, &config()),
        layout_digest(&after, &config()),
        "a renamed field changes the Dart DTO shape"
    );
}

#[test]
fn opaque_type_field_changes_do_not_change_the_digest() {
    // Opaque types cross the bridge as handles, not as SSR/SSE-encoded data.
    let mut before_type = dto("Engine", vec![string_field("url")]);
    before_type.is_opaque = true;
    let mut after_type = dto("Engine", vec![string_field("url"), string_field("format")]);
    after_type.is_opaque = true;
    assert_eq!(
        layout_digest(&api(vec![before_type], vec![]), &config()),
        layout_digest(&api(vec![after_type], vec![]), &config()),
        "an opaque handle's private fields are not part of the wire layout"
    );
}

#[test]
fn excluded_type_field_changes_do_not_change_the_digest() {
    let mut config = config();
    config.dart = Some(DartConfig {
        exclude_types: vec!["Hidden".into()],
        ..Default::default()
    });
    let before = api(vec![dto("Hidden", vec![string_field("url")])], vec![]);
    let after = api(
        vec![dto("Hidden", vec![string_field("url"), string_field("format")])],
        vec![],
    );
    assert_eq!(
        layout_digest(&before, &config),
        layout_digest(&after, &config),
        "a type excluded from the Dart surface has no wire layout"
    );
}

#[test]
fn enum_variant_payload_changes_change_the_digest() {
    let before = api(
        vec![],
        vec![EnumDef {
            name: "Format".into(),
            rust_path: "sample::Format".into(),
            variants: vec![EnumVariant {
                name: "Pdf".into(),
                fields: vec![string_field("metadata")],
                ..Default::default()
            }],
            ..Default::default()
        }],
    );
    let after = api(
        vec![],
        vec![EnumDef {
            name: "Format".into(),
            rust_path: "sample::Format".into(),
            variants: vec![EnumVariant {
                name: "Pdf".into(),
                fields: vec![string_field("metadata"), string_field("pages")],
                ..Default::default()
            }],
            ..Default::default()
        }],
    );
    assert_ne!(
        layout_digest(&before, &config()),
        layout_digest(&after, &config()),
        "an enum payload is an SSR/SSE-encoded DTO layout"
    );
}

#[test]
fn emitted_facade_carries_the_layout_digest() {
    let surface = api(vec![dto("Input", vec![string_field("url")])], vec![]);
    let config = config();
    let expected = layout_digest(&surface, &config);
    let facade = generated_facade(&surface, &config);
    assert_eq!(
        extract_salt(&facade),
        Some(expected),
        "the post-build step reads this constant back out of the facade"
    );
}

#[test]
fn adding_a_field_changes_the_emitted_facade_digest() {
    let config = config();
    let before = generated_facade(&api(vec![dto("Input", vec![string_field("url")])], vec![]), &config);
    let after = generated_facade(
        &api(
            vec![dto("Input", vec![string_field("url"), string_field("format")])],
            vec![],
        ),
        &config,
    );
    assert_ne!(extract_salt(&before), extract_salt(&after));
}

/// `~keep` is an annotation for alef's own lint pass, never text a consumer reads. Emitting it
/// into the facade makes the internal marker leak into a generated, committed snapshot where it
/// means nothing (and trips the generated-output keep-marker invariant).
#[test]
fn emitted_facade_comment_carries_no_internal_keep_marker() {
    let facade = super::schema_salt::emit_const(7);
    assert!(
        !facade.contains("~keep"),
        "the salt explanation must not leak the internal keep marker: {facade}"
    );
    assert!(
        facade.contains("SaltFrbContentHash"),
        "the explanation itself must survive: {facade}"
    );
}

fn generated_facade(surface: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let files = super::emit(surface, config).expect("the sample surface generates");
    files
        .into_iter()
        .find(|file| file.path.ends_with("src/lib.rs"))
        .expect("the FRB facade is generated")
        .content
}

const FRB_HASH: i32 = -1135786093;

fn rust_hash_file() -> String {
    format!(
        "\n#![allow(unused)]\nflutter_rust_bridge::frb_generated_boilerplate!();\n\
         pub(crate) const FLUTTER_RUST_BRIDGE_CODEGEN_VERSION: &str = \"2.13.0\";\n\
         pub(crate) const FLUTTER_RUST_BRIDGE_CODEGEN_CONTENT_HASH: i32 = {FRB_HASH};\n\
         \n// Section: executor\n"
    )
}

fn dart_hash_file() -> String {
    format!(
        "class RustLibApiImpl {{\n  @override\n  String get codegenVersion => '2.13.0';\n\
         \n  @override\n  int get rustContentHash => {FRB_HASH};\n\n  static const config = 1;\n}}\n"
    )
}

#[test]
fn salting_rust_and_dart_sides_yields_the_same_value() {
    let salt = 12345;
    let rust = salt_rust_content_hash(&rust_hash_file(), salt).expect("the Rust hash line is rewritten");
    let dart = salt_dart_content_hash(&dart_hash_file(), salt).expect("the Dart hash line is rewritten");
    let expected = FRB_HASH ^ salt;
    assert!(rust.contains(&format!("CONTENT_HASH: i32 = {expected};")), "{rust}");
    assert!(dart.contains(&format!("rustContentHash => {expected};")), "{dart}");
    assert!(rust.contains(&format!("{SALT_MARKER} original={FRB_HASH}")));
    assert!(dart.contains(&format!("{SALT_MARKER} original={FRB_HASH}")));
}

#[test]
fn salting_is_idempotent_when_frb_is_skipped() {
    // A rerun without flutter_rust_bridge_codegen sees the marker, recovers the original hash,
    // and produces byte-identical output instead of XOR-ing the salted value again.
    let salt = 12345;
    let rust_once = salt_rust_content_hash(&rust_hash_file(), salt).unwrap();
    let rust_twice = salt_rust_content_hash(&rust_once, salt).unwrap();
    let dart_once = salt_dart_content_hash(&dart_hash_file(), salt).unwrap();
    let dart_twice = salt_dart_content_hash(&dart_once, salt).unwrap();
    assert_eq!(rust_once, rust_twice);
    assert_eq!(dart_once, dart_twice);
}

#[test]
fn resalting_uses_the_preserved_frb_hash() {
    let rust = salt_rust_content_hash(&rust_hash_file(), 1).unwrap();
    let resalted = salt_rust_content_hash(&rust, 2).unwrap();
    let expected = FRB_HASH ^ 2;
    assert!(
        resalted.contains(&format!("CONTENT_HASH: i32 = {expected};")),
        "a changed layout digest must re-salt from the original FRB hash, not from the old salted value: {resalted}"
    );
    assert!(resalted.contains(&format!("{SALT_MARKER} original={FRB_HASH}")));
}
