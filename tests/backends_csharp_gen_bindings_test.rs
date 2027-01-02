// Test module: diagnostic output to stdout/stderr is expected here. ~keep
#![allow(clippy::print_stdout, clippy::print_stderr)]

use alef::backends::csharp::CsharpBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{
    ApiSurface, DefaultValue, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef,
    PrimitiveType, ReceiverKind, TypeDef, TypeRef,
};

/// Whether `dotnet` runs, not merely resolves: a version-manager shim spawns fine then exits
/// non-zero, so a spawn-only check (`.output().is_err()`) would leave the skip below unreachable
/// and fire the assert everywhere the .NET SDK is absent. ~keep
fn dotnet_is_runnable() -> bool {
    std::process::Command::new("dotnet")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

/// Regression: enum XML doc summary used to render on a single line as
/// `/// <summary>/// text/// </summary>` because the jinja `for` loop tags used
/// `{%-` / `-%}` whitespace trimming, eating the newlines after each `///` line.
/// The fix splits the block into three separate `///` lines (and one per doc
/// line + per variant doc line) so the output parses as proper C# XML docs.
#[test]
fn test_enum_doc_summary_emits_separate_lines_for_class_and_variants() {
    let backend = CsharpBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "testlib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "BrowserWait".to_string(),
            rust_path: "testlib::BrowserWait".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "NetworkIdle".to_string(),
                    fields: vec![],
                    doc: "Wait until network activity is idle.".to_string(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Selector".to_string(),
                    fields: vec![],
                    doc: "Wait for a specific CSS selector to appear in the DOM.\nSecond line of variant doc."
                        .to_string(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
            ],
            methods: vec![],
            doc: "Wait strategy for browser page rendering.\nSecond line of enum doc.".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: Some("snake_case".to_string()),
            rename_all_fields: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config("testlib", Some("Testlib"), true);
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generation should succeed");

    let enum_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("BrowserWait.cs"))
        .expect("BrowserWait.cs should be generated");
    let content = &enum_file.content;

    assert!(
        !content.contains("<summary>///"),
        "Concatenated summary/doc-line marker should not appear in enum class doc:\n{content}"
    );
    assert!(
        !content.contains("///</summary>") && !content.contains(".</summary>"),
        "Concatenated doc-line/summary close marker should not appear in enum class doc:\n{content}"
    );
    assert!(
        content.contains("/// <summary>\n/// Wait strategy for browser page rendering.\n/// Second line of enum doc.\n/// </summary>\n"),
        "Enum class doc summary should render across separate lines, one /// per source line:\n{content}"
    );

    assert!(
        content.contains("    /// <summary>\n    /// Wait until network activity is idle.\n    /// </summary>\n"),
        "Variant doc summary (NetworkIdle) should render across separate /// lines:\n{content}"
    );
    assert!(
        content.contains("    /// <summary>\n    /// Wait for a specific CSS selector to appear in the DOM.\n    /// Second line of variant doc.\n    /// </summary>\n"),
        "Multi-line variant doc (Selector) should emit one /// per source line:\n{content}"
    );
}

/// Regression: when two thiserror enums in the same crate declare variants with
/// the same name (e.g. `GraphQLError::ValidationError` and
/// `SchemaError::ValidationError` in sample_router), the C# backend used to emit two
/// `GeneratedFile` entries sharing the same path
/// (`{VariantName}Exception.cs`). The downstream `write_files` step processes
/// the file list with `rayon::par_iter`, so the two payloads racily overwrite
/// each other — if one payload is longer than the other, the truncate-on-open
/// of the second writer happens before the first writer has flushed all its
/// bytes, leaving a tail of stale bytes past the file's logical closing brace.
///
/// The observable symptom is a corrupted file that contains valid content
/// through the closing `}` followed by garbage like
/// `tring message, Exception innerException) : base(message, innerException) { }\n}\n`
/// — a partial suffix of a constructor line from the other variant's payload.
///
/// The fix dedups by class name: the first occurrence wins, subsequent
/// same-named variants are dropped. This test asserts that:
///   1. No two `GeneratedFile` entries share the same path.
///   2. Each emitted exception file is well-formed: ends with a single closing
///      `}` line and contains no constructor signatures without their full
///      `public {ClassName}(` prefix.
#[test]
fn test_duplicate_variant_names_across_error_enums_do_not_corrupt_files() {
    let backend = CsharpBackend;
    let config = make_config("sample_router", Some("SampleRouter"), true);

    let make_variant = |name: &str, doc: &str, is_unit: bool| ErrorVariant {
        doc_hidden: false,
        name: name.to_string(),
        error_code: None,
        message_template: Some(format!("{}: {{0}}", name.to_lowercase())),
        fields: vec![],
        has_source: false,
        has_from: false,
        is_transparent: false,
        is_unit,
        is_tuple: false,
        doc: doc.to_string(),
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "sample_router".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![
            ErrorDef {
                exception_base: None,
                name: "GraphQLError".to_string(),
                rust_path: "sample_router::GraphQLError".to_string(),
                original_rust_path: String::new(),
                variants: vec![
                    make_variant(
                        "ValidationError",
                        "GraphQL validation error\n\nOccurs when a GraphQL query fails schema validation.",
                        false,
                    ),
                    make_variant(
                        "DepthLimitExceeded",
                        "Query depth limit exceeded\n\nOccurs when a GraphQL query exceeds the configured depth limit.",
                        true,
                    ),
                ],
                doc: String::new(),
                methods: vec![],
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
            ErrorDef {
                exception_base: None,
                name: "SchemaError".to_string(),
                rust_path: "sample_router::SchemaError".to_string(),
                original_rust_path: String::new(),
                variants: vec![
                    make_variant("ValidationError", "Configuration validation error", false),
                    make_variant("DepthLimitExceeded", "Depth limit exceeded", false),
                ],
                doc: String::new(),
                methods: vec![],
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
        ],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &config).expect("generate ok");

    let mut seen_paths: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
    for file in &files {
        assert!(
            seen_paths.insert(file.path.clone()),
            "duplicate output path `{}` — two GeneratedFile entries write to the same path and will race in write_files",
            file.path.display()
        );
    }

    for variant_class in ["ValidationErrorException", "DepthLimitExceededException"] {
        let file_name = format!("{variant_class}.cs");
        let file = files
            .iter()
            .find(|f| f.path.file_name().is_some_and(|n| n == file_name.as_str()))
            .unwrap_or_else(|| panic!("must emit {file_name}"));
        let content = &file.content;
        let non_empty_lines: Vec<&str> = content.lines().filter(|l| !l.trim().is_empty()).collect();
        let last = non_empty_lines.last().copied().unwrap_or("");
        assert_eq!(
            last.trim(),
            "}",
            "{file_name} must end with a single `}}` after closing brace — found `{last}`\nfull content:\n{content}"
        );
        let opens = content.matches('{').count();
        let closes = content.matches('}').count();
        assert_eq!(
            opens, closes,
            "{file_name} must have balanced braces (opens={opens}, closes={closes})\ncontent:\n{content}"
        );
        for (idx, line) in content.lines().enumerate() {
            if line.contains(": base(") {
                assert!(
                    line.contains("public "),
                    "{file_name} line {idx} contains `: base(` without the `public ` keyword — \
                     this is the signature of a truncated leftover from a racy write_files pass.\n\
                     line: `{line}`\nfull content:\n{content}"
                );
            }
        }
    }
}

/// Helper: build a ResolvedCrateConfig for C# binding tests.
///
/// - `crate_name`: the crate name (e.g. `"test"`, `"sample_crate"`)
/// - `namespace`: optional C# namespace override (e.g. `Some("SampleCrate")`)
/// - `with_ffi`: whether to include FFI config (sets `ffi.prefix = crate_name`)
fn make_config(crate_name: &str, namespace: Option<&str>, with_ffi: bool) -> ResolvedCrateConfig {
    let ns_line = match namespace {
        Some(ns) => format!("namespace = \"{ns}\"\n"),
        None => String::new(),
    };
    let ffi_section = if with_ffi {
        format!("[crates.ffi]\nprefix = \"{crate_name}\"\nerror_style = \"last_error\"\n")
    } else {
        String::new()
    };
    let toml_str = format!(
        "[workspace]\nlanguages = [\"csharp\"]\n[[crates]]\nname = \"{crate_name}\"\nsources = [\"src/lib.rs\"]\n[crates.csharp]\n{ns_line}{ffi_section}",
    );
    let cfg: NewAlefConfig = toml::from_str(&toml_str).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn make_test_config_with_ffi_excludes(excluded_type: &str) -> ResolvedCrateConfig {
    let toml_str = format!(
        r#"
[workspace]
languages = ["csharp", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"
exclude_types = ["{excluded_type}"]

[crates.csharp]
namespace = "Test"
"#,
    );
    let cfg: NewAlefConfig = toml::from_str(&toml_str).unwrap();
    cfg.resolve().unwrap().remove(0)
}

/// Helper: build a minimal ResolvedCrateConfig with a CSharp config for crate named "test".
fn minimal_csharp_config(crate_name: &str) -> ResolvedCrateConfig {
    make_config(crate_name, Some("Test"), true)
}

/// Regression (Defect 1): the generated package must ship `DurationMillisJsonConverter.cs`
/// whenever any type has a `Duration` field — that converter is what makes the millisecond
/// `ulong`/`ulong?` property round-trip against Rust's `{"secs":...,"nanos":...}` wire shape.
#[test]
fn test_duration_millis_converter_file_emitted_when_duration_field_exists() {
    let backend = CsharpBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "RateLimitConfig".to_string(),
            rust_path: "test::RateLimitConfig".to_string(),
            original_rust_path: String::new(),
            has_default: true,
            fields: vec![FieldDef {
                version: Default::default(),
                name: "window".to_string(),
                ty: TypeRef::Duration,
                optional: false,
                default: None,
                typed_default: Some(DefaultValue::Empty),
                doc: String::new(),
                sanitized: false,
                is_boxed: false,
                type_rust_path: None,
                cfg: None,
                core_wrapper: alef::core::ir::CoreWrapper::None,
                vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
                newtype_wrapper: None,
                is_set: false,
                serde_rename: None,
                serde_flatten: false,
                serde_with: None,
                serde_skip_serializing_if: false,
                serde_skip: false,
                sensitive: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                original_type: None,
                ..Default::default()
            }],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: String::new(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = minimal_csharp_config("test");
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generation should succeed");

    let converter_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("DurationMillisJsonConverter.cs"));
    assert!(
        converter_file.is_some(),
        "expected DurationMillisJsonConverter.cs to be generated when a Duration field exists"
    );
    let content = &converter_file.unwrap().content;
    assert!(content.contains("class DurationMillisJsonConverter : JsonConverter<ulong>"));
    assert!(content.contains("class NullableDurationMillisJsonConverter : JsonConverter<ulong?>"));
}

/// B5: Every generated `.cs` file must use file-scoped namespace syntax (`namespace Foo;`),
/// not block-scoped (`namespace Foo { ... }`).
#[test]
fn test_file_scoped_namespace_emitted() {
    let backend = CsharpBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config("test", Some("MyNs"), false);
    let files = backend.generate_bindings(&api, &config).unwrap();
    let cs_files: Vec<_> = files
        .iter()
        .filter(|f| f.path.extension().and_then(|e| e.to_str()) == Some("cs"))
        .collect();
    assert!(!cs_files.is_empty(), "At least one .cs file should be generated");
    for file in &cs_files {
        assert!(
            file.content.contains("namespace MyNs;"),
            "File {} must use file-scoped namespace 'namespace MyNs;'; got:\n{}",
            file.path.display(),
            file.content
        );
        assert!(
            !file.content.contains("namespace MyNs {"),
            "File {} must NOT use block-scoped namespace; got:\n{}",
            file.path.display(),
            file.content
        );
    }
}

fn extraction_shaped_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn extraction_shaped_record(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test::{name}"),
        fields,
        is_clone: true,
        has_serde: true,
        ..Default::default()
    }
}

fn extraction_shaped_api() -> ApiSurface {
    ApiSurface {
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            extraction_shaped_record(
                "ExtractionResult",
                vec![
                    extraction_shaped_field("content", TypeRef::Bytes, false),
                    extraction_shaped_field("mime_type", TypeRef::String, false),
                    extraction_shaped_field("document", TypeRef::Named("ExtractedDocument".to_string()), false),
                    extraction_shaped_field(
                        "images",
                        TypeRef::Vec(Box::new(TypeRef::Named("ExtractedImage".to_string()))),
                        true,
                    ),
                    extraction_shaped_field("metadata", TypeRef::Named("Metadata".to_string()), false),
                ],
            ),
            extraction_shaped_record(
                "ExtractedDocument",
                vec![
                    extraction_shaped_field("content", TypeRef::Bytes, false),
                    extraction_shaped_field(
                        "images",
                        TypeRef::Vec(Box::new(TypeRef::Named("ExtractedImage".to_string()))),
                        false,
                    ),
                ],
            ),
            extraction_shaped_record(
                "ExtractedImage",
                vec![
                    extraction_shaped_field("data", TypeRef::Bytes, false),
                    extraction_shaped_field("mime_type", TypeRef::String, false),
                    extraction_shaped_field("thumbnail", TypeRef::Bytes, true),
                    extraction_shaped_field("is_primary", TypeRef::Primitive(PrimitiveType::Bool), true),
                ],
            ),
            extraction_shaped_record(
                "Metadata",
                vec![extraction_shaped_field("title", TypeRef::String, false)],
            ),
        ],
        functions: vec![FunctionDef {
            name: "extract".to_string(),
            rust_path: "test::extract".to_string(),
            return_type: TypeRef::Named("ExtractionResult".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn generated_file<'a>(files: &'a [alef::core::backend::GeneratedFile], suffix: &str) -> &'a str {
    files
        .iter()
        .find(|file| file.path.ends_with(suffix))
        .unwrap_or_else(|| panic!("missing generated file ending in {suffix}"))
        .content
        .as_str()
}

#[path = "backends_csharp_gen_bindings/cfg_gate.rs"]
mod cfg_gate;
#[path = "backends_csharp_gen_bindings/error_dispatch.rs"]
mod error_dispatch;

#[path = "backends_csharp_gen_bindings_test/cases_1.rs"]
mod cases_1;

#[path = "backends_csharp_gen_bindings_test/cases_2.rs"]
mod cases_2;

#[path = "backends_csharp_gen_bindings_test/cases_3.rs"]
mod cases_3;

#[path = "backends_csharp_gen_bindings_test/cases_4.rs"]
mod cases_4;

#[path = "backends_csharp_gen_bindings_test/cases_5.rs"]
mod cases_5;

#[path = "backends_csharp_gen_bindings_test/cases_6.rs"]
mod cases_6;
