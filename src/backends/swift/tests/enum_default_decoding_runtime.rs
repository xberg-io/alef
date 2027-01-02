//! GH#1616: a `#[serde(default)]` enum field may be absent from the JSON, so the Swift decoder
//! fills it with the variant Rust would. The same holds for every other defaulted field Swift can
//! spell.

use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;
use crate::core::ir::{ApiSurface, DefaultValue, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef};
use crate::test_support::{spawn_from_stable_dir, toolchain};

fn variant(name: &str, is_default: bool) -> EnumVariant {
    EnumVariant {
        name: name.into(),
        is_default,
        ..Default::default()
    }
}

fn enum_field(name: &str, enum_name: &str, default_variant: &str, bare_serde_default: bool) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty: TypeRef::Named(enum_name.into()),
        default: bare_serde_default.then(|| "/* serde(default) */".into()),
        typed_default: Some(DefaultValue::EnumVariant(default_variant.into())),
        ..Default::default()
    }
}

fn sample_api() -> ApiSurface {
    let mut payload = variant("Level", false);
    payload.fields = vec![FieldDef {
        name: "_0".into(),
        ty: TypeRef::String,
        ..Default::default()
    }];
    payload.is_tuple = true;
    let enums = [
        ("Kind", vec![variant("Heading", false), variant("Unknown", true)]),
        ("Format", vec![variant("Native", true), payload]),
    ]
    .map(|(name, variants)| EnumDef {
        name: name.into(),
        rust_path: format!("sample::{name}"),
        has_serde: true,
        has_default: true,
        serde_rename_all: Some("snake_case".into()),
        variants,
        ..Default::default()
    });
    let chunk = TypeDef {
        name: "Chunk".into(),
        rust_path: "sample::Chunk".into(),
        has_serde: true,
        fields: vec![
            FieldDef {
                name: "content".into(),
                ty: TypeRef::String,
                ..Default::default()
            },
            // The owner's `impl Default` picks `Heading`; serde's field default does not.
            enum_field("kind", "Kind", "Heading", true),
            enum_field("format", "Format", "Native", true),
        ],
        ..Default::default()
    };
    // `#[serde(default)]` on the container takes the value from the owner's `impl Default`.
    let options = TypeDef {
        name: "Options".into(),
        rust_path: "sample::Options".into(),
        has_serde: true,
        has_default: true,
        serde_container_default: true,
        fields: vec![enum_field("kind", "Kind", "Heading", false)],
        ..Default::default()
    };
    let bare = |name: &str, ty: TypeRef, owner_default: Option<DefaultValue>| FieldDef {
        name: name.into(),
        ty,
        default: Some("/* serde(default) */".into()),
        typed_default: owner_default.or(Some(DefaultValue::Empty)),
        ..Default::default()
    };
    // The owner's `impl Default` says 9 and "owner"; an omitted key gets what serde gives it.
    let mut settings = TypeDef {
        name: "Settings".into(),
        rust_path: "sample::Settings".into(),
        has_serde: true,
        has_default: true,
        fields: vec![
            bare("initial", TypeRef::Char, None),
            bare("root", TypeRef::Path, None),
            bare("extra", TypeRef::Json, None),
            bare("wait", TypeRef::Duration, None),
            bare(
                "level",
                TypeRef::Primitive(PrimitiveType::U32),
                Some(DefaultValue::IntLiteral(9)),
            ),
            FieldDef {
                name: "retries".into(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                default: Some("serde(default = \"three\")".into()),
                typed_default: Some(DefaultValue::IntLiteral(9)),
                ..Default::default()
            },
            FieldDef {
                name: "mode".into(),
                ty: TypeRef::Named("Kind".into()),
                default: Some("serde(default = \"heading\")".into()),
                typed_default: Some(DefaultValue::FunctionCall("heading".into())),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    settings.serde_deserialization.path_default_values = [
        ("retries".to_string(), DefaultValue::IntLiteral(3)),
        ("mode".to_string(), DefaultValue::EnumVariant("Heading".into())),
    ]
    .into();
    // `Default` picks values the memberwise initializer cannot default to.
    let required = |name: &str, ty: TypeRef, value: DefaultValue| FieldDef {
        name: name.into(),
        ty,
        typed_default: Some(value),
        ..Default::default()
    };
    let limits = TypeDef {
        name: "Limits".into(),
        rust_path: "sample::Limits".into(),
        has_serde: true,
        has_default: true,
        serde_rename_all: Some("camelCase".into()),
        fields: vec![
            required(
                "max_depth",
                TypeRef::Primitive(PrimitiveType::U32),
                DefaultValue::IntLiteral(5),
            ),
            required("label", TypeRef::String, DefaultValue::StringLiteral("a \"b\"#".into())),
            required(
                "kind",
                TypeRef::Named("Kind".into()),
                DefaultValue::EnumVariant("Heading".into()),
            ),
            required("flags", TypeRef::Named("Flags".into()), DefaultValue::Empty),
        ],
        ..Default::default()
    };
    let mut flags = TypeDef {
        name: "Flags".into(),
        rust_path: "sample::Flags".into(),
        has_serde: true,
        has_default: true,
        fields: vec![
            required("enabled", TypeRef::Primitive(PrimitiveType::Bool), DefaultValue::Empty),
            required("kind", TypeRef::Named("Kind".into()), DefaultValue::Empty),
        ],
        ..Default::default()
    };
    flags.serde_deserialization.derived_default = true;
    let holder = TypeDef {
        name: "Holder".into(),
        rust_path: "sample::Holder".into(),
        has_serde: true,
        fields: vec![bare("limits", TypeRef::Named("Limits".into()), None)],
        ..Default::default()
    };
    ApiSurface {
        crate_name: "sample".into(),
        enums: enums.to_vec(),
        types: vec![chunk, options, settings, limits, flags, holder],
        ..Default::default()
    }
}

/// The declaration starting at `marker`, through its closing brace.
fn declaration<'a>(source: &'a str, marker: &str) -> &'a str {
    let start = source
        .find(marker)
        .unwrap_or_else(|| panic!("no `{marker}` in:\n{source}"));
    let opening = start + source[start..].find('{').expect("declaration body");
    let mut depth = 0;
    for (offset, character) in source[opening..].char_indices() {
        match character {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return &source[start..=opening + offset];
        }
    }
    panic!("unterminated generated declaration");
}

fn generated_program() -> String {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("config");
    let files = SwiftBackend
        .generate_bindings(&sample_api(), &config.resolve().expect("resolved")[0])
        .expect("bindings");
    let source = &files
        .iter()
        .find(|file| file.content.contains("public struct Chunk:"))
        .expect("Swift source")
        .content;
    let mut program = String::from("import Foundation\n");
    for marker in [
        "public enum Kind:",
        "public enum Format:",
        "public struct Chunk:",
        "public struct Options:",
        "public struct Settings:",
        "public struct Limits:",
        "public struct Flags:",
        "public struct Holder:",
        "public enum JSONValue:",
    ] {
        program.push_str(declaration(source, marker));
        program.push('\n');
    }
    program.push_str(
        r##"
let chunk = try JSONDecoder().decode(Chunk.self, from: Data(#"{"content":"x"}"#.utf8))
print(chunk.kind == .unknown, chunk.format == .native)
let options = try JSONDecoder().decode(Options.self, from: Data("{}".utf8))
print(options.kind == .heading)
let settings = try JSONDecoder().decode(Settings.self, from: Data("{}".utf8))
print(settings.initial == nil, settings.root == nil, settings.extra == .null, settings.wait == nil)
print(settings.level, settings.retries, settings.mode == .heading)
let holder = try JSONDecoder().decode(Holder.self, from: Data("{}".utf8))
print(holder.limits.maxDepth, holder.limits.label, holder.limits.kind == .heading)
print(holder.limits.flags.enabled, holder.limits.flags.kind == .unknown)
"##,
    );
    program
}

#[test]
fn should_decode_a_document_that_omits_defaulted_enum_fields() {
    let program = generated_program();
    let Some(swift) = toolchain::SWIFT.open() else { return };
    let directory = tempfile::tempdir().expect("tempdir");
    let path = directory.path().join("probe.swift");
    std::fs::write(&path, &program).expect("probe written");
    let output = spawn_from_stable_dir(swift).arg(path).output().expect("swift ran");
    assert!(
        output.status.success(),
        "{}\n{program}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true true\ntrue\ntrue true true true\n0 3 true\n5 a \"b\"# true\nfalse true\n"
    );
}
