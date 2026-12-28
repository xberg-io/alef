//! NAPI tagged-enum conversion coverage, split from tests.rs.

use super::tests::*;
use super::{
    apply_napi_case, gen_enum, is_adjacent_content_collision_enum, is_fully_flattened_internal_enum,
    is_json_passthrough_data_enum, is_tagged_data_enum, is_variant_untagged_string_enum, string_enum_js_values,
};
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};

#[test]
fn default_tagged_data_enum_preserves_custom_string_variant_payload_round_trip() {
    let e = EnumDef {
        is_non_exhaustive: false,
        is_clone: false,
        name: "FormatMetadata".to_string(),
        rust_path: "demo::FormatMetadata".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Pdf".to_string(),
                fields: vec![],
                doc: String::new(),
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
                name: "Custom".to_string(),
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: true,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
        ],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        has_default: false,
        serde_content: None,
        serde_tag: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
    };

    let output = gen_enum(&e, "Js", true, "", None, &[]);
    assert!(
        output.contains("pub struct JsFormatMetadata"),
        "a payload-carrying default-tagged enum must become a tagged object struct, \
         not a #[napi(string_enum)]; got:\n{output}"
    );
    assert!(
        output.contains("pub custom: Option<String>"),
        "the Custom(String) payload field must survive on the binding struct; got:\n{output}"
    );
    assert!(
        !output.contains("#[napi(string_enum"),
        "a data-carrying enum must not be emitted as a #[napi(string_enum)]; got:\n{output}"
    );

    let struct_names: ahash::AHashSet<String> = ahash::AHashSet::new();

    // config/input direction: JS object -> core enum.
    let binding_to_core = crate::backends::napi::gen_bindings::methods::gen_tagged_enum_binding_to_core(
        &e,
        "demo",
        "Js",
        &struct_names,
        &[],
        None,
        &Default::default(),
    );
    assert!(
        binding_to_core.contains(r#""Custom" => Self::Custom(val.custom.unwrap_or_default())"#),
        "binding-to-core conversion must forward the Custom payload, not discard it; got:\n{binding_to_core}"
    );

    // result/output direction: core enum -> JS object.
    let core_to_binding = crate::backends::napi::gen_bindings::methods::gen_tagged_enum_core_to_binding(
        &e,
        "demo",
        "Js",
        &struct_names,
        None,
        (&[], None),
    );
    assert!(
        core_to_binding.contains(
            r#"demo::FormatMetadata::Custom(custom) => Self { type_tag: "Custom".to_string(), custom: Some(custom) }"#
        ),
        "core-to-binding conversion must forward the Custom payload, not discard it; got:\n{core_to_binding}"
    );
}

/// Regression: a *variant-level* `#[serde(untagged)]` (e.g. `OutputFormat::Custom(String)`
/// alongside plain unit variants `Plain`, `Markdown`, ...) must NOT route through the
/// tagged-object emitter the way `default_tagged_data_enum_preserves_custom_string_variant_payload_round_trip`
/// above proves for an ordinary (non-untagged) data variant. Serde serializes an untagged
/// variant as its own bare payload with no discriminant at all -- for `Custom(String)` that is
/// just the raw string -- so `{ "type": "custom", "custom": "..." }` would be wrong on the wire.
/// `is_tagged_data_enum` must say false and `is_variant_untagged_string_enum` must say true,
/// routing `gen_enum` to the same `serde_json::Value` passthrough wrapper a container-level
/// `#[serde(untagged)]` enum uses. ~keep
#[test]
fn variant_level_untagged_data_variant_is_not_tagged_object() {
    let e = EnumDef {
        name: "OutputFormat".to_string(),
        rust_path: "demo::OutputFormat".to_string(),
        variants: vec![
            EnumVariant {
                name: "Plain".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Markdown".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                is_tuple: true,
                fields: vec![FieldDef {
                    name: "_0".to_string(),
                    ty: TypeRef::String,
                    ..Default::default()
                }],
                serde_untagged: true,
                ..Default::default()
            },
        ],
        serde_rename_all: Some("lowercase".to_string()),
        has_serde: true,
        ..Default::default()
    };

    assert!(
        !is_tagged_data_enum(&e, &[]),
        "a data variant that opts out via its own #[serde(untagged)] must not force the tagged-object shape"
    );
    assert!(
        is_variant_untagged_string_enum(&e),
        "every data-carrying variant here is serde_untagged, so this must be claimed as a variant-untagged string enum"
    );

    let output = gen_enum(&e, "Js", true, "", None, &[]);
    assert!(
        output.contains("pub struct JsOutputFormat(pub serde_json::Value)"),
        "must route through the JSON passthrough wrapper, not #[napi(string_enum)] or a tagged object; got:\n{output}"
    );
    assert!(
        !output.contains("#[napi(string_enum"),
        "a data-carrying enum must never be emitted as #[napi(string_enum)] (it can only hold unit variants); got:\n{output}"
    );
    assert!(
        !output.contains("pub struct JsOutputFormat {"),
        "must not be emitted as a tagged-object struct; got:\n{output}"
    );
}

/// A default-tagged enum with no data-carrying variants at all (every variant unit) is
/// unaffected by variant-level untagged handling: `is_variant_untagged_string_enum` requires at
/// least one data-carrying variant, so a plain enum keeps going through the ordinary
/// `#[napi(string_enum)]` path. ~keep
#[test]
fn unit_only_enum_is_not_variant_untagged_string_enum() {
    let e = make_simple_enum("Status", &["Active", "Inactive"]);
    assert!(!is_variant_untagged_string_enum(&e));
    assert!(!is_tagged_data_enum(&e, &[]));

    let output = gen_enum(&e, "Js", false, "", None, &[]);
    assert!(output.contains("#[napi(string_enum"));
}

/// `apply_napi_case` must derive its output from `convert_case` — the exact crate and
/// algorithm `napi-derive-backend` uses to compute a `#[napi(string_enum)]` variant's
/// runtime wire string — rather than reimplementing the transform with a different case
/// library. Comparing against `convert_case::Casing::to_case` directly (the canonical
/// oracle, not a hard-coded literal) is what would have caught alef using `heck` instead:
/// `heck` and `convert_case` agree on letter-only identifiers but diverge on any name with
/// a letter-to-digit boundary, e.g. `Bm25`.
#[test]
fn apply_napi_case_matches_convert_case_for_every_supported_case() {
    use convert_case::{Case, Casing};

    let cases: &[(&str, Case)] = &[
        ("snake_case", Case::Snake),
        ("camelCase", Case::Camel),
        ("kebab-case", Case::Kebab),
        ("UPPER_SNAKE", Case::UpperSnake),
        ("lowercase", Case::Flat),
        ("UPPERCASE", Case::UpperFlat),
        ("PascalCase", Case::Pascal),
    ];
    let names = [
        "Bm25",
        "Utf8",
        "Sha256",
        "Md5",
        "Bfs",
        "BestFirst",
        "HttpV2Client",
        "_Reserved",
        "__Private",
    ];

    for (napi_case, canonical_case) in cases {
        for name in names {
            let actual = apply_napi_case(name, Some(napi_case));
            let expected = name.trim_start_matches('_').to_case(*canonical_case);
            assert_eq!(
                actual, expected,
                "apply_napi_case({name:?}, {napi_case:?}) = {actual:?}, but convert_case \
                 (napi-rs's own algorithm) gives {expected:?}"
            );
        }
    }
}

/// Regression test: a single-variant `#[napi(string_enum = "snake_case")]` enum whose lone
/// variant name has a letter-to-digit boundary (e.g. a
/// `Bm25` variant) must report the wire value napi-rs's own macro actually
/// emits at runtime (`"bm_25"`), not the value `heck::ToSnakeCase` would compute
/// (`"bm25"`). Before this fix, `string_enum_js_values` fed `"bm25"` into the generated
/// `ts_type` union literal, so TypeScript accepted a string the Rust `FromNapiValue`
/// conversion rejected at runtime.
#[test]
fn string_enum_js_values_matches_napi_runtime_wire_value_for_digit_boundary_variant() {
    let enum_def = EnumDef {
        name: "ContentFilterKind".to_string(),
        rust_path: "test::ContentFilterKind".to_string(),
        variants: vec![EnumVariant {
            name: "Bm25".to_string(),
            ..Default::default()
        }],
        serde_rename_all: Some("snake_case".to_string()),
        ..Default::default()
    };

    let values = string_enum_js_values(&enum_def, true, None, &[]).expect("plain string enum must yield wire values");

    assert_eq!(
        values,
        vec!["bm_25".to_string()],
        "napi-rs's convert_case-based macro emits \"bm_25\" for variant Bm25 under snake_case; \
         alef must report the same value or the generated ts_type literal accepts a string Rust rejects"
    );
}

/// alef #536's shape reproduced at the wrapper-declaration level: a HOST-owned cfg-gated variant
/// (`rust_path` rooted in the same crate as `core_import`) must carry the identical `#[cfg(...)]`
/// on the wrapper's OWN declaration that `codegen::conversions::gen_enum_from_*_cfg` already
/// attaches to its conversion arm (see `enum_cfg_gate_tests.rs`), or the two disagree about
/// whether the variant exists the moment the feature is off from the wrapper's own point of view.
/// Load-bearing gating: with the feature always compiled in (no `cfg` at all, or a fixture that
/// never gates any variant), the wrapper declaration and the arm would trivially agree regardless
/// of this fix, so this could not catch the defect. ~keep
#[test]
fn gen_enum_attaches_host_cfg_guard_to_wrapper_declaration() {
    let enum_def = EnumDef {
        name: "RenderMode".to_string(),
        rust_path: "core_crate::RenderMode".to_string(),
        variants: vec![
            EnumVariant {
                name: "Fast".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Extended".to_string(),
                cfg: Some(r#"feature = "extended-mode""#.to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let output = gen_enum(&enum_def, "Js", true, "core_crate", None, &[]);

    assert!(
        output.contains("#[cfg(feature = \"extended-mode\")]\n    Extended,"),
        "the host-owned cfg-gated variant's declaration must carry the identical #[cfg(...)] its \
         conversion arm carries, got:\n{output}"
    );
}

/// alef #534's shape reproduced at the wrapper-declaration level: a FOREIGN-crate cfg-gated
/// variant whose gating feature this binding's OWN configured feature set proves is off must not
/// appear in the generated public JS enum at all -- a shipped library that can never produce the
/// variant must not advertise it. Load-bearing gating: `Extra`'s feature is deliberately absent
/// from `configured_features` below, mirroring a consumer dependency declared with
/// `default-features = false` and the gating feature never turned back on; a fixture with every
/// feature enabled cannot reproduce this, since the variant would then be legitimately reachable. ~keep
#[test]
fn gen_enum_drops_foreign_variant_proven_unreachable_by_configured_features() {
    let enum_def = EnumDef {
        name: "RoutingStrategy".to_string(),
        rust_path: "dep_crate::RoutingStrategy".to_string(),
        variants: vec![
            EnumVariant {
                name: "Primary".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Secondary".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Extra".to_string(),
                cfg: Some(r#"feature = "extra-tier""#.to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let configured: std::collections::HashSet<&str> = ["other-feature"].into_iter().collect();

    let output = gen_enum(&enum_def, "Js", true, "core_crate", Some(&configured), &[]);

    assert!(
        !output.contains("Extra"),
        "a provably unreachable variant must not appear at all, got:\n{output}"
    );
    assert!(
        output.contains("Primary,"),
        "still-reachable variants must remain, got:\n{output}"
    );
    assert!(
        output.contains("Secondary,"),
        "still-reachable variants must remain, got:\n{output}"
    );
}

/// Positive control for the test above: when the configured feature set does NOT rule the gate
/// out (here, the feature is explicitly requested, mirroring a consumer who enabled it), the
/// variant remains declared -- alef cannot safely omit a foreign-crate variant it cannot prove
/// absent, since Cargo feature unification could still turn the dependency's feature on some way
/// alef's static configuration read cannot observe. Same fixture as the test above except for the
/// configured feature list. ~keep
#[test]
fn gen_enum_keeps_foreign_variant_not_ruled_out_by_configured_features() {
    let enum_def = EnumDef {
        name: "RoutingStrategy".to_string(),
        rust_path: "dep_crate::RoutingStrategy".to_string(),
        variants: vec![
            EnumVariant {
                name: "Primary".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Extra".to_string(),
                cfg: Some(r#"feature = "extra-tier""#.to_string()),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let configured: std::collections::HashSet<&str> = ["extra-tier"].into_iter().collect();

    let output = gen_enum(&enum_def, "Js", true, "core_crate", Some(&configured), &[]);

    assert!(
        output.contains("Extra,"),
        "a variant the configured features do not rule out must stay declared, got:\n{output}"
    );
}

/// Regression: a tagged enum's synthesized `impl Default` must set the tag field to a REAL
/// variant's wire value, not an empty string -- `String::new()` is not a valid discriminant
/// for any variant, so `Default::default()` on the generated type used to produce a value
/// nothing could deserialize. This fixture's `#[default]` variant (`Retry`) is neither first
/// nor last, so a fix that only special-cased the first or last declared variant would still
/// fail this assertion. ~keep
#[test]
fn gen_tagged_enum_default_impl_uses_the_default_variants_wire_value() {
    let enum_def = EnumDef {
        name: "Outcome".to_string(),
        rust_path: "test::Outcome".to_string(),
        serde_tag: Some("kind".to_string()),
        has_serde: true,
        variants: vec![
            EnumVariant {
                name: "Success".to_string(),
                ..Default::default()
            },
            EnumVariant {
                name: "Retry".to_string(),
                is_default: true,
                ..Default::default()
            },
            EnumVariant {
                name: "Failure".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let output = gen_enum(&enum_def, "Js", true, "test_core", None, &[]);

    let expected_default_impl = "impl Default for JsOutcome {\n    \
        fn default() -> Self { Self { kind_tag: \"Retry\".to_string(),  } }\n\
        }";
    assert!(
        output.contains(expected_default_impl),
        "expected the exact Default impl to use the #[default] variant's wire value \"Retry\", got:\n{output}"
    );
    assert!(
        !output.contains("String::new()"),
        "the tag field must never default to an empty string -- it is not a valid variant, got:\n{output}"
    );
}

/// A `FormatMetadata`-shaped fixture: `#[serde(tag = "format_type")]` with a single-tuple
/// variant wrapping a Named struct (`Excel(ExcelMetadata)`). Serde's internal tagging flattens
/// `ExcelMetadata`'s own fields onto the wire object as siblings of the tag --
/// `{"format_type":"excel","sheet_count":2,"sheet_names":["Q1"]}` -- never nests them under an
/// `"excel"` key.
fn format_metadata_like_enum() -> EnumDef {
    EnumDef {
        name: "FormatMetadata".to_string(),
        rust_path: "test::FormatMetadata".to_string(),
        serde_tag: Some("format_type".to_string()),
        serde_rename_all: Some("snake_case".to_string()),
        has_serde: true,
        variants: vec![EnumVariant {
            name: "Excel".to_string(),
            is_tuple: true,
            fields: vec![FieldDef {
                name: "_0".to_string(),
                ty: TypeRef::Named("ExcelMetadata".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn excel_metadata_type_def() -> crate::core::ir::TypeDef {
    crate::core::ir::TypeDef {
        name: "ExcelMetadata".to_string(),
        rust_path: "test::ExcelMetadata".to_string(),
        fields: vec![
            FieldDef {
                name: "sheet_count".to_string(),
                ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
                optional: true,
                ..Default::default()
            },
            FieldDef {
                name: "sheet_names".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::String)),
                optional: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

/// The defect this task fixes: when `types` resolves the wrapped struct, the compiled napi
/// object struct must expose `ExcelMetadata`'s OWN fields directly (`sheet_count`,
/// `sheet_names`), not a nested `excel: Option<JsExcelMetadata>` property -- matching the real
/// serde wire instead of a nominal per-variant union.
#[test]
fn gen_tagged_enum_flattens_single_tuple_named_variant_when_type_resolves() {
    // A MIXED enum on purpose: `Excel` flattens, the struct variant `Text` cannot, so
    // `is_fully_flattened_internal_enum` is false and the enum keeps the nominal
    // `#[napi(object)]` struct. That is the only routing under which per-variant flattening is
    // still observable -- an enum whose every data variant flattens now goes to the JSON
    // passthrough wrapper instead, so building this fixture from the single-variant enum would
    // silently stop testing the flattening it exists to pin. ~keep
    let mut enum_def = format_metadata_like_enum();
    enum_def.variants.push(EnumVariant {
        name: "Text".to_string(),
        fields: vec![FieldDef {
            name: "line_count".to_string(),
            ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
            ..Default::default()
        }],
        ..Default::default()
    });
    let types = [excel_metadata_type_def()];

    let output = gen_enum(&enum_def, "Js", true, "test_core", None, &types);

    assert!(
        output.contains("pub sheet_count: Option<u32>,"),
        "the wrapped struct's own field must be flattened onto the tagged-object struct, got:\n{output}"
    );
    assert!(
        output.contains("#[napi(js_name = \"sheetCount\")]"),
        "the flattened field must camelCase its JS name like every other napi field, got:\n{output}"
    );
    assert!(
        !output.contains("excel: Option<JsExcelMetadata>"),
        "a resolved single-tuple-Named variant must not keep the old nested field, got:\n{output}"
    );
}

/// Negative control for the fallback path: when `types` does NOT contain the wrapped struct
/// (unresolvable reference), the emitter must keep the pre-existing nested shape rather than
/// silently dropping the payload's fields.
#[test]
fn gen_tagged_enum_keeps_nested_shape_when_wrapped_type_is_unresolved() {
    let enum_def = format_metadata_like_enum();

    let output = gen_enum(&enum_def, "Js", true, "test_core", None, &[]);

    assert!(
        output.contains("pub excel: Option<JsExcelMetadata>,"),
        "an unresolvable wrapped type must fall back to the old nested field, got:\n{output}"
    );
    assert!(
        !output.contains("pub sheet_count:"),
        "no flattened field may appear without a resolved type, got:\n{output}"
    );
}

/// Negative control: adjacent tagging (`#[serde(tag, content)]`) nests a newtype variant's
/// payload under the `content` key by design -- unlike internal tagging, it must NEVER flatten,
/// even when `types` resolves the wrapped struct.
#[test]
fn gen_tagged_enum_adjacent_tagging_keeps_nested_shape_even_when_type_resolves() {
    let mut enum_def = format_metadata_like_enum();
    enum_def.serde_content = Some("data".to_string());
    let types = [excel_metadata_type_def()];

    let output = gen_enum(&enum_def, "Js", true, "test_core", None, &types);

    assert!(
        !output.contains("pub sheet_count: Option<u32>,"),
        "adjacent tagging must never flatten a newtype variant's payload, got:\n{output}"
    );
}

/// A `CsvMetadata` payload sharing a field NAME with `ExcelMetadata` at a DIFFERENT Rust type --
/// the exact shape measured against a real 21-variant enum that produced 40 rustc errors: a
/// single flat `#[napi(object)]` struct cannot union `width: Option<u32>` (Excel) with
/// `width: Option<i64>` (Csv) under one field. This is the fixture
/// `is_fully_flattened_internal_enum` exists to route away from `gen_tagged_enum_as_object`.
fn csv_metadata_type_def() -> crate::core::ir::TypeDef {
    crate::core::ir::TypeDef {
        name: "CsvMetadata".to_string(),
        rust_path: "test::CsvMetadata".to_string(),
        fields: vec![FieldDef {
            name: "width".to_string(),
            ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::I64),
            optional: true,
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn excel_metadata_type_def_with_conflicting_width() -> crate::core::ir::TypeDef {
    let mut typ = excel_metadata_type_def();
    typ.fields.push(FieldDef {
        name: "width".to_string(),
        ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
        optional: true,
        ..Default::default()
    });
    typ
}

/// A two-variant internally-tagged enum where EVERY data-carrying variant's payload flattens
/// (both resolve as `Named` structs). `is_fully_flattened_internal_enum` must claim it regardless
/// of the field-type conflict between the two payloads -- the predicate only asks whether serde
/// flattens each variant, not whether the result happens to be representable as one struct.
fn two_variant_fully_flattened_enum() -> EnumDef {
    let mut enum_def = format_metadata_like_enum();
    enum_def.variants.push(EnumVariant {
        name: "Csv".to_string(),
        is_tuple: true,
        fields: vec![FieldDef {
            name: "_0".to_string(),
            ty: TypeRef::Named("CsvMetadata".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    });
    enum_def
}

#[test]
fn is_fully_flattened_internal_enum_is_true_only_when_every_data_variant_resolves_and_flattens() {
    let enum_def = two_variant_fully_flattened_enum();
    let both_resolve = [
        excel_metadata_type_def_with_conflicting_width(),
        csv_metadata_type_def(),
    ];
    assert!(
        is_fully_flattened_internal_enum(&enum_def, &both_resolve),
        "every data-carrying variant resolves and flattens, so the whole enum must qualify"
    );

    // Negative control: Csv unresolved -- not EVERY variant flattens, so the enum must not
    // qualify (the single-variant `format_metadata_like_enum` case stays representable as a flat
    // struct via the existing per-variant flattening in `gen_tagged_enum_as_object`). ~keep
    let only_excel_resolves = [excel_metadata_type_def_with_conflicting_width()];
    assert!(
        !is_fully_flattened_internal_enum(&enum_def, &only_excel_resolves),
        "Csv's payload does not resolve, so the enum as a whole must not be fully flattened"
    );

    // Negative control: no `types` at all resolves nothing. ~keep
    assert!(!is_fully_flattened_internal_enum(&enum_def, &[]));
}

/// `is_tagged_data_enum` must exclude a fully flattened enum (routing it to JSON passthrough
/// instead), even though it is internally tagged and would otherwise qualify via
/// `serde_tag.is_some()`.
#[test]
fn is_tagged_data_enum_excludes_the_fully_flattened_case() {
    let enum_def = two_variant_fully_flattened_enum();
    let types = [
        excel_metadata_type_def_with_conflicting_width(),
        csv_metadata_type_def(),
    ];

    assert!(
        !is_tagged_data_enum(&enum_def, &types),
        "a fully flattened internally-tagged enum must not route through the flat-struct emitter"
    );
    assert!(
        is_json_passthrough_data_enum(&enum_def, &types),
        "it must instead route through JSON passthrough"
    );

    // When unresolved, the enum falls back to the pre-existing per-variant nested/flattened
    // struct shape and stays a tagged data enum. ~keep
    assert!(is_tagged_data_enum(&enum_def, &[]));
    assert!(!is_json_passthrough_data_enum(&enum_def, &[]));
}

/// `gen_enum` must compile a fully flattened enum as the `serde_json::Value` passthrough wrapper
/// (`gen_untagged_data_enum_as_value_wrapper`'s output), not a `#[napi(object)]` struct with
/// conflicting field types.
#[test]
fn gen_enum_routes_fully_flattened_enum_through_json_passthrough() {
    let enum_def = two_variant_fully_flattened_enum();
    let types = [
        excel_metadata_type_def_with_conflicting_width(),
        csv_metadata_type_def(),
    ];

    let output = gen_enum(&enum_def, "Js", true, "test_core", None, &types);

    assert!(
        output.contains("pub struct JsFormatMetadata(pub serde_json::Value)"),
        "must route through the JSON passthrough wrapper, not a flat #[napi(object)] struct; got:\n{output}"
    );
    assert!(
        !output.contains("#[napi(object"),
        "must not be emitted as a #[napi(object)] struct; got:\n{output}"
    );
}

fn adjacently_tagged_policy_enum(variant_count: usize) -> EnumDef {
    let variants = ["Analyze", "Diff2", "Merge2"]
        .iter()
        .take(variant_count)
        .map(|name| EnumVariant {
            name: (*name).to_string(),
            is_tuple: true,
            fields: vec![FieldDef {
                name: "_0".to_string(),
                ty: TypeRef::Named(format!("{name}Policy")),
                ..Default::default()
            }],
            ..Default::default()
        })
        .collect();
    EnumDef {
        name: "OperationPolicy".to_string(),
        serde_tag: Some("operation".to_string()),
        serde_content: Some("policy".to_string()),
        variants,
        ..Default::default()
    }
}

/// Adjacent tagging writes every variant's payload under the same content key. Two or more data
/// variants therefore collide on one field name at different types, and a flat `#[napi(object)]`
/// struct would declare it repeatedly (E0124): such an enum must route through JSON passthrough.
#[test]
fn adjacently_tagged_enum_with_several_data_variants_routes_through_json_passthrough() {
    let enum_def = adjacently_tagged_policy_enum(3);

    assert!(is_adjacent_content_collision_enum(&enum_def));
    assert!(!is_tagged_data_enum(&enum_def, &[]));
    assert!(is_json_passthrough_data_enum(&enum_def, &[]));

    let output = gen_enum(&enum_def, "Js", true, "test_core", None, &[]);
    assert!(
        output.contains("pub struct JsOperationPolicy(pub serde_json::Value)"),
        "must use the JSON passthrough wrapper, not one struct field per variant; got:\n{output}"
    );
    assert!(
        !output.contains("#[napi(object"),
        "must not emit a #[napi(object)] struct; got:\n{output}"
    );
}

/// A single data-carrying variant has no collision and keeps the nominal tagged-object struct.
#[test]
fn adjacently_tagged_enum_with_one_data_variant_stays_a_tagged_object() {
    let enum_def = adjacently_tagged_policy_enum(1);

    assert!(!is_adjacent_content_collision_enum(&enum_def));
    assert!(is_tagged_data_enum(&enum_def, &[]));
    assert!(!is_json_passthrough_data_enum(&enum_def, &[]));
}
