use super::*;
use crate::core::ir::{ErrorVariant, FieldDef, MethodDef, TypeRef};

fn field(name: &str, sensitive: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty: TypeRef::String,
        sensitive,
        ..Default::default()
    }
}

fn error_with(template: &str, fields: Vec<FieldDef>) -> ErrorDef {
    ErrorDef {
        exception_base: None,
        name: "AuthError".to_string(),
        rust_path: "core::AuthError".to_string(),
        original_rust_path: String::new(),
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
        variants: vec![ErrorVariant {
            name: "Rejected".to_string(),
            message_template: Some(template.to_string()),
            fields,
            is_tuple: true,
            ..Default::default()
        }],
    }
}

#[test]
fn sensitive_tuple_field_is_redacted_in_the_exception_message() {
    let error = error_with("rejected {0} for {1}", vec![field("_0", true), field("_1", false)]);
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(out.contains("rejected <redacted> for $field1"), "{out}");
    assert!(
        !out.contains("$field0"),
        "a sensitive field must not reach the message: {out}"
    );
}

#[test]
fn non_sensitive_tuple_field_is_still_interpolated() {
    let error = error_with("rejected {0}", vec![field("_0", false)]);
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(out.contains("rejected $field0"), "{out}");
}

#[test]
fn variant_field_matching_an_error_accessor_overrides_it() {
    let mut error = error_with("rate limited: {message}", vec![]);
    error.variants[0].is_tuple = false;
    error.variants[0].fields = vec![
        field("message", false),
        FieldDef {
            name: "retry_after".to_string(),
            ty: TypeRef::Duration,
            optional: true,
            ..Default::default()
        },
    ];
    error.methods = vec![MethodDef {
        name: "retry_after".to_string(),
        return_type: TypeRef::Optional(Box::new(TypeRef::Duration)),
        ..Default::default()
    }];
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(out.contains("override val retryAfter: Duration?"), "{out}");
    assert!(out.contains("open val retryAfter: Duration? = null"), "{out}");
}

/// Regression for #986: the reported `LiteLlmError` shape. A field-level `alef(skip)` sets
/// `binding_excluded`, and the extract sanitizer rewrites an unresolvable `UpstreamError` to the
/// `String` placeholder while recording `original_type`. The sealed error variant must omit the
/// field instead of declaring `val upstream: String?`.
#[test]
fn binding_excluded_error_field_is_omitted_without_a_string_fallback() {
    let mut skipped = field("upstream", false);
    skipped.optional = true;
    skipped.binding_excluded = true;
    skipped.sanitized = true;
    skipped.original_type = Some("UpstreamError".to_string());

    let mut error = error_with("request failed", vec![]);
    error.variants[0].is_tuple = false;
    error.variants[0].fields = vec![field("message", false), skipped, field("retry_after", false)];

    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(out.contains("val message: String"), "visible field must remain: {out}");
    assert!(
        out.contains("val retryAfter: String"),
        "visible field must remain: {out}"
    );
    assert!(
        !out.contains("upstream"),
        "binding-excluded error field must be omitted entirely: {out}"
    );
    assert!(
        !out.contains("String?"),
        "binding-excluded error field must not surface as the sanitizer's String?: {out}"
    );
}

/// A hidden field must not be referenced as a property. The template may address its original
/// index, but the variant class no longer declares it, so the placeholder renders the fixed
/// `<unavailable>` marker instead of a `$fieldN` reference to a property that does not exist.
#[test]
fn message_template_referencing_a_skipped_field_does_not_emit_a_dangling_reference() {
    let mut skipped = field("upstream", false);
    skipped.optional = true;
    skipped.binding_excluded = true;
    skipped.sanitized = true;
    skipped.original_type = Some("UpstreamError".to_string());

    let error = error_with("upstream: {0}, retried {1}", vec![skipped, field("_1", false)]);
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(
        out.contains("upstream: <unavailable>, retried $field1"),
        "the hidden placeholder must render a fixed value, not a dangling property: {out}"
    );
    assert!(
        !out.contains("$field0") && !out.contains("${field0}"),
        "a hidden field must never be referenced: {out}"
    );
    assert!(
        !out.contains("upstream: String"),
        "the hidden field must not be declared: {out}"
    );

    // Every `$fieldN` the message references must be a declared constructor parameter.
    let references = dollar_field_references(&out);
    assert!(
        references.iter().any(|name| name == "field1"),
        "the visible field after the skipped one must still interpolate: {out}"
    );
    for reference in references {
        assert!(
            out.contains(&format!("val {reference}:")),
            "message references undeclared `{reference}`: {out}"
        );
    }
}

/// Collect the `$fieldN` / `${fieldN}` property references in generated Kotlin source.
fn dollar_field_references(out: &str) -> Vec<String> {
    let mut references = Vec::new();
    let mut cursor = 0;
    while let Some(offset) = out[cursor..].find("field") {
        let start = cursor + offset;
        let after = &out[start + "field".len()..];
        let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
        let is_dollar_form = out[..start].ends_with('$') || out[..start].ends_with("${");
        if is_dollar_form && !digits.is_empty() {
            references.push(format!("field{digits}"));
        }
        cursor = start + "field".len();
    }
    references
}

/// A skipped sensitive field is `<unavailable>` (hidden wins, independent of sensitivity), while a
/// visible sensitive field still redacts. Both keep their original index, so a skipped field cannot
/// renumber the visible ones or shift which placeholder is redacted.
#[test]
fn skipped_sensitive_field_is_unavailable_and_visible_sensitive_field_still_redacts() {
    let mut skipped = field("_1", true);
    skipped.optional = true;
    skipped.binding_excluded = true;
    skipped.sanitized = true;
    skipped.original_type = Some("UpstreamError".to_string());

    let error = error_with(
        "rejected {0} for {1} and {2}",
        vec![field("_0", false), skipped, field("_2", true)],
    );
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(
        out.contains("rejected $field0 for <unavailable> and <redacted>"),
        "hidden indices must be unavailable and visible sensitive indices redacted: {out}"
    );
    assert!(
        out.contains("val field0: String"),
        "first visible field must remain: {out}"
    );
    assert!(
        out.contains("val field2: String"),
        "field after the gap must keep its index: {out}"
    );
    assert!(
        !out.contains("field1"),
        "the skipped field must not be declared or renumber the ones after it: {out}"
    );
    assert!(
        !out.contains("String?"),
        "the skipped field must not surface as the sanitizer's String?: {out}"
    );
}

/// A non-unit variant whose fields are all excluded has no primary-constructor property, and
/// Kotlin forbids `data class X()`. Emit the unit-variant singleton shape instead.
#[test]
fn error_variant_with_only_excluded_fields_emits_an_object() {
    let mut skipped = field("upstream", false);
    skipped.binding_excluded = true;

    let error = error_with("rejected", vec![skipped]);
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(
        out.contains("object Rejected : AuthError(\"rejected\")"),
        "a payload-less error variant must be a singleton object: {out}"
    );
    assert!(
        !out.contains("data class Rejected"),
        "Kotlin rejects a data class with no primary-constructor property: {out}"
    );
}

/// alef#1589: a named placeholder reached Kotlin as literal text.
#[test]
fn a_named_placeholder_is_interpolated_with_the_property_name() {
    let mut error = error_with(
        "{provider} does not support {end_point:?}: {{literal}} {unknown}",
        vec![field("provider", false), field("end_point", false)],
    );
    error.variants[0].is_tuple = false;
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(
        out.contains("\"$provider does not support $endPoint: {literal} {unknown}\""),
        "{out}"
    );
}

#[test]
fn a_sensitive_named_field_is_redacted_in_the_exception_message() {
    let mut error = error_with("bad key {key}", vec![field("key", true)]);
    error.variants[0].is_tuple = false;
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(out.contains("\"bad key <redacted>\""), "{out}");
}
