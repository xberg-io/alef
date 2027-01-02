use super::*;
use crate::core::ir::{ErrorVariant, FieldDef, MethodDef, PrimitiveType, TypeRef};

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

fn thrown_class(error: &ErrorDef) -> String {
    let serde_types = AHashSet::new();
    let native = NativeThrow {
        exception_class: "DemoBridgeException",
        serde_types: &serde_types,
    };
    let mut out = String::new();
    emit_error_class(error, Some(&native), &mut out, &mut BTreeSet::new());
    emit_error_factory(error, &native, "DemoBridgeJson", &mut out);
    out
}

fn variant(name: &str, template: &str, fields: Vec<FieldDef>) -> ErrorVariant {
    ErrorVariant {
        name: name.to_string(),
        message_template: Some(template.to_string()),
        is_unit: fields.is_empty(),
        fields,
        ..Default::default()
    }
}

#[test]
fn a_thrown_error_class_extends_the_bridge_exception_and_is_built_by_variant_name() {
    let mut error = error_with("", vec![]);
    error.variants = vec![
        variant("Closed", "closed", vec![]),
        variant("Unsupported", "no {provider}", vec![field("provider", false)]),
    ];
    let out = thrown_class(&error);

    assert!(
        out.contains("sealed class AuthError(message: String) : DemoBridgeException(message)"),
        "{out}"
    );
    assert!(
        out.contains("class Closed : AuthError(\"closed\")"),
        "a thrown class is never a singleton: {out}"
    );
    assert!(!out.contains("object Closed"), "{out}");
    assert!(out.contains("\"Closed\" -> AuthError.Closed()"), "{out}");
    assert!(out.contains("nativeErrorField(values, \"provider\")"), "{out}");
}

#[test]
fn a_thrown_variant_declares_a_withheld_field_nullable_and_passes_null() {
    let mut error = error_with("", vec![]);
    error.variants = vec![variant("Denied", "denied", vec![field("token", true)])];
    let out = thrown_class(&error);

    assert!(out.contains("val token: String?"), "{out}");
    assert!(
        !out.contains("nativeErrorField"),
        "a sensitive value never crosses: {out}"
    );
    assert!(!out.contains("readTree"), "{out}");
}

#[test]
fn a_thrown_variant_keeps_the_core_message_and_renames_clashing_fields() {
    let mut error = error_with("", vec![]);
    error.variants = vec![
        variant("NotFound", "not_found: {message}", vec![field("message", false)]),
        variant("Plain", "{message}", vec![field("message", false)]),
        variant("Odd", "odd", vec![field("kind", false), field("cause", false)]),
    ];
    let out = thrown_class(&error);

    assert!(out.contains("val messageValue: String"), "{out}");
    assert!(out.contains("\"not_found: $messageValue\""), "{out}");
    assert!(out.contains("Plain(override val message: String)"), "{out}");
    assert!(
        out.contains("val kindValue: String"),
        "`kind` stays the variant name: {out}"
    );
    assert!(out.contains("val causeValue: String"), "{out}");
}

#[test]
fn a_thrown_error_class_reads_introspection_values_from_the_bridge_exception() {
    let method = |name: &str, return_type: TypeRef| MethodDef {
        name: name.to_string(),
        return_type,
        ..Default::default()
    };
    let mut error = error_with("", vec![]);
    error.methods = vec![
        method("status_code", TypeRef::Primitive(crate::core::ir::PrimitiveType::U16)),
        method("is_transient", TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)),
        method("retry_after", TypeRef::Optional(Box::new(TypeRef::Duration))),
    ];
    let out = thrown_class(&error);

    assert!(
        out.contains("open val statusCode: Short get() = status?.toShort() ?: 0\n"),
        "{out}"
    );
    assert!(
        out.contains("override val isTransient: Boolean get() = super.isTransient ?: false\n"),
        "{out}"
    );
    assert!(
        out.contains("open val retryAfter: Duration? get() = retryAfterMs?.toDuration(DurationUnit.MILLISECONDS)\n"),
        "{out}"
    );
}

fn typed(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        ty,
        ..field(name, false)
    }
}

#[test]
fn a_field_never_stands_in_for_a_value_the_rust_method_supplies() {
    use crate::core::ir::PrimitiveType;
    let method = |name: &str, return_type: TypeRef| MethodDef {
        name: name.to_string(),
        return_type,
        ..Default::default()
    };
    let mut error = error_with("", vec![]);
    error.methods = vec![
        method("status_code", TypeRef::Primitive(PrimitiveType::U16)),
        method("is_transient", TypeRef::Primitive(PrimitiveType::Bool)),
        method("error_type", TypeRef::String),
        method("retry_after", TypeRef::Optional(Box::new(TypeRef::Duration))),
    ];
    error.variants = vec![variant(
        "Odd",
        "odd",
        vec![
            typed("status", TypeRef::Primitive(PrimitiveType::U16)),
            typed("status_code", TypeRef::Primitive(PrimitiveType::U16)),
            typed("is_transient", TypeRef::Primitive(PrimitiveType::Bool)),
            typed("error_type", TypeRef::String),
            typed("retry_after_ms", TypeRef::Primitive(PrimitiveType::U64)),
        ],
    )];
    let out = thrown_class(&error);
    let class = &out[out.find("data class Odd").expect(&out)..out.find(" : AuthError(\"odd\")").expect(&out)];

    assert!(!class.contains("override"), "{class}");
    for renamed in [
        "statusValue",
        "statusCodeValue",
        "isTransientValue",
        "errorTypeValue",
        "retryAfterMsValue",
    ] {
        assert!(class.contains(&format!("val {renamed}:")), "{renamed}: {class}");
    }
}

#[test]
fn unsigned_fields_of_a_thrown_variant_are_wide_enough_for_every_value() {
    use crate::core::ir::PrimitiveType;
    let mut error = error_with("", vec![]);
    error.variants = vec![variant(
        "Sizes",
        "sizes",
        vec![
            typed("small", TypeRef::Primitive(PrimitiveType::U8)),
            typed("port", TypeRef::Primitive(PrimitiveType::U16)),
            typed("count", TypeRef::Primitive(PrimitiveType::U32)),
            typed("ports", TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U16)))),
        ],
    )];
    let out = thrown_class(&error);

    for declared in [
        "val small: Short",
        "val port: Int",
        "val count: Long",
        "val ports: List<Int>",
    ] {
        assert!(out.contains(declared), "{declared}: {out}");
    }
}

#[test]
fn a_method_outside_the_exception_header_is_read_from_the_native_layer() {
    let mut error = error_with("over budget", vec![]);
    error.methods = vec![MethodDef {
        name: "retry_budget".to_string(),
        return_type: TypeRef::Primitive(PrimitiveType::U32),
        ..Default::default()
    }];
    let serde_types = AHashSet::new();
    let native = NativeThrow {
        exception_class: "DemoBridgeException",
        serde_types: &serde_types,
    };
    let mut out = String::new();
    emit_error_class(&error, Some(&native), &mut out, &mut BTreeSet::new());
    emit_error_factory(&error, &native, "DemoBridgeJson", &mut out);

    assert!(
        out.contains("var retryBudget: Long = 0L\n        internal set"),
        "{out}"
    );
    assert!(
        out.contains(".also { it.retryBudget = nativeErrorField(values, \"@retry_budget\") }"),
        "{out}"
    );
    assert!(out.contains("val values = fields?.let"), "{out}");
}

#[test]
fn a_duration_method_value_defaults_to_zero_not_null() {
    let mut error = error_with("over budget", vec![]);
    error.methods = vec![MethodDef {
        name: "backoff".to_string(),
        return_type: TypeRef::Duration,
        ..Default::default()
    }];
    let serde_types = AHashSet::new();
    let native = NativeThrow {
        exception_class: "DemoBridgeException",
        serde_types: &serde_types,
    };
    let mut out = String::new();
    emit_error_class(&error, Some(&native), &mut out, &mut BTreeSet::new());

    assert!(out.contains("var backoff: Duration = Duration.ZERO"), "{out}");
}

#[test]
fn template_text_is_escaped_for_the_kotlin_string() {
    let error = error_with("bad \"{0}\" at C:\\tmp for $x\n", vec![field("_0", false)]);
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(out.contains(r#"("bad \"$field0\" at C:\\tmp for \$x\n")"#), "{out}");
}

#[test]
fn a_field_named_cause_does_not_hide_the_throwable_cause() {
    let error = error_with("failed: {cause}", vec![field("cause", false)]);
    let mut out = String::new();
    emit_error_type_with_imports(&error, &mut out, &mut BTreeSet::new());

    assert!(out.contains("val causeValue: String"), "{out}");
    assert!(out.contains("failed: $causeValue"), "{out}");
}
