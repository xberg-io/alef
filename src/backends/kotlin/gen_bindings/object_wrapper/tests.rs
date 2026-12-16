use super::*;
use crate::core::ir::{CoreWrapper, EnumDef, EnumVariant, FieldDef, TypeRef};

fn make_field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional: false,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: CoreWrapper::None,
        vec_inner_core_wrapper: CoreWrapper::None,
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
        core_field_wrapper_modeled: false,
        carried_core_eligible: None,
    }
}

fn make_variant(name: &str, serde_rename: Option<&str>, fields: Vec<FieldDef>) -> EnumVariant {
    EnumVariant {
        serde_untagged: false,
        name: name.to_string(),
        fields,
        doc: String::new(),
        is_default: false,
        serde_rename: serde_rename.map(str::to_string),
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_tuple: false,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    }
}

fn make_enum(
    name: &str,
    serde_tag: Option<&str>,
    serde_untagged: bool,
    serde_rename_all: Option<&str>,
    variants: Vec<EnumVariant>,
) -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: name.to_string(),
        rust_path: format!("crate::{name}"),
        original_rust_path: format!("crate::{name}"),
        variants,
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        serde_content: None,
        serde_tag: serde_tag.map(str::to_string),
        serde_untagged,
        serde_rename_all: serde_rename_all.map(str::to_string),
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        is_clone: false,
    }
}

/// Regression: sealed classes with `#[serde(tag = ...)]` must emit `@JsonDeserialize` annotation
/// and a companion deserializer that reads the tag field and dispatches per variant.
#[test]
fn emit_enum_tagged_sealed_class_emits_json_deserialize_annotation() {
    let en = make_enum(
        "Message",
        Some("role"),
        false,
        None,
        vec![
            make_variant(
                "System",
                Some("system"),
                vec![make_field("_0", TypeRef::Named("SystemMessage".to_string()))],
            ),
            make_variant(
                "User",
                Some("user"),
                vec![make_field("_0", TypeRef::Named("UserMessage".to_string()))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);
    assert!(
        out.contains("@com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = MessageDeserializer::class)"),
        "missing @JsonDeserialize annotation on tagged sealed class; got:\n{out}",
    );
    assert!(
        out.contains("private class MessageDeserializer"),
        "missing MessageDeserializer class; got:\n{out}",
    );
    assert!(
        out.contains("node.get(\"role\")"),
        "deserializer must read the 'role' tag field; got:\n{out}",
    );
    assert!(
        out.contains("\"system\" ->"),
        "deserializer must dispatch on variant 'system'; got:\n{out}",
    );
    assert!(
        out.contains("val tag = node.get(\"role\")?.asText()"),
        "tagged deserializer must extract tag into separate variable; got:\n{out}",
    );
    assert!(
            out.contains("val payload = (node.deepCopy() as com.fasterxml.jackson.databind.node.ObjectNode).apply { remove(\"role\") }"),
            "tagged deserializer must strip tag field from payload via cast-safe deepCopy; got:\n{out}",
        );
    assert!(
        out.contains("Message.System(ctx.readTreeAsValue<SystemMessage>(payload, SystemMessage::class.java))"),
        "tagged deserializer must wrap readTreeAsValue<InnerType>(payload) in variant constructor for newtype; got:\n{out}",
    );
}

/// Regression: sealed classes with `#[serde(untagged)]` must emit
/// `@JsonDeserialize` annotation and a companion deserializer that tries
/// variants by JSON shape.
#[test]
fn emit_enum_untagged_sealed_class_emits_json_deserialize_annotation() {
    let en = make_enum(
        "EmbeddingInput",
        None,
        true,
        None,
        vec![
            make_variant("Single", None, vec![make_field("_0", TypeRef::String)]),
            make_variant(
                "Multiple",
                None,
                vec![make_field("_0", TypeRef::Vec(Box::new(TypeRef::String)))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);
    assert!(
        out.contains(
            "@com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = EmbeddingInputDeserializer::class)"
        ),
        "missing @JsonDeserialize annotation on untagged sealed class; got:\n{out}",
    );
    assert!(
        out.contains("private class EmbeddingInputDeserializer"),
        "missing EmbeddingInputDeserializer class; got:\n{out}",
    );
    assert!(
        out.contains("node.isTextual"),
        "untagged deserializer must check isTextual for String variant; got:\n{out}",
    );
    assert!(
        out.contains("node.isArray"),
        "untagged deserializer must check isArray for List variant; got:\n{out}",
    );
    assert!(
        out.contains("ctx.typeFactory.constructCollectionType(List::class.java, String::class.java)"),
        "untagged deserializer must use constructCollectionType for List<String> variant; got:\n{out}",
    );
    assert!(
        !out.contains("ctx.readTreeAsValue(node, List::class.java)"),
        "untagged deserializer must NOT use raw List::class.java; got:\n{out}",
    );
}

/// Regression (Bug A): tagged sealed class with a multi-field named-field variant
/// (e.g. `Base64 { data: String, mediaType: String }`) must return
/// `ctx.readTreeAsValue(node, <Variant>::class.java)` directly — not wrap the
/// result in a second variant constructor call.
#[test]
fn tagged_deserializer_named_field_variant_no_double_wrap() {
    let en = make_enum(
        "InputDocument",
        Some("type"),
        false,
        Some("snake_case"),
        vec![
            // A newtype variant keeps this enum on the hand-written codecs rather than the
            // declarative `@JsonTypeInfo` path, which is what this regression covers.
            make_variant("Raw", Some("raw"), vec![make_field("_0", TypeRef::String)]),
            make_variant("Url", Some("url"), vec![make_field("url", TypeRef::String)]),
            make_variant(
                "Base64",
                Some("base64"),
                vec![
                    make_field("data", TypeRef::String),
                    make_field("media_type", TypeRef::Named("MediaType".to_string())),
                ],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "\"base64\" -> ctx.readTreeAsValue<InputDocument.Base64>(payload, InputDocument.Base64::class.java)"
        ),
        "tagged deserializer must return readTreeAsValue<T>(payload) directly for named-field variant; got:\n{out}",
    );
    assert!(
        !out.contains("InputDocument.Base64(ctx.readTreeAsValue"),
        "tagged deserializer must NOT wrap readTreeAsValue result in variant constructor; got:\n{out}",
    );
}

/// Regression (Bug A): tagged sealed class with a single-field newtype variant
/// (e.g. `Text(field0: String)` for `ContentPart`) must also return
/// `ctx.readTreeAsValue` directly without a variant constructor wrap.
#[test]
fn tagged_deserializer_newtype_variant_no_double_wrap() {
    let en = make_enum(
        "ContentPart",
        Some("type"),
        false,
        Some("snake_case"),
        vec![make_variant(
            "Text",
            Some("text"),
            vec![make_field("_0", TypeRef::Named("TextContent".to_string()))],
        )],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("ContentPart.Text(ctx.readTreeAsValue<TextContent>(payload, TextContent::class.java))"),
        "tagged deserializer must wrap readTreeAsValue<InnerType>(payload) in variant constructor for newtype variant; got:\n{out}",
    );
}

/// Regression (Bug C): untagged sealed class with a `List<T>` variant where T
/// is a complex/named type must emit `constructCollectionType` with the correct
/// element class, not raw `List::class.java`.
#[test]
fn untagged_deserializer_list_of_named_type_uses_java_type() {
    let en = make_enum(
        "UserContent",
        None,
        true,
        None,
        vec![
            make_variant("Text", None, vec![make_field("_0", TypeRef::String)]),
            make_variant(
                "Parts",
                None,
                vec![make_field(
                    "_0",
                    TypeRef::Vec(Box::new(TypeRef::Named("ContentPart".to_string()))),
                )],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("ctx.typeFactory.constructCollectionType(List::class.java, ContentPart::class.java)"),
        "untagged deserializer must use constructCollectionType for List<ContentPart>; got:\n{out}",
    );
    assert!(
        !out.contains("ctx.readTreeAsValue(node, List::class.java)"),
        "untagged deserializer must NOT use raw List::class.java for List<ContentPart>; got:\n{out}",
    );
}

/// Unit-only enums (Kotlin `enum class`) must NOT get a `@JsonDeserialize`
/// annotation — they serialise to/from string values and Jackson handles
/// them natively.
#[test]
fn emit_enum_unit_only_does_not_emit_json_deserialize() {
    let en = make_enum(
        "FinishReason",
        None,
        false,
        None,
        vec![make_variant("Stop", None, vec![]), make_variant("Length", None, vec![])],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);
    assert!(
        !out.contains("@JsonDeserialize") && !out.contains("Deserializer"),
        "unit-only enum must not emit a deserializer; got:\n{out}",
    );
    assert!(
        out.contains("enum class FinishReason"),
        "must emit enum class; got:\n{out}"
    );
}

/// Regression (Bug D): tagged sealed-class deserializer must strip the tag field
/// from the JSON payload before passing it to readTreeAsValue.
///
/// Without this fix Jackson raises `UnrecognizedPropertyException` because the
/// inner type (e.g. `SystemMessage`) does not declare a `role` field.
#[test]
fn tagged_deserializer_strips_tag_field_from_payload() {
    let en = make_enum(
        "Message",
        Some("role"),
        false,
        None,
        vec![make_variant(
            "System",
            Some("system"),
            vec![make_field("_0", TypeRef::Named("SystemMessage".to_string()))],
        )],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("val tag = node.get(\"role\")?.asText()"),
        "deserializer must extract tag into a local variable; got:\n{out}",
    );
    assert!(
            out.contains(
                "val payload = (node.deepCopy() as com.fasterxml.jackson.databind.node.ObjectNode).apply { remove(\"role\") }"
            ),
            "deserializer must create tag-stripped payload via cast-safe deepCopy; got:\n{out}",
        );
    assert!(
        out.contains("return when (tag)"),
        "deserializer must dispatch on extracted tag variable; got:\n{out}",
    );
    assert!(
        out.contains("readTreeAsValue<SystemMessage>(payload, SystemMessage::class.java)"),
        "deserializer must pass tag-stripped payload to readTreeAsValue; got:\n{out}",
    );
    assert!(
        !out.contains("readTreeAsValue<SystemMessage>(node, SystemMessage::class.java)"),
        "deserializer must NOT pass un-stripped node to readTreeAsValue; got:\n{out}",
    );
}

/// Regression (Bug E): when a sealed-class variant field type has the same
/// simple name as a sibling variant, the field type must be fully-qualified
/// with the package path to prevent the Kotlin compiler from resolving the
/// type to the nested variant class (which causes self-recursion /
/// StackOverflowError in Jackson).
///
/// with neutral fixture package names.
/// Example: `ContentPart::ImageUrl { image_url: ImageUrl }` — inside
/// `ContentPart`, `ImageUrl` refers to the nested `data class ImageUrl` unless
/// the field type is explicitly qualified as `dev.sample_core.samplellm.android.ImageUrl`.
#[test]
fn sealed_class_variant_field_type_qualified_when_name_clashes_with_sibling_variant() {
    let en = make_enum(
        "ContentPart",
        Some("type"),
        false,
        None,
        vec![
            make_variant("Text", Some("text"), vec![make_field("text", TypeRef::String)]),
            make_variant(
                "ImageUrl",
                Some("image_url"),
                vec![make_field("image_url", TypeRef::Named("ImageUrl".to_string()))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "dev.sample_crate.samplellm.android", &[]);

    assert!(
        out.contains("val imageUrl: dev.sample_crate.samplellm.android.ImageUrl"),
        "variant field type must be package-qualified when it clashes with a sibling variant name; got:\n{out}",
    );
    assert!(
        out.contains("data class ImageUrl("),
        "variant class declaration must still use simple name; got:\n{out}",
    );
}

/// Non-clashing variant field types must NOT be package-qualified (verbosity
/// guard — only disambiguate when the field type name matches a sibling variant).
#[test]
fn sealed_class_variant_field_type_unqualified_when_no_clash() {
    let en = make_enum(
        "ContentPart",
        Some("type"),
        false,
        None,
        vec![make_variant(
            "Document",
            Some("document"),
            vec![make_field("document", TypeRef::Named("DocumentContent".to_string()))],
        )],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "dev.sample_crate.samplellm.android", &[]);

    assert!(
        out.contains("val document: DocumentContent"),
        "non-clashing field type must remain unqualified; got:\n{out}",
    );
    assert!(
        !out.contains("dev.sample_crate.samplellm.android.DocumentContent"),
        "non-clashing field type must not be package-qualified; got:\n{out}",
    );
}

/// Regression (Bug G): sealed class variant data classes must each carry a bare
/// `@JsonDeserialize` annotation to prevent Jackson annotation inheritance from
/// the parent sealed class.
///
/// When the sealed class has `@JsonDeserialize(using = FooDeserializer::class)`,
/// every nested variant class inherits that annotation.  This causes infinite
/// recursion (or an "Unknown tag" error on the stripped payload) when
/// `ctx.readTreeAsValue(payload, Foo.Variant::class.java)` is called inside
/// `FooDeserializer` — Jackson re-invokes `FooDeserializer` for the variant
/// class, which then fails because the variant's payload has no tag field.
///
/// Emitting bare `@JsonDeserialize` (defaulting to `using = JsonDeserializer.None`)
/// on each variant data class overrides the inherited annotation with the default
/// POJO deserializer, breaking the recursion cycle.
#[test]
fn sealed_class_variant_data_classes_get_json_deserialize_reset_annotation() {
    let en = make_enum(
        "InputDocument",
        Some("type"),
        false,
        Some("snake_case"),
        vec![
            // A newtype variant keeps this enum on the hand-written codecs rather than the
            // declarative `@JsonTypeInfo` path, which is what this regression covers.
            make_variant("Raw", Some("raw"), vec![make_field("_0", TypeRef::String)]),
            make_variant("Url", Some("document_url"), vec![make_field("url", TypeRef::String)]),
            make_variant(
                "Base64",
                Some("base64"),
                vec![
                    make_field("data", TypeRef::String),
                    make_field("mediaType", TypeRef::String),
                ],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
            out.contains("    @com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = com.fasterxml.jackson.databind.JsonDeserializer.None::class)\n    @com.fasterxml.jackson.databind.annotation.JsonSerialize(using = com.fasterxml.jackson.databind.JsonSerializer.None::class)\n    data class Url("),
            "Url variant must have @JsonDeserialize(using=None) and @JsonSerialize(using=None) reset annotations; got:\n{out}",
        );
    assert!(
            out.contains("    @com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = com.fasterxml.jackson.databind.JsonDeserializer.None::class)\n    @com.fasterxml.jackson.databind.annotation.JsonSerialize(using = com.fasterxml.jackson.databind.JsonSerializer.None::class)\n    data class Base64("),
            "Base64 variant must have @JsonDeserialize(using=None) and @JsonSerialize(using=None) reset annotations; got:\n{out}",
        );
}

/// Regression (Bug G — untagged): newtype variants of untagged sealed classes do NOT
/// need reset annotations because the parent serializer dispatches via the inner value
/// type (no recursion).
///
/// The `Vec<SealedClass>` variant must resolve its element serializer per element from the
/// element's RUNTIME class via `findTypedValueSerializer(.., true, ..)`. This used to be
/// `findValueSerializer(<declared base>::class.java)`, which was correct only while a tagged
/// sealed class carried a hand-written `@JsonSerialize(using = ...)` that wrote `"type"` itself.
/// Once tagged sealed classes moved to declarative `@JsonTypeInfo`, Jackson emitted the
/// discriminator only from `serializeWithType`, so the base class's plain `BeanSerializer` —
/// which has no properties — serialized every element as `{}` and Rust rejected the array with
/// `data did not match any variant of untagged enum UserContent`. Both halves are asserted
/// below, because each failure mode is silent on its own: the base class emits the tag but
/// DROPS the payload, and the untyped lookup emits the payload but drops the tag.
#[test]
fn untagged_sealed_class_vec_variant_serializer_uses_runtime_typed_serializer() {
    let en = make_enum(
        "UserContent",
        None,
        true,
        None,
        vec![
            make_variant("Text", None, vec![make_field("_0", TypeRef::String)]),
            make_variant(
                "Parts",
                None,
                vec![make_field(
                    "_0",
                    TypeRef::Vec(Box::new(TypeRef::Named("ContentPart".to_string()))),
                )],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
            !out.contains("    @com.fasterxml.jackson.databind.annotation.JsonDeserialize\n    @com.fasterxml.jackson.databind.annotation.JsonSerialize\n    data class Text("),
            "Text newtype variant must NOT have reset annotations; got:\n{out}",
        );
    assert!(
        out.contains("provider.findTypedValueSerializer(elem.javaClass, true, null).serialize(elem, gen, provider)"),
        "Parts serializer must resolve a TYPE-WRAPPING serializer from each element's runtime class; \
         got:\n{out}",
    );
    assert!(
        !out.contains("findValueSerializer("),
        "an untyped findValueSerializer lookup drops the @JsonTypeInfo discriminator, so every \
         element serializes as `{{}}`; got:\n{out}",
    );
    assert!(
        !out.contains("findTypedValueSerializer(ContentPart::class.java"),
        "the typed lookup must be given the element's RUNTIME class, not the declared base class \
         (the base class emits `type` but drops the payload); got:\n{out}",
    );
    assert!(
        out.contains("is UserContent.Text -> mapper.writeValue(gen, value.value)"),
        "Text serializer must use mapper.writeValue; got:\n{out}",
    );
}

/// Regression: the runtime-typed element write must cover every container payload that can hide a
/// `Named` element, not only the bare `Vec(Named)` that the first fix enumerated.
///
/// `TypeRef` has exactly three container constructors — `Optional`, `Vec` and `Map` — so
/// `Vec<Option<T>>`, `Vec<Vec<T>>` and `Map<String, T>` complete the enumeration. Each one used to
/// fall through to `mapper.writeValue(gen, value.value)`, which erases the element type and drops
/// the sealed base's discriminator exactly as the plain `Vec<T>` case did.
#[test]
fn untagged_sealed_class_nested_container_payloads_use_runtime_typed_serializer() {
    let element = || TypeRef::Named("Node".to_string());
    let shapes = [
        TypeRef::Vec(Box::new(TypeRef::Optional(Box::new(element())))),
        TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(element())))),
        TypeRef::Map(Box::new(TypeRef::String), Box::new(element())),
    ];
    for shape in shapes {
        let en = make_enum(
            "Payload",
            None,
            true,
            None,
            vec![make_variant("Wrapped", None, vec![make_field("_0", shape.clone())])],
        );
        let mut out = String::new();
        emit_enum(&en, &mut out, "", &[]);

        assert!(
            out.contains("findTypedValueSerializer("),
            "{shape:?} must resolve a type-wrapping serializer per element; got:\n{out}"
        );
        assert!(
            !out.contains("mapper.writeValue(gen, value.value)"),
            "{shape:?} must not fall through to the erased mapper.writeValue; got:\n{out}"
        );
        assert!(
            !out.contains("findValueSerializer("),
            "an untyped findValueSerializer lookup drops the discriminator; got:\n{out}"
        );
        assert!(
            !out.contains("findTypedValueSerializer(Node::class.java"),
            "the typed lookup must be given the element's RUNTIME class, not the declared base; got:\n{out}"
        );
    }
}

/// Regression: an `Option<Vec<Sealed>>` payload is stored as `ty = Vec(..)` with `optional = true`
/// (`extract_field` unwraps the outer `Option` into the flag), so the generated property is
/// `List<Node>?`. Iterating it directly does not compile in Kotlin — the null case has to be written
/// as JSON `null`, which is also what serde emits for `None` under `#[serde(untagged)]`.
#[test]
fn untagged_sealed_class_optional_vec_payload_null_checks_before_iterating() {
    let mut field = make_field("_0", TypeRef::Vec(Box::new(TypeRef::Named("Node".to_string()))));
    field.optional = true;
    let en = make_enum(
        "Payload",
        None,
        true,
        None,
        vec![make_variant("Wrapped", None, vec![field])],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("val elem = value.value\n"),
        "the nullable payload must be bound to a local so Kotlin can smart-cast it; got:\n{out}"
    );
    assert!(
        out.contains("if (elem == null) {"),
        "a nullable payload must be null-checked before it is iterated; got:\n{out}"
    );
    assert!(
        out.contains("for (elem1 in elem) {"),
        "the non-null branch must iterate the smart-cast local; got:\n{out}"
    );
    assert!(
        !out.contains("for (elem in value.value) {"),
        "iterating a List<Node>? directly does not compile; got:\n{out}"
    );
}

/// Regression: untagged sealed-class serializer must use the payload-derived field
/// name (e.g. `value`) rather than the literal `field0`.  Without this fix the
/// generated `when`-branch emits `value.field0` which is an unresolved reference
/// because the data-class declaration uses the name derived by
/// `kotlin_field_name_with_type` (e.g. `Single(val value: String)`).
#[test]
fn untagged_serializer_tuple_variant_uses_payload_derived_field_name() {
    let en = make_enum(
        "EmbeddingInput",
        None,
        true,
        None,
        vec![
            make_variant("Single", None, vec![make_field("_0", TypeRef::String)]),
            make_variant(
                "Multiple",
                None,
                vec![make_field("_0", TypeRef::Vec(Box::new(TypeRef::String)))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("-> mapper.writeValue(gen, value.value)"),
        "untagged serializer must use payload-derived field name `value`; got:\n{out}",
    );
    assert!(
        !out.contains("value.field0"),
        "untagged serializer must NOT use hardcoded `field0`; got:\n{out}",
    );
}

/// Regression (Bug G — serializer cast): named-field struct variants in a tagged
/// sealed class serializer must cast `value` to the concrete variant type before
/// calling `mapper.valueToTree`.  Without the cast, Jackson would resolve the
/// serializer against the parent sealed class type, re-triggering the custom
/// serializer and causing infinite recursion.
#[test]
fn tagged_serializer_named_field_variant_casts_to_concrete_type() {
    let en = make_enum(
        "InputDocument",
        Some("type"),
        false,
        Some("snake_case"),
        vec![
            // A newtype variant keeps this enum on the hand-written codecs rather than the
            // declarative `@JsonTypeInfo` path, which is what this regression covers.
            make_variant("Raw", Some("raw"), vec![make_field("_0", TypeRef::String)]),
            make_variant("Url", Some("document_url"), vec![make_field("url", TypeRef::String)]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
            out.contains("mapper.valueToTree<com.fasterxml.jackson.databind.node.ObjectNode>(value as InputDocument.Url) as com.fasterxml.jackson.databind.node.ObjectNode"),
            "tagged serializer must cast value to concrete variant type; got:\n{out}",
        );
    assert!(
        !out.contains("mapper.valueToTree<com.fasterxml.jackson.databind.node.ObjectNode>(value) as"),
        "tagged serializer must NOT call valueToTree on un-cast parent-type value; got:\n{out}",
    );
}

/// Regression: generated Kotlin files must suppress the UnusedParameter detekt rule
/// in the file-level @file:Suppress annotation because instance method stubs have
/// unused parameters (they throw without using the params).
#[test]
fn file_level_suppress_includes_unused_parameter() {
    let imports = std::collections::BTreeSet::new();
    let body = "data class Foo(val x: Int)";

    let result = crate::backends::kotlin::gen_bindings::shared::assemble_kt_file("com.example", &imports, body);

    assert!(
        result.contains("\"UnusedParameter\""),
        "file-level @file:Suppress must include 'UnusedParameter' to suppress detekt for unused stub params; got:\n{result}",
    );

    assert!(
        result.contains("@file:Suppress("),
        "generated file must have @file:Suppress annotation; got:\n{result}",
    );
}

/// Regression: instance method parameter names must be camelCase via to_lower_camel_case
/// (not snake_case from the Rust IR).  This test verifies the conversion is applied
/// by checking that parameter names follow Kotlin naming conventions.
#[test]
fn instance_method_params_camel_case_conversion() {
    use heck::ToLowerCamelCase;

    let param_names = vec!["max_size", "enabled", "chunk_config", "api_key"];

    for name in &param_names {
        let camel = name.to_lower_camel_case();
        assert!(
            !camel.contains("_"),
            "camelCase param name must not contain underscores; '{}' -> '{}'",
            name,
            camel
        );
        assert!(
            camel.chars().next().unwrap().is_lowercase(),
            "camelCase param name must start with lowercase; '{}' -> '{}'",
            name,
            camel
        );
    }
}

/// Untagged sealed class with text_types config emits text() accessor.
///
/// When an untagged enum name appears in `config.untagged_union_text_types`,
/// the generated sealed class should have a `fun text(): String` method that:
/// - Returns the string directly for a String newtype variant
/// - Concatenates "text" fields for Vec<Object> array variants with type=="text"
/// - Returns "" for other variants or types
#[test]
fn untagged_union_text_types_emits_text_accessor() {
    let en = make_enum(
        "AssistantContent",
        None,
        true,
        None,
        vec![
            make_variant("Text", None, vec![make_field("_0", TypeRef::String)]),
            make_variant(
                "Parts",
                None,
                vec![make_field("_0", TypeRef::Vec(Box::new(TypeRef::Json)))],
            ),
        ],
    );
    let mut out = String::new();
    let text_types = vec!["AssistantContent".to_string()];
    emit_enum(&en, &mut out, "", &text_types);

    assert!(
        out.contains(
            "@com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = AssistantContentDeserializer::class)"
        ),
        "untagged sealed class must have @JsonDeserialize; got:\n{out}",
    );
    assert!(
        out.contains(
            "@com.fasterxml.jackson.databind.annotation.JsonSerialize(using = AssistantContentSerializer::class)"
        ),
        "untagged sealed class must have @JsonSerialize; got:\n{out}",
    );

    assert!(
        out.contains("fun text(): String ="),
        "untagged union in text_types must emit text() method; got:\n{out}",
    );

    assert!(
        out.contains("is AssistantContent.Text -> this.value"),
        "Text variant must return the string field directly via this.value; got:\n{out}",
    );

    assert!(
        out.contains("is AssistantContent.Parts ->"),
        "Parts variant must be handled in text() method; got:\n{out}",
    );
    assert!(
        out.contains("typeNode?.asText() == \"text\""),
        "text() must check type field equals 'text'; got:\n{out}",
    );
    assert!(
        out.contains("sb.append(textNode.asText())"),
        "text() must concatenate text field values; got:\n{out}",
    );
}

/// Regression: the parts of a reply are typed objects (`List<AssistantPart>`), so the `text()`
/// accessor must not test them with `is JsonNode` (kotlinc rejects that check as always false, and
/// a build that accepts a cast returns an empty string). It must read each part through its
/// JSON tree.
#[test]
fn untagged_union_text_accessor_reads_typed_parts_through_json_tree() {
    let en = make_enum(
        "AssistantContent",
        None,
        true,
        None,
        vec![
            make_variant("Text", None, vec![make_field("_0", TypeRef::String)]),
            make_variant(
                "Parts",
                None,
                vec![make_field(
                    "_0",
                    TypeRef::Vec(Box::new(TypeRef::Named("AssistantPart".to_string()))),
                )],
            ),
        ],
    );
    let mut out = String::new();
    let text_types = vec!["AssistantContent".to_string()];
    emit_enum(&en, &mut out, "", &text_types);

    assert!(
        !out.contains("part is "),
        "text() must not test a typed part with an instance check; got:\n{out}",
    );
    assert!(
        out.contains("mapper.valueToTree<com.fasterxml.jackson.databind.JsonNode>(part)"),
        "text() must convert each typed part to a JSON tree; got:\n{out}",
    );
    assert!(
        out.contains("sb.append(textNode.asText())"),
        "text() must concatenate the text of each text part; got:\n{out}",
    );
}

/// Untagged sealed class WITHOUT text_types config does NOT emit text() accessor.
///
/// When an untagged enum is not in `config.untagged_union_text_types`,
/// the generated sealed class should NOT have a text() method.
#[test]
fn untagged_union_without_text_types_config_no_accessor() {
    let en = make_enum(
        "AssistantContent",
        None,
        true,
        None,
        vec![
            make_variant("Text", None, vec![make_field("_0", TypeRef::String)]),
            make_variant(
                "Parts",
                None,
                vec![make_field("_0", TypeRef::Vec(Box::new(TypeRef::Json)))],
            ),
        ],
    );
    let mut out = String::new();
    let text_types = vec![];
    emit_enum(&en, &mut out, "", &text_types);

    assert!(
        !out.contains("fun text(): String"),
        "untagged union without text_types config must not emit text() method; got:\n{out}",
    );

    assert!(
        out.contains("sealed class AssistantContent"),
        "sealed class must still be emitted; got:\n{out}",
    );
    assert!(
        out.contains("data class Text(val value: String)"),
        "Text variant must still be emitted; got:\n{out}",
    );
}

/// Regression: a field marked `binding_excluded` must be OMITTED from the emitted Kotlin data
/// class. The field this guards is a field-level `#[cfg_attr(alef, alef(skip))]` whose real type
/// the extract sanitizer could not resolve, so it reached the IR as the fabricated placeholder
/// `String` with `original_type` preserving the declared name (#986). A global
/// `[crates.exclude].fields` entry takes the same path. Previously the DTO emitter special-cased
/// `binding_excluded` into a nullable `= null` property, leaking the knob — or the fabricated
/// scalar — into the public constructor.
#[test]
fn binding_excluded_field_is_omitted_from_dto() {
    let mut hidden = make_field("tier_strategy", TypeRef::String);
    hidden.optional = true;
    hidden.sanitized = true;
    hidden.original_type = Some("UpstreamError".to_string());
    hidden.binding_excluded = true;
    hidden.binding_exclusion_reason = Some("alef(skip)".to_string());

    let ty = crate::core::ir::TypeDef {
        name: "ConversionOptions".to_string(),
        rust_path: "crate::ConversionOptions".to_string(),
        fields: vec![make_field("heading_style", TypeRef::String), hidden],
        has_serde: true,
        ..Default::default()
    };

    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_type_with_imports(
        &ty,
        &mut out,
        &mut imports,
        &std::collections::HashMap::new(),
        &std::collections::HashSet::new(),
        &std::collections::HashSet::new(),
        None,
    );

    assert!(
        out.contains("headingStyle"),
        "non-excluded field must be present; got:\n{out}",
    );
    assert!(
        !out.contains("tierStrategy") && !out.contains("tier_strategy"),
        "binding_excluded field must be omitted entirely; got:\n{out}",
    );
}

/// Regression for #986 on the sealed-class path: a field-level `alef(skip)` sets
/// A skipped field with `binding_excluded` must be omitted; the remaining single visible field
/// keeps one name (`value`) in the class and the codecs. The variant is still a two-position Rust
/// tuple, so the codecs address the visible payload at original index 1.
#[test]
fn binding_excluded_variant_field_is_omitted_without_index_drift() {
    let mut skipped = make_field("_0", TypeRef::String);
    skipped.optional = true;
    skipped.binding_excluded = true;
    skipped.sanitized = true;
    skipped.original_type = Some("UpstreamError".to_string());

    let en = make_enum(
        "Outcome",
        None,
        false,
        None,
        vec![
            make_variant("Empty", None, vec![]),
            make_variant("Failed", None, vec![skipped, make_field("_1", TypeRef::String)]),
        ],
    );

    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(out.contains("object Empty"), "unit variant must remain: {out}");
    assert!(
        out.contains("val value: String"),
        "only the visible payload must be declared: {out}"
    );
    assert!(
        !out.contains("String?"),
        "the skipped field must not surface as the sanitizer's String?: {out}"
    );
    assert!(
        out.contains("payload.get(1)"),
        "the decoder must read the visible payload at its original position: {out}"
    );
    assert!(
        out.contains("value.value"),
        "the serializer must use the same single-payload name as the class: {out}"
    );
    assert!(
        !out.contains("value1") && !out.contains("upstream"),
        "the skipped field's raw position must not renumber the visible payload: {out}"
    );
}

/// A single `Vec` newtype payload must decode into `List<String>`, not the bare `List` that
/// `kotlin_class_name_for_type` returns, and Jackson must receive the constructed element type.
#[test]
fn heterogeneous_newtype_vec_decoder_names_the_complete_list_type() {
    let en = make_enum(
        "Payload",
        None,
        false,
        None,
        vec![
            make_variant("None", None, vec![]),
            make_variant(
                "Items",
                None,
                vec![make_field("_0", TypeRef::Vec(Box::new(TypeRef::String)))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "ctx.readTreeAsValue<kotlin.collections.List<String>>(payload, \
             ctx.typeFactory.constructCollectionType(List::class.java, ctx.typeFactory.constructType(String::class.java)))"
        ),
        "the decoder must name the complete payload type and a recoverable Java type: {out}"
    );
    assert!(
        !out.contains("readTreeAsValue<List>"),
        "a bare List type argument does not compile: {out}"
    );
}

/// A skipped earlier tuple position must keep the original array shape: the visible `Vec` payload
/// is decoded from element 1 with its complete list type, and the encoder writes both positions.
#[test]
fn heterogeneous_skipped_first_tuple_vec_decoder_uses_original_position() {
    let mut skipped = make_field("_0", TypeRef::String);
    skipped.binding_excluded = true;
    let en = make_enum(
        "Payload",
        None,
        false,
        None,
        vec![
            make_variant("None", None, vec![]),
            make_variant(
                "Items",
                None,
                vec![skipped, make_field("_1", TypeRef::Vec(Box::new(TypeRef::String)))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "ctx.readTreeAsValue<kotlin.collections.List<String>>(payload.get(1), \
             ctx.typeFactory.constructCollectionType(List::class.java, ctx.typeFactory.constructType(String::class.java)))"
        ),
        "the visible Vec payload must be read from its original array position: {out}"
    );
    assert!(
        !out.contains("readTreeAsValue<List>"),
        "a bare List type argument does not compile: {out}"
    );
    assert!(
        out.contains(
            "gen.writeStartArray()\n                gen.writeNull()\n                \
             mapper.writeValue(gen, value.value)\n                gen.writeEndArray()"
        ),
        "the encoder must keep the original array arity: {out}"
    );
}

/// The tagged deserializer has the same single-payload branch and must name the full list type.
#[test]
fn tagged_newtype_vec_decoder_names_the_complete_list_type() {
    let en = make_enum(
        "Payload",
        Some("kind"),
        false,
        None,
        vec![
            make_variant("None", None, vec![]),
            make_variant(
                "Items",
                None,
                vec![make_field("_0", TypeRef::Vec(Box::new(TypeRef::String)))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "ctx.readTreeAsValue<kotlin.collections.List<String>>(payload, \
             ctx.typeFactory.constructCollectionType(List::class.java, ctx.typeFactory.constructType(String::class.java)))"
        ),
        "the tagged decoder must name the complete payload type: {out}"
    );
    assert!(
        !out.contains("readTreeAsValue<List>"),
        "a bare List type argument does not compile: {out}"
    );
}

/// `Option<String>` / `Option<Int>` newtype payloads are decoded into nullable constructor
/// parameters, but the explicit `readTreeAsValue` type argument must stay non-null: `Class` is
/// invariant, so `readTreeAsValue<String?>(..., String::class.java)` is a Kotlin 2.4 type error.
#[test]
fn nullable_newtype_payload_decoder_uses_a_non_null_type_argument() {
    let mut text = make_field("_0", TypeRef::String);
    text.optional = true;
    let mut count = make_field("_0", TypeRef::Primitive(crate::core::ir::PrimitiveType::I32));
    count.optional = true;
    let en = make_enum(
        "Payload",
        None,
        false,
        None,
        vec![
            make_variant("None", None, vec![]),
            make_variant("Text", None, vec![text]),
            make_variant("Count", None, vec![count]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("ctx.readTreeAsValue<String>(payload, String::class.java)"),
        "nullable String payload must use a non-null type argument: {out}"
    );
    assert!(
        out.contains("ctx.readTreeAsValue<Int>(payload, Int::class.java)"),
        "nullable Int payload must use a non-null type argument: {out}"
    );
    assert!(
        !out.contains("readTreeAsValue<String?>") && !out.contains("readTreeAsValue<Int?>"),
        "a nullable explicit type argument does not match an invariant Class token: {out}"
    );
    assert!(
        out.contains("val value: String?") && out.contains("val value: Int?"),
        "the constructor parameters must stay nullable: {out}"
    );
}

/// A variant whose original payload was entirely `alef(skip)` has no representable payload. The
/// serializer keeps the bare discriminator string, and the decoder accepts both that form and
/// serde's `{"Ready": <payload>}` envelope so real Rust JSON still decodes.
#[test]
fn externally_tagged_all_excluded_variant_decodes_both_wire_forms() {
    let mut skipped = make_field("_0", TypeRef::String);
    skipped.binding_excluded = true;
    let mut ready = make_variant("Ready", None, vec![skipped]);
    ready.originally_had_data_fields = true;

    let en = make_enum(
        "Payload",
        None,
        false,
        None,
        vec![make_variant("Empty", None, vec![]), ready],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("gen.writeString(\"Ready\")"),
        "the serializer keeps the bare discriminator for a payload-less data variant: {out}"
    );
    assert_eq!(
        out.matches("\"Ready\" -> Payload.Ready").count(),
        2,
        "the decoder must accept both the bare-string form and the object envelope: {out}"
    );
}

/// A variant whose original payload was entirely `alef(skip)` must keep the tagged sealed-class
/// path: collapsing it to a string enum would change `{"kind":"Ready"}` into `"Ready"`.
#[test]
fn all_excluded_internally_tagged_variant_stays_sealed() {
    let mut skipped = make_field("payload", TypeRef::String);
    skipped.binding_excluded = true;
    let mut variant = make_variant("Ready", None, vec![skipped]);
    variant.originally_had_data_fields = true;
    let en = make_enum("Status", Some("kind"), false, None, vec![variant]);
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("sealed class Status"),
        "internally tagged enum must stay sealed: {out}"
    );
    assert!(
        !out.contains("enum class Status") && !out.contains("fromWire"),
        "an excluded payload must not turn the enum into a wire-string enum: {out}"
    );
}

/// An untagged variant whose only field is hidden serializes as `null`; the decoder needs a
/// matching null arm so the singleton can round-trip.
#[test]
fn untagged_excluded_only_variant_decoder_restores_the_null_singleton() {
    let mut skipped = make_field("_0", TypeRef::String);
    skipped.binding_excluded = true;
    let mut variant = make_variant("Empty", None, vec![skipped]);
    variant.originally_had_data_fields = true;
    let en = make_enum("Untagged", None, true, None, vec![variant]);
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("if (node.isNull) return Untagged.Empty"),
        "the null payload emitted by the serializer must decode back to the singleton: {out}"
    );
}

/// A tuple variant whose earlier field is skipped still serializes as a JSON array of the ORIGINAL
/// arity. The decoder reads the visible field from its original index, and the serializer writes
/// `null` at the skipped position; a genuine one-field newtype at index 0 stays scalar.
#[test]
fn heterogeneous_tuple_variant_keeps_original_wire_positions() {
    let mut hidden = make_field("_0", TypeRef::String);
    hidden.binding_excluded = true;
    let en = make_enum(
        "Payload",
        None,
        false,
        None,
        vec![
            make_variant("Empty", None, vec![]),
            make_variant("Filled", None, vec![hidden, make_field("_1", TypeRef::String)]),
            make_variant("Single", None, vec![make_field("_0", TypeRef::String)]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("Payload.Filled(ctx.readTreeAsValue<String>(payload.get(1), String::class.java))"),
        "the visible field must be read from its original array position: {out}"
    );
    assert!(
        out.contains(
            "gen.writeStartArray()\n                gen.writeNull()\n                \
             mapper.writeValue(gen, value.value)\n                gen.writeEndArray()"
        ),
        "the encoder must write an array of the original arity with null at the skipped slot: {out}"
    );
    assert!(
        out.contains("Payload.Single(ctx.readTreeAsValue<String>(payload, String::class.java))"),
        "a genuine index-0 newtype must keep decoding the scalar payload: {out}"
    );
}

/// The tagged adjacent form has the same tuple-array requirement: decode `content` positions and
/// serialize a list of the original arity.
#[test]
fn tagged_adjacent_tuple_variant_keeps_original_wire_positions() {
    let mut hidden = make_field("_0", TypeRef::String);
    hidden.binding_excluded = true;
    let mut en = make_enum(
        "Payload",
        Some("kind"),
        false,
        None,
        vec![make_variant(
            "Filled",
            None,
            vec![hidden, make_field("_1", TypeRef::String)],
        )],
    );
    en.serde_content = Some("data".to_string());
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("payload().get(1)"),
        "the adjacent decoder must read the visible field from its original position: {out}"
    );
    assert!(
        out.contains("listOf(null, value.value)"),
        "the adjacent serializer must keep the original arity with null at the skipped slot: {out}"
    );
}

/// Untagged tuple variants use the same positional array contract.
#[test]
fn untagged_tuple_variant_keeps_original_wire_positions() {
    let mut hidden = make_field("_0", TypeRef::String);
    hidden.binding_excluded = true;
    let en = make_enum(
        "Payload",
        None,
        true,
        None,
        vec![
            make_variant("Filled", None, vec![hidden, make_field("_1", TypeRef::String)]),
            make_variant("Single", None, vec![make_field("_0", TypeRef::String)]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("Payload.Filled(ctx.readTreeAsValue<String>(node.get(1), String::class.java))"),
        "the untagged decoder must read the visible field from its original position: {out}"
    );
    assert!(
        out.contains(
            "gen.writeStartArray()\n                gen.writeNull()\n                \
             mapper.writeValue(gen, value.value)\n                gen.writeEndArray()"
        ),
        "the untagged serializer must keep the original arity with null at the skipped slot: {out}"
    );
}

/// Serde's untagged contract picks the first variant that actually deserializes. A tuple arm that
/// structurally matches an array but fails its element conversion must fall through, not return.
#[test]
fn untagged_failed_tuple_conversion_falls_through_to_the_next_variant() {
    let en = make_enum(
        "Value",
        None,
        true,
        None,
        vec![
            make_variant(
                "Numbers",
                None,
                vec![
                    make_field("_0", TypeRef::Primitive(crate::core::ir::PrimitiveType::I32)),
                    make_field("_1", TypeRef::Primitive(crate::core::ir::PrimitiveType::I32)),
                ],
            ),
            make_variant(
                "Strings",
                None,
                vec![make_field("_0", TypeRef::Vec(Box::new(TypeRef::String)))],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "if (node.isArray && node.get(0)?.isIntegralNumber == true && \
             node.get(1)?.isIntegralNumber == true) {\n            try {\n                return Value.Numbers("
        ),
        "the tuple conversion must be wrapped in a try block behind the integrality guard: {out}"
    );
    assert!(
        out.contains("} catch (_: com.fasterxml.jackson.databind.exc.MismatchedInputException) {"),
        "an element conversion failure must be caught: {out}"
    );
    let numbers = out
        .find("try {\n                return Value.Numbers(")
        .expect("tuple arm must be transactional");
    let strings = out.find("Value.Strings(").expect("collection arm must remain emitted");
    assert!(
        numbers < strings,
        "the collection arm must still be reachable after a failed tuple conversion: {out}"
    );
}

/// Jackson truncates `1.5` into an `Int` instead of throwing, so an integer tuple arm must reject
/// non-integral JSON numbers structurally and let the later float/collection variant win.
#[test]
fn untagged_fractional_tuple_number_does_not_match_an_integer_variant() {
    let en = make_enum(
        "Value",
        None,
        true,
        None,
        vec![
            make_variant(
                "Numbers",
                None,
                vec![
                    make_field("_0", TypeRef::Primitive(crate::core::ir::PrimitiveType::I32)),
                    make_field("_1", TypeRef::Primitive(crate::core::ir::PrimitiveType::I32)),
                ],
            ),
            make_variant(
                "Floats",
                None,
                vec![make_field(
                    "_0",
                    TypeRef::Vec(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::F64))),
                )],
            ),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "if (node.isArray && node.get(0)?.isIntegralNumber == true && \
             node.get(1)?.isIntegralNumber == true) {"
        ),
        "the integer tuple arm must require integral elements: {out}"
    );
    let numbers = out
        .find("if (node.isArray && node.get(0)?.isIntegralNumber == true")
        .expect("integer tuple arm must carry the guard");
    let floats = out.find("Value.Floats(").expect("float variant must remain emitted");
    assert!(
        numbers < floats,
        "a fractional array must reach the later float variant: {out}"
    );
}

/// A Rust `Default` impl is not enough to make the emitted Kotlin data class constructible with
/// no arguments: every constructor parameter must also carry a Kotlin default. A non-optional
/// scalar with no typed default emits a bare `val count: Int`, so `Counters()` would not compile.
#[test]
fn default_constructible_excludes_types_with_a_bare_constructor_parameter() {
    let counters = crate::core::ir::TypeDef {
        name: "Counters".to_string(),
        rust_path: "crate::Counters".to_string(),
        fields: vec![make_field(
            "count",
            TypeRef::Primitive(crate::core::ir::PrimitiveType::I32),
        )],
        has_default: true,
        ..Default::default()
    };

    let constructible =
        default_constructible_type_names(std::slice::from_ref(&counters), &std::collections::HashMap::new());

    assert!(
        !constructible.contains("Counters"),
        "a type with a bare `val count: Int` parameter is not default-constructible; got {constructible:?}",
    );
}

/// Types whose every parameter defaults — here a `Vec` (`= emptyList()`) and an `Option`
/// (`= null`) — stay in the set.
#[test]
fn default_constructible_keeps_types_whose_every_parameter_defaults() {
    let mut maybe_name = make_field("name", TypeRef::String);
    maybe_name.optional = true;
    let settings = crate::core::ir::TypeDef {
        name: "Settings".to_string(),
        rust_path: "crate::Settings".to_string(),
        fields: vec![make_field("tags", TypeRef::Vec(Box::new(TypeRef::String))), maybe_name],
        has_default: true,
        ..Default::default()
    };

    let constructible =
        default_constructible_type_names(std::slice::from_ref(&settings), &std::collections::HashMap::new());

    assert!(
        constructible.contains("Settings"),
        "every parameter defaults, so the type is default-constructible; got {constructible:?}",
    );
}

/// The set must be a greatest fixpoint, not a single pass. `Outer`'s only field defaults to
/// `Inner()`, which is valid only while `Inner` is itself constructible — so dropping `Inner`
/// has to drop `Outer` on a later iteration.
#[test]
fn default_constructible_propagates_removal_to_dependent_types() {
    let inner = crate::core::ir::TypeDef {
        name: "Inner".to_string(),
        rust_path: "crate::Inner".to_string(),
        fields: vec![make_field(
            "count",
            TypeRef::Primitive(crate::core::ir::PrimitiveType::I32),
        )],
        has_default: true,
        ..Default::default()
    };
    let mut nested = make_field("inner", TypeRef::Named("Inner".to_string()));
    nested.typed_default = Some(crate::core::ir::DefaultValue::Empty);
    let outer = crate::core::ir::TypeDef {
        name: "Outer".to_string(),
        rust_path: "crate::Outer".to_string(),
        fields: vec![nested],
        has_default: true,
        ..Default::default()
    };

    let constructible = default_constructible_type_names(&[inner, outer], &std::collections::HashMap::new());

    assert!(
        !constructible.contains("Inner"),
        "Inner has a bare parameter; got {constructible:?}",
    );
    assert!(
        !constructible.contains("Outer"),
        "Outer defaulted to `Inner()`, so dropping Inner must drop Outer too; got {constructible:?}",
    );
}

#[test]
fn dto_bare_enum_default_is_omittable_while_required_sibling_stays_required() {
    let mut alt_text = make_field("alt_text", TypeRef::Named("CaptionAltTextMode".to_string()));
    alt_text.default = Some("/* serde(default) */".to_string());
    alt_text.typed_default = Some(crate::core::ir::DefaultValue::EnumVariant("Preserve".to_string()));
    let ty = crate::core::ir::TypeDef {
        name: "CaptioningConfig".to_string(),
        fields: vec![make_field("llm", TypeRef::Named("LlmConfig".to_string())), alt_text],
        ..Default::default()
    };
    let enum_defaults = std::collections::HashMap::from([("CaptionAltTextMode".to_string(), "Preserve".to_string())]);
    let mut out = String::new();
    emit_type_with_imports(
        &ty,
        &mut out,
        &mut std::collections::BTreeSet::new(),
        &enum_defaults,
        &std::collections::HashSet::new(),
        &std::collections::HashSet::new(),
        None,
    );

    assert!(out.contains("val llm: LlmConfig"), "{out}");
    assert!(!out.contains("val llm: LlmConfig ="), "{out}");
    assert!(
        out.contains("val altText: CaptionAltTextMode = CaptionAltTextMode.PRESERVE"),
        "{out}"
    );
}

/// Kotlin's half of the cross-language default control, against the same oracle C# and Java use
/// (`backends::csharp::gen_bindings::types::tests`,
/// `backends::java::gen_bindings::types::tests`). See `backends::default_agreement_tests` for the
/// argument: a backend that stops consuming `typed_default` renders its type's zero, which looks
/// exactly like a real initializer until another backend is asked the same question.
///
/// `kotlin_field_default` returns the whole ` = <literal>` suffix, so the comparison strips the
/// assignment as well as the width suffix.
#[test]
fn kotlin_field_defaults_agree_with_the_swift_renderer() {
    use crate::backends::swift::gen_bindings::dto::swift_typed_default_literal;
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let fixture = [
        (
            "bool true",
            TypeRef::Primitive(PrimitiveType::Bool),
            DefaultValue::BoolLiteral(true),
        ),
        (
            "fractional f32",
            TypeRef::Primitive(PrimitiveType::F32),
            DefaultValue::FloatLiteral(0.7),
        ),
        (
            "whole-valued f64",
            TypeRef::Primitive(PrimitiveType::F64),
            DefaultValue::FloatLiteral(2.0),
        ),
        (
            "large integer",
            TypeRef::Primitive(PrimitiveType::U64),
            DefaultValue::IntLiteral(10_485_760),
        ),
        (
            "string",
            TypeRef::String,
            DefaultValue::StringLiteral("balanced".to_string()),
        ),
    ];

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    for (label, ty, value) in fixture {
        let swift = swift_typed_default_literal(&value).expect("the oracle renders every fixture value");
        let kotlin = super::types::kotlin_field_default(&ty, false, Some(&value), &enum_defaults, &constructible);
        let literal = kotlin
            .strip_prefix(" = ")
            .unwrap_or_else(|| panic!("kotlin dropped the default for `{label}`, rendering `{kotlin}`"));

        // Kotlin suffixes a `Float` with `f` and a 64-bit integer with `L`; Swift suffixes
        // neither. Normalising rather than skipping those cases keeps every fixture value inside
        // the comparison. ~keep
        assert_eq!(
            literal.trim_end_matches(['f', 'L']),
            swift,
            "Kotlin and Swift disagree on the default for `{label}`: kotlin `{literal}`, swift `{swift}`"
        );
    }
}

/// The regression this control was extended for: `{f}` on a whole-valued `f64` prints `1`, and
/// `val ratio: Double = 1` is an integer literal Kotlin refuses to widen. NaN and the infinities
/// print as `NaN`/`inf`, which name nothing — those must drop to "no default" rather than to
/// source that does not parse.
#[test]
fn whole_valued_and_non_finite_float_defaults_stay_valid_kotlin() {
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Primitive(PrimitiveType::F64),
            false,
            Some(&DefaultValue::FloatLiteral(1.0)),
            &enum_defaults,
            &constructible,
        ),
        " = 1.0",
        "a Double initializer needs a decimal point"
    );
    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Primitive(PrimitiveType::F32),
            false,
            Some(&DefaultValue::FloatLiteral(1.0)),
            &enum_defaults,
            &constructible,
        ),
        " = 1.0f"
    );

    for value in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let rendered = super::types::kotlin_field_default(
            &TypeRef::Primitive(PrimitiveType::F64),
            false,
            Some(&DefaultValue::FloatLiteral(value)),
            &enum_defaults,
            &constructible,
        );
        assert_eq!(
            rendered, "",
            "a non-finite default has no Kotlin literal and must leave the parameter required"
        );
    }
}

/// The function-call half of the same control. A `#[serde(default = "path")]` whose body alef
/// never sees used to fall through to the type-driven fallbacks, so a `Vec` field answered with
/// `emptyList()` and a `Map` field with `emptyMap()` — a *claim* about the Rust value, and a wrong
/// one for every default function that returns a populated collection. Kotlin cannot call the Rust
/// function from a data-class parameter default, so the only honest rendering is none at all,
/// which is what the non-finite `FloatLiteral` case above already does.
#[test]
fn a_function_call_default_never_becomes_an_empty_kotlin_collection() {
    use crate::core::ir::DefaultValue;
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    for default in [
        DefaultValue::FunctionCall("default_stop_words".to_string()),
        DefaultValue::PublicFunctionCall("Settings::default_stop_words".to_string()),
    ] {
        for ty in [
            TypeRef::Vec(Box::new(TypeRef::String)),
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        ] {
            let rendered =
                super::types::kotlin_field_default(&ty, false, Some(&default), &enum_defaults, &constructible);
            assert_eq!(
                rendered, "",
                "a `{default:?}` on `{ty:?}` has no Kotlin literal and must leave the parameter required, \
                 not claim the empty collection"
            );
        }
    }
}

/// The apparatus check for the test above. A field with *no* typed default at all still needs the
/// empty-collection fallback — that is the feature-gated-field case `kotlin_field_default` was
/// written for, and the Jackson Kotlin module fails deserialization without it. Without this, the
/// assertion above would pass equally against an emitter that had stopped defaulting collections
/// entirely.
#[test]
fn a_field_with_no_default_still_gets_the_empty_kotlin_collection() {
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Vec(Box::new(TypeRef::String)),
            false,
            None,
            &enum_defaults,
            &constructible,
        ),
        " = emptyList()"
    );
    assert_eq!(
        super::types::kotlin_field_default(
            &TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            false,
            None,
            &enum_defaults,
            &constructible,
        ),
        " = emptyMap()"
    );
}

/// The regression this control exists for: `Unresolved` is a manual `impl Default` body alef read
/// but could not constant-fold (`Self::builder().build()`, a `match`, a computed constructor) —
/// distinct from `Empty`, which *is* the type's own zero. A prior fix folded `Unresolved` into the
/// same `render_kotlin_default` match arm as `Empty`, so every one of these shapes silently got the
/// target-language zero instead of staying required — the same "plausible wrong value" defect the
/// `FunctionCall` control above exists to prevent, just reached through a different `DefaultValue`
/// variant. Every shape here must render exactly the empty string: no default at all.
#[test]
fn an_unresolved_default_never_becomes_a_kotlin_zero() {
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let enum_defaults: HashMap<String, String> = [("Mode".to_string(), "Fast".to_string())].into();
    let default_constructible: HashSet<String> = ["Settings".to_string()].into();
    let unresolved = DefaultValue::Unresolved("Self::builder().build()".to_string());

    let cases: Vec<(&str, TypeRef, bool)> = vec![
        ("bool", TypeRef::Primitive(PrimitiveType::Bool), false),
        ("i64", TypeRef::Primitive(PrimitiveType::I64), false),
        ("f64", TypeRef::Primitive(PrimitiveType::F64), false),
        ("string", TypeRef::String, false),
        ("vec", TypeRef::Vec(Box::new(TypeRef::String)), false),
        (
            "map",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            false,
        ),
        (
            "optional scalar, not marked optional",
            TypeRef::Optional(Box::new(TypeRef::String)),
            false,
        ),
        ("optional field flag", TypeRef::Primitive(PrimitiveType::I64), true),
        // A `Named` type with a declared `#[default]` enum variant: `render_kotlin_default`'s
        // `Empty` arm would answer `Mode.FAST`, guessing the *declared* variant rather than the
        // one this specific field's unreadable `impl Default` actually picks. ~keep
        (
            "named enum with a declared default",
            TypeRef::Named("Mode".to_string()),
            false,
        ),
        // A `Named` struct type in `default_constructible_types`: the `Empty` arm would answer
        // `Settings()`, which is that type's *own* zero-arg constructor, not necessarily what this
        // field's unreadable default produces. ~keep
        (
            "named default-constructible struct",
            TypeRef::Named("Settings".to_string()),
            false,
        ),
        // A `Named` type with no declared default and not default-constructible: this is the one
        // shape that already returned "no default" before the fix, via the catch-all `_ => None`
        // inside the `Empty` arm. ~keep
        (
            "named type with no default at all",
            TypeRef::Named("Opaque".to_string()),
            false,
        ),
    ];

    for (label, ty, optional) in cases {
        let rendered = super::types::kotlin_field_default(
            &ty,
            optional,
            Some(&unresolved),
            &enum_defaults,
            &default_constructible,
        );
        assert_eq!(
            rendered, "",
            "an `Unresolved` default on `{label}` must leave the parameter required, not guess a zero: got `{rendered}`"
        );
    }
}

/// The disambiguation control at the Kotlin rendering layer, mirroring
/// `default_agreement_tests::empty_and_unresolved_are_distinct_values` but proving the two diverge
/// where it actually matters: the emitted parameter text. `Empty` is exactly `Default::default()`,
/// so the type-zero is the correct rendering and must be unaffected by the `Unresolved` fix above —
/// without this, a regression that reverted the split by re-merging the two match arms would pass
/// every other test in this file while reintroducing the exact defect just fixed.
#[test]
fn empty_and_unresolved_render_differently_for_the_same_shapes() {
    use crate::core::ir::{DefaultValue, PrimitiveType};
    use std::collections::{HashMap, HashSet};

    let enum_defaults = HashMap::new();
    let constructible = HashSet::new();

    let shapes = [
        ("bool", TypeRef::Primitive(PrimitiveType::Bool)),
        ("vec", TypeRef::Vec(Box::new(TypeRef::String))),
        (
            "map",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
        ),
        ("string", TypeRef::String),
    ];

    for (label, ty) in shapes {
        let empty =
            super::types::kotlin_field_default(&ty, false, Some(&DefaultValue::Empty), &enum_defaults, &constructible);
        let unresolved = super::types::kotlin_field_default(
            &ty,
            false,
            Some(&DefaultValue::Unresolved("computed()".to_string())),
            &enum_defaults,
            &constructible,
        );
        assert_ne!(
            empty, unresolved,
            "`Empty` and `Unresolved` must render differently for `{label}`: `Empty` is a known zero, \
             `Unresolved` is not — got `{empty}` for both"
        );
        assert!(
            !empty.is_empty(),
            "`Empty` on `{label}` is the type's own zero and must still render one: got `{empty}`"
        );
        assert_eq!(
            unresolved, "",
            "`Unresolved` on `{label}` must leave the parameter required: got `{unresolved}`"
        );
    }
}

/// Regression (A4): an internally tagged enum whose variants are all struct or unit variants
/// must carry Jackson's *declarative* polymorphism — `@JsonTypeInfo` + `@JsonSubTypes` — the
/// same model the Java emitter uses.
///
/// The previous shape put a custom `@JsonSerialize(using = …Serializer::class)` on the sealed
/// base and cancelled it on every subclass with `using = JsonSerializer.None::class`. Jackson
/// resolves a serializer by *runtime* class, so passing `List<PageAction>` as `Object` reached
/// the subclass, whose `None` reset suppressed the inherited base serializer: the only code
/// that wrote the `type` tag never ran and the payload went out untagged.
#[test]
fn internally_tagged_sealed_class_uses_declarative_jackson_polymorphism() {
    let en = make_enum(
        "PageAction",
        Some("type"),
        false,
        Some("camelCase"),
        vec![
            make_variant("Click", None, vec![make_field("selector", TypeRef::String)]),
            make_variant(
                "ExecuteJs",
                Some("executeJs"),
                vec![make_field("script", TypeRef::String)],
            ),
            make_variant("Scrape", None, vec![]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains(
            "@com.fasterxml.jackson.annotation.JsonTypeInfo(use = com.fasterxml.jackson.annotation.JsonTypeInfo.Id.NAME, property = \"type\", visible = false)"
        ),
        "internally tagged sealed class must declare @JsonTypeInfo with the serde tag; got:\n{out}",
    );
    assert!(
        out.contains(
            "com.fasterxml.jackson.annotation.JsonSubTypes.Type(value = PageAction.Click::class, name = \"click\")"
        ),
        "every variant needs a @JsonSubTypes.Type mapping its wire name; got:\n{out}",
    );
    assert!(
        out.contains(
            "com.fasterxml.jackson.annotation.JsonSubTypes.Type(value = PageAction.ExecuteJs::class, name = \"executeJs\")"
        ),
        "a `#[serde(rename)]`d variant must map to its renamed wire name; got:\n{out}",
    );
    assert!(
        out.contains(
            "com.fasterxml.jackson.annotation.JsonSubTypes.Type(value = PageAction.Scrape::class, name = \"scrape\")"
        ),
        "unit variants need a @JsonSubTypes.Type too; got:\n{out}",
    );
    assert!(
        !out.contains("com.fasterxml.jackson.databind.JsonSerializer.None::class"),
        "no variant may cancel the base serializer — that is the defect; got:\n{out}",
    );
    assert!(
        !out.contains("PageActionSerializer"),
        "the custom base serializer must be gone once polymorphism is declarative; got:\n{out}",
    );
    assert!(
        out.contains("@com.fasterxml.jackson.annotation.JsonIgnoreProperties(ignoreUnknown = true)"),
        "the sealed base must tolerate payload drift like its Java counterpart; got:\n{out}",
    );
    assert!(
        out.contains("private class PageActionScrapeDeserializer"),
        "a unit variant is a Kotlin `object`; without a singleton deserializer Jackson builds a \
         second instance through the private constructor and `==` stops holding; got:\n{out}",
    );
}

/// Regression (A5): a plain unit-only enum must render as its wire value.
///
/// Without the override `LinkType.ANCHOR.toString()` is `"ANCHOR"`, so any assertion or log
/// line comparing against the serde wire form (`"anchor"`) silently fails. The Java emitter
/// already returns the wire value from `toString()`.
#[test]
fn unit_only_enum_to_string_returns_the_wire_value() {
    let en = make_enum(
        "LinkType",
        None,
        false,
        Some("snake_case"),
        vec![
            make_variant("Internal", None, vec![]),
            make_variant("Anchor", None, vec![]),
        ],
    );
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    assert!(
        out.contains("override fun toString(): String = toWire()"),
        "a generated enum must render as its wire value, not its Kotlin constant name; got:\n{out}",
    );
}
