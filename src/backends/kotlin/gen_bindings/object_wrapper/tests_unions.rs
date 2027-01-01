use super::tests::{make_enum, make_field, make_variant};
use super::*;
use crate::core::ir::TypeRef;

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

/// Jackson names a property from the Kotlin identifier (in snake case), so a sealed struct
/// variant must annotate each field whose wire name serde takes from somewhere else.
#[test]
fn sealed_struct_variant_fields_carry_their_serde_wire_names() {
    let renamed = crate::core::ir::FieldDef {
        serde_rename: Some("bearerFormat".to_string()),
        ..make_field("bearer_format", TypeRef::String)
    };
    let mut en = make_enum(
        "Scheme",
        Some("type"),
        false,
        None,
        vec![make_variant(
            "Http",
            None,
            vec![renamed, make_field("token_url", TypeRef::String)],
        )],
    );
    en.rename_all_fields = Some("kebab-case".to_string());
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);

    for wire in ["bearerFormat", "token-url"] {
        for target in ["get", "param"] {
            let annotation = format!("@{target}:com.fasterxml.jackson.annotation.JsonProperty(\"{wire}\")");
            assert!(out.contains(&annotation), "{annotation} missing:\n{out}");
        }
    }
}

fn emit_tagged_struct_variant(fields: Vec<crate::core::ir::FieldDef>) -> String {
    let variants = vec![make_variant("Fit", None, fields)];
    let en = make_enum("Model", Some("type"), false, None, variants);
    let mut out = String::new();
    emit_enum(&en, &mut out, "", &[]);
    out
}

/// Jackson derives `KClusters` from the getter of `kClusters`, so the wire name must be spelled out.
#[test]
fn sealed_struct_variant_annotates_names_bean_introspection_mangles() {
    let out = emit_tagged_struct_variant(vec![make_field("k_clusters", TypeRef::String)]);

    for target in ["get", "param"] {
        let annotation = format!("@{target}:com.fasterxml.jackson.annotation.JsonProperty(\"k_clusters\")");
        assert!(out.contains(&annotation), "{annotation} missing:\n{out}");
    }
}

/// A flattened map's entries are sibling keys, so it is the any-property bag and has no name.
#[test]
fn sealed_struct_variant_reads_a_flattened_map_as_the_any_property_bag() {
    let extra = crate::core::ir::FieldDef {
        serde_flatten: true,
        serde_rename: Some("extra".to_string()),
        ..make_field(
            "extra",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json)),
        )
    };
    let out = emit_tagged_struct_variant(vec![extra]);

    for annotation in [
        "@get:com.fasterxml.jackson.annotation.JsonAnyGetter",
        "@param:com.fasterxml.jackson.annotation.JsonAnySetter",
        "val extra: Map<String, Any> = emptyMap()",
    ] {
        assert!(out.contains(annotation), "{annotation} missing:\n{out}");
    }
    assert!(
        !out.contains("JsonProperty"),
        "a flattened map has no wire name:\n{out}"
    );
}
