//! Issue #980: a reference page must spell enum variants and optional fields the way the
//! language's own binding declares them, not the way a different language's surface happens to
//! be cased. Each assertion below is derived from the actual generated binding for the same IR:
//! Java emits a nested record named `Formula` for a tagged data enum, Python/Node expose the
//! serde wire discriminator `formula`, and napi declares an optional object property `caption?`.

use super::*;
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, TypeDef};

fn config() -> ResolvedCrateConfig {
    config_from_toml(
        r#"
[workspace]
languages = ["python", "node", "java"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]
"#,
    )
}

fn page<'a>(files: &'a [crate::core::backend::GeneratedFile], slug: &str) -> &'a str {
    &files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with(slug))
        .unwrap_or_else(|| panic!("missing generated page {slug}"))
        .content
}

fn tagged_enum() -> EnumDef {
    EnumDef {
        name: "NodeContent".to_string(),
        rust_path: "mylib::NodeContent".to_string(),
        doc: "A node's content.".to_string(),
        has_serde: true,
        serde_tag: Some("type".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                doc: "Plain text.".to_string(),
                fields: vec![make_field("content", TypeRef::String, false, None)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Formula".to_string(),
                doc: "Formula payload.".to_string(),
                fields: vec![make_field("expression", TypeRef::String, false, None)],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    }
}

fn plain_enum() -> EnumDef {
    EnumDef {
        name: "AnnotationKind".to_string(),
        rust_path: "mylib::AnnotationKind".to_string(),
        doc: "The kind of annotation.".to_string(),
        has_serde: true,
        variants: vec![EnumVariant {
            name: "Formula".to_string(),
            doc: "Formula kind.".to_string(),
            ..EnumVariant::default()
        }],
        ..EnumDef::default()
    }
}

fn options_type() -> TypeDef {
    let mut caption = make_field("caption", TypeRef::String, true, None);
    caption.doc = "Caption text.".to_string();
    let mut max_length = make_field("max_length", TypeRef::Primitive(PrimitiveType::U32), true, None);
    max_length.doc = "Maximum length.".to_string();
    TypeDef {
        name: "CaptionOptions".to_string(),
        rust_path: "mylib::CaptionOptions".to_string(),
        doc: "Options for caption generation.".to_string(),
        has_serde: true,
        fields: vec![make_field("format", TypeRef::String, false, None), caption, max_length],
        ..TypeDef::default()
    }
}

fn fixture() -> ApiSurface {
    ApiSurface {
        types: vec![options_type()],
        enums: vec![tagged_enum(), plain_enum()],
        ..make_minimal_api("0.1.0")
    }
}

#[test]
fn tagged_enum_values_match_each_bindings_own_surface() {
    let api = fixture();
    let files = generate_docs(
        &api,
        &config(),
        &[Language::Python, Language::Node, Language::Java],
        "out",
    )
    .unwrap();

    let java = page(&files, "api-java.md");
    assert!(
        java.contains("| `Formula` | Formula payload. — Fields:"),
        "a Java tagged data enum is a sealed interface whose variants are nested records named \
         after the Rust variant; documenting `FORMULA` names no Java type. got:\n{java}"
    );
    assert!(
        !java.contains("| `FORMULA` | Formula payload"),
        "the Java page must not render the plain-enum constant spelling for a sealed-interface \
         variant. got:\n{java}"
    );
    assert!(
        java.contains("| `FORMULA` | Formula kind. |"),
        "positive control: a plain Java enum still declares a SCREAMING_SNAKE constant. got:\n{java}"
    );

    let python = page(&files, "api-python.md");
    assert!(
        python.contains("| `formula` | Formula payload. — Fields:"),
        "a Python tagged data enum compares its discriminator against serde's wire value \
         (`formula`), not the plain StrEnum member spelling. got:\n{python}"
    );
    assert!(
        !python.contains("| `FORMULA` | Formula payload"),
        "the Python page must not document a discriminator the binding never emits. got:\n{python}"
    );
    assert!(
        python.contains("| `FORMULA` | Formula kind. |"),
        "positive control: a plain Python enum keeps its SCREAMING_SNAKE member. got:\n{python}"
    );

    let typescript = page(&files, "api-typescript.md");
    assert!(
        typescript.contains("| `formula` | Formula payload. — Fields:"),
        "the napi tagged union discriminates on the wire value `formula`, not a member named \
         `Formula`. got:\n{typescript}"
    );
    assert!(
        !typescript.contains("| `Formula` | Formula payload"),
        "the TypeScript page must not document a variant the union does not declare. got:\n{typescript}"
    );
    assert!(
        typescript.contains("| `Formula` | Formula kind. |"),
        "positive control: a plain Node enum declares its members in PascalCase. got:\n{typescript}"
    );
}

#[test]
fn python_untagged_variant_row_has_no_discriminator() {
    let api = ApiSurface {
        enums: vec![EnumDef {
            name: "Block".to_string(),
            rust_path: "mylib::Block".to_string(),
            doc: "A block.".to_string(),
            has_serde: true,
            serde_tag: Some("type".to_string()),
            serde_rename_all: Some("snake_case".to_string()),
            variants: vec![
                EnumVariant {
                    name: "Text".to_string(),
                    doc: "Tagged text.".to_string(),
                    fields: vec![make_field("content", TypeRef::String, false, None)],
                    ..EnumVariant::default()
                },
                EnumVariant {
                    name: "Custom".to_string(),
                    doc: "Bare payload.".to_string(),
                    is_tuple: true,
                    serde_untagged: true,
                    fields: vec![make_field("_0", TypeRef::String, false, None)],
                    ..EnumVariant::default()
                },
            ],
            ..EnumDef::default()
        }],
        ..make_minimal_api("0.1.0")
    };
    let files = generate_docs(&api, &config(), &[Language::Python], "out").unwrap();
    let python = page(&files, "api-python.md");

    assert!(
        python.contains("| `text` | Tagged text. — Fields:"),
        "the tagged sibling still compares against serde's discriminator. got:\n{python}"
    );
    assert!(
        !python.contains("| `custom` |"),
        "a variant with its own `#[serde(untagged)]` has no discriminator, so the page must not \
         advertise one. got:\n{python}"
    );
    assert!(
        python.contains("| `CUSTOM` | Bare payload. — Fields:"),
        "the untagged variant keeps the no-discriminator host label the whole-untagged \
         representation already uses. got:\n{python}"
    );
}

#[test]
fn typescript_tagged_passthrough_enum_rows_use_wire_values() {
    let payload = TypeDef {
        name: "FormulaPayload".to_string(),
        rust_path: "mylib::FormulaPayload".to_string(),
        doc: "Formula payload.".to_string(),
        has_serde: true,
        fields: vec![make_field("expression", TypeRef::String, false, None)],
        ..TypeDef::default()
    };
    let flattened = EnumDef {
        name: "Content".to_string(),
        rust_path: "mylib::Content".to_string(),
        doc: "Flattened content.".to_string(),
        has_serde: true,
        serde_tag: Some("type".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![EnumVariant {
            name: "Formula".to_string(),
            doc: "Formula content.".to_string(),
            is_tuple: true,
            fields: vec![make_field(
                "_0",
                TypeRef::Named("FormulaPayload".to_string()),
                false,
                None,
            )],
            ..EnumVariant::default()
        }],
        ..EnumDef::default()
    };
    let adjacent = EnumDef {
        name: "AdjacentContent".to_string(),
        rust_path: "mylib::AdjacentContent".to_string(),
        doc: "Adjacently tagged content.".to_string(),
        has_serde: true,
        serde_tag: Some("type".to_string()),
        serde_content: Some("data".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        variants: vec![
            EnumVariant {
                name: "Text".to_string(),
                doc: "Text content.".to_string(),
                is_tuple: true,
                fields: vec![make_field("_0", TypeRef::String, false, None)],
                ..EnumVariant::default()
            },
            EnumVariant {
                name: "Count".to_string(),
                doc: "Count content.".to_string(),
                is_tuple: true,
                fields: vec![make_field("_0", TypeRef::Primitive(PrimitiveType::U32), false, None)],
                ..EnumVariant::default()
            },
        ],
        ..EnumDef::default()
    };
    let api = ApiSurface {
        types: vec![payload],
        enums: vec![flattened, adjacent],
        ..make_minimal_api("0.1.0")
    };
    let files = generate_docs(&api, &config(), &[Language::Node], "out").unwrap();
    let typescript = page(&files, "api-typescript.md");

    assert!(
        typescript.contains("| `formula` | Formula content."),
        "a fully flattened internally tagged enum still discriminates on serde's wire value. \
         got:\n{typescript}"
    );
    assert!(
        !typescript.contains("| `Formula` | Formula content."),
        "the flattened enum has no nominal `Formula` member in the emitted union. got:\n{typescript}"
    );
    assert!(
        typescript.contains("| `text` | Text content.") && typescript.contains("| `count` | Count content."),
        "an adjacently tagged content-collision enum also discriminates on wire values. got:\n{typescript}"
    );
    assert!(
        !typescript.contains("| `Text` | Text content.") && !typescript.contains("| `Count` | Count content."),
        "the adjacent enum's variants are not nominal `Text`/`Count` members. got:\n{typescript}"
    );
}

#[test]
fn typescript_optional_property_uses_question_mark_not_a_null_union() {
    let api = fixture();
    let files = generate_docs(&api, &config(), &[Language::Node], "out").unwrap();
    let typescript = page(&files, "api-typescript.md");

    assert!(
        typescript.contains("| `caption?` | `string` | `undefined` | Caption text. |"),
        "napi declares an optional object property `readonly caption?: string`; an omitted \
         property reads as `undefined`, not a required `string | null`. got:\n{typescript}"
    );
    assert!(
        !typescript.contains("`caption` | `string \\| null`"),
        "the TypeScript page must not describe the optional property as a required null union. \
         got:\n{typescript}"
    );
    assert!(
        typescript.contains("| `format` | `string` | — |"),
        "positive control: a required property keeps no `?` marker. got:\n{typescript}"
    );
}
