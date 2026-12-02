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

/// A skipped field must not renumber the visible fields or shift which message placeholder gets
/// redacted: both the generated `field{idx}` name and the `sensitive` index refer to the field's
/// original position.
#[test]
fn skipped_sensitive_field_keeps_original_indices_for_names_and_redaction() {
    let mut skipped = field("_1", true);
    skipped.optional = true;
    skipped.binding_excluded = true;
    skipped.sanitized = true;
    skipped.original_type = Some("UpstreamError".to_string());

    let error = error_with(
        "rejected {0} for {1} and {2}",
        vec![field("_0", false), skipped, field("_2", false)],
    );
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(
        out.contains("rejected $field0 for <redacted> and $field2"),
        "message must keep the original indices, skipping only the excluded declaration: {out}"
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
