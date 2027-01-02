//! Regression coverage for TypeScript's skip-marker rendering on unavailable/unsupported
//! synthetic-field assertions.
//!
//! Split out of `assertions.rs`, which is over the 1000-line cap and may not grow.

use super::render_synthetic_field_assertion;
use crate::e2e::codegen::assertion_type_skip::AssertionTypeSkip;
use crate::e2e::codegen::field_skip::FieldSkip;
use crate::e2e::codegen::{SkipVerdict, fail_on_unavailable_field_markers, take_skip_records};
use crate::e2e::field_access::FieldResolver;
use crate::e2e::fixture::Assertion;
use std::collections::{HashMap, HashSet};

fn empty_resolver() -> FieldResolver {
    FieldResolver::new(
        &HashMap::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
        &HashSet::new(),
    )
}

fn render_streaming(assertion_type: &str, field: &str, value: Option<serde_json::Value>) -> (String, bool) {
    render_streaming_with_item_enum(assertion_type, field, value, None)
}

fn render_streaming_with_item_enum(
    assertion_type: &str,
    field: &str,
    value: Option<serde_json::Value>,
    item_enum: Option<&crate::core::ir::EnumDef>,
) -> (String, bool) {
    let assertion = Assertion {
        assertion_type: assertion_type.to_string(),
        field: Some(field.to_string()),
        value,
        ..Assertion::default()
    };
    let mut out = String::new();
    let handled = render_synthetic_field_assertion(
        &mut out,
        &assertion,
        "result",
        field,
        true,
        item_enum,
        &empty_resolver(),
        "node",
    );
    (out, handled)
}

#[test]
fn configured_stream_item_type_emits_event_variant_assertion() {
    let item_enum = crate::core::ir::EnumDef {
        name: "WorkflowEvent".into(),
        serde_tag: Some("event_kind".into()),
        variants: vec![crate::core::ir::EnumVariant {
            name: "Page".into(),
            serde_rename: Some("page-event".into()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let (out, handled) = render_streaming_with_item_enum("is_true", "stream.has_page_event", None, Some(&item_enum));
    assert!(handled);
    assert!(
        out.contains("chunks.some((event: WorkflowEvent) => event[\"event_kind\"] === \"page-event\")"),
        "{out}"
    );
    assert!(!out.contains(": any"), "{out}");
    assert!(!out.contains("skipped:"), "{out}");
}

#[test]
fn string_enum_stream_event_compares_the_event_value() {
    let item_enum = crate::core::ir::EnumDef {
        name: "WorkflowEvent".into(),
        serde_rename_all: Some("snake_case".into()),
        variants: vec![crate::core::ir::EnumVariant {
            name: "Page".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let (out, handled) = render_streaming_with_item_enum("is_true", "stream.has_page_event", None, Some(&item_enum));
    assert!(handled);
    assert!(
        out.contains("chunks.some((event: WorkflowEvent) => event === \"page\")"),
        "{out}"
    );
    assert!(
        !out.contains("event["),
        "string enums have no discriminator property: {out}"
    );
}

#[test]
fn untagged_data_enum_stream_event_is_explicitly_skipped() {
    let item_enum = crate::core::ir::EnumDef {
        name: "WorkflowEvent".into(),
        serde_untagged: true,
        variants: vec![crate::core::ir::EnumVariant {
            name: "Page".into(),
            fields: vec![crate::core::ir::FieldDef {
                name: "_0".into(),
                ty: crate::core::ir::TypeRef::String,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let (out, handled) = render_streaming_with_item_enum("is_true", "stream.has_page_event", None, Some(&item_enum));
    assert!(handled);
    assert_eq!(
        FieldSkip::extract_classified(out.trim_end()),
        Some(("stream.has_page_event", FieldSkip::StreamingAssertionOnUnsupportedField))
    );
}

fn field_verdicts(body: &str) -> Vec<SkipVerdict> {
    let _ = take_skip_records();
    fail_on_unavailable_field_markers(body, "node", "stream_smoke", &[]);
    take_skip_records().into_iter().map(|record| record.verdict).collect()
}

/// Non-vacuity control: the same harness on a resolvable streaming field must render a real
/// `expect(...)`, or the marker assertions below would be facts about the harness. ~keep
#[test]
fn the_streaming_harness_renders_a_real_expectation_when_the_accessor_resolves() {
    let (out, handled) = render_streaming("count_min", "chunks", Some(serde_json::json!(2)));
    assert!(handled, "the streaming arm must claim the assertion");
    assert!(
        out.contains("expect(chunks.length).toBeGreaterThanOrEqual(2)"),
        "got: {out}"
    );
    assert!(
        field_verdicts(&out).is_empty(),
        "a live assertion records no skip: {out}"
    );
}

/// The arm returned `true` — "handled" — while writing nothing, so the assertion vanished and
/// no later branch could rescue it. `wasm` shares this renderer and has no streaming at all,
/// so this is the whole-language case, not an edge one. ~keep
#[test]
fn a_streaming_field_with_no_accessor_emits_a_counted_marker() {
    let (out, handled) = render_streaming("is_true", "stream.has_page_event", None);
    assert!(handled, "the streaming arm still claims the assertion");
    assert!(!out.is_empty(), "the assertion must not vanish");
    assert_eq!(
        FieldSkip::extract_classified(out.trim_end()),
        Some(("stream.has_page_event", FieldSkip::StreamingAssertionOnUnsupportedField)),
        "got: {out}"
    );
    assert_eq!(field_verdicts(&out), vec![SkipVerdict::AwaitingGeneratorSupport]);
}

#[test]
fn an_unrenderable_streaming_assertion_type_emits_a_registered_marker() {
    let (out, _) = render_streaming("matches_regex", "chunks", None);
    assert_eq!(
        AssertionTypeSkip::extract_classified(out.trim_end()),
        Some(("matches_regex", AssertionTypeSkip::StreamingAssertionTypeNotSupported)),
        "got: {out}"
    );
}

#[test]
fn a_streaming_assertion_with_no_value_emits_a_registered_marker() {
    let (out, _) = render_streaming("count_min", "chunks", None);
    assert_eq!(
        AssertionTypeSkip::extract_classified(out.trim_end()),
        Some(("count_min", AssertionTypeSkip::StreamingAssertionValueNotRenderable)),
        "got: {out}"
    );
}

/// A stream count field is already a number, so a count assertion must not count it again.
#[test]
fn a_stream_count_field_is_not_counted_twice() {
    for field in ["stream.event_count_min", "chunks.length", "stream.items.length"] {
        for (assertion_type, expected) in [
            ("count_min", "    expect(chunks.length).toBeGreaterThanOrEqual(2);\n"),
            ("count_equals", "    expect(chunks.length).toBe(2);\n"),
        ] {
            let (out, handled) = render_streaming(assertion_type, field, Some(serde_json::json!(2)));
            assert!(handled);
            assert_eq!(out, expected);
        }
    }
}
