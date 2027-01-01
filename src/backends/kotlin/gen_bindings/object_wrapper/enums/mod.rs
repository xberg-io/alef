use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};

use super::types::{
    KTFMT_LINE_WIDTH, escape_kotlin_string, fits_single_line, kotlin_type_disambiguated, primitive_type_name,
};
use crate::backends::kotlin::gen_bindings::helpers::emit_kdoc_for_item;
use crate::backends::kotlin::gen_bindings::object_wrapper::dto::kotlin_property_name_defeats_bean_introspection;
use crate::backends::kotlin::gen_bindings::shared::{kotlin_field_name_with_type, to_screaming_snake};
use crate::codegen::naming::{field_is_flattened_json_map, wire_field_name, wire_variant_value};
use crate::codegen::serde_enum_repr::SerdeEnumRepr;

mod heterogeneous;
mod runtime_typed;
mod scalar;
mod tagged;
mod untagged;

use heterogeneous::{emit_kotlin_heterogeneous_default_deserializer, emit_kotlin_heterogeneous_default_serializer};
use tagged::{emit_kotlin_tagged_deserializer, emit_kotlin_tagged_serializer};
use untagged::{emit_kotlin_untagged_deserializer, emit_kotlin_untagged_serializer};

/// The variant fields that the generated Kotlin sealed class exposes, paired with their original
/// position in `variant.fields`.
///
/// A field-level `alef(skip)` / `[crates.exclude].fields` entry sets `binding_excluded`; the
/// public variant class must not declare it, and the extract sanitizer's `String` placeholder for
/// an unresolvable type must never reach the class or a codec. Every consumer (class emitter and
/// every custom serializer/deserializer) walks this one filtered view, so parameter lists,
/// newtype detection and payload names cannot drift apart when a field is hidden.
pub(super) fn visible_variant_fields(variant: &EnumVariant) -> Vec<(usize, &FieldDef)> {
    variant
        .fields
        .iter()
        .enumerate()
        .filter(|(_, field)| !field.binding_excluded)
        .collect()
}

/// True when the variant has at least one field the binding still exposes.
pub(super) fn has_visible_variant_fields(variant: &EnumVariant) -> bool {
    variant.fields.iter().any(|field| !field.binding_excluded)
}

/// True when the variant's payload is positional. The IR records `is_tuple`, but tests and older
/// IR may only carry `_N` field names, so accept either signal.
pub(super) fn is_tuple_variant(variant: &EnumVariant) -> bool {
    variant.is_tuple || (!variant.fields.is_empty() && variant.fields.iter().all(|f| is_tuple_field_name(&f.name)))
}

/// The Rust tuple arity when serde writes the payload as a JSON array: an unnamed-field variant
/// with more than one declared position. A single unnamed field is serde's newtype form, whose
/// payload is the scalar value rather than an array.
pub(super) fn tuple_array_arity(variant: &EnumVariant) -> Option<usize> {
    is_tuple_variant(variant)
        .then_some(variant.fields.len())
        .filter(|arity| *arity > 1)
}

/// True when the variant is serde's newtype form: exactly one declared position, still visible.
pub(super) fn is_newtype_variant(variant: &EnumVariant) -> bool {
    variant.fields.len() == 1
        && is_tuple_variant(variant)
        && visible_variant_fields(variant).len() == 1
        && is_tuple_field_name(&visible_variant_fields(variant)[0].1.name)
}

/// The generated Kotlin property name for a visible variant field, using its original position.
pub(super) fn kotlin_variant_field_name(variant: &EnumVariant, idx: usize, field: &FieldDef) -> String {
    let field_type_name = match &field.ty {
        TypeRef::Named(name) => Some(name.as_str()),
        TypeRef::String => Some("String"),
        TypeRef::Primitive(p) => Some(primitive_type_name(p)),
        _ => None,
    };
    kotlin_field_name_with_type(
        &field.name,
        idx,
        field_type_name,
        &variant.name,
        visible_variant_fields(variant).len(),
    )
}

/// True when the type is an integer primitive that Jackson would otherwise truncate from a
/// fractional JSON number (`Int`, `Long`, `Short`, `Byte`, and the unsigned counterparts).
pub(super) fn is_integer_primitive(ty: &TypeRef) -> bool {
    use crate::core::ir::PrimitiveType;
    matches!(ty, TypeRef::Primitive(p) if !matches!(p, PrimitiveType::Bool | PrimitiveType::F32 | PrimitiveType::F64))
}

/// Structural guard requiring every visible integer tuple element to be an integral JSON number.
///
/// `node.isIntegralNumber` is false for `1.5`; without this an untagged integer arm would accept a
/// fractional array, truncate it through Jackson, and win over a later float/collection variant.
pub(super) fn tuple_array_integrality_guard(variant: &EnumVariant, payload: &str) -> Option<String> {
    let guards: Vec<String> = visible_variant_fields(variant)
        .into_iter()
        .filter(|(_, field)| is_integer_primitive(&field.ty))
        .map(|(idx, _)| format!("{payload}.get({idx})?.isIntegralNumber == true"))
        .collect();
    (!guards.is_empty()).then(|| guards.join(" && "))
}

/// Decode arguments for a tuple-array variant, reading each visible field from its ORIGINAL
/// position in the JSON array. Rust serde keeps the skipped positions, so `[hidden, visible]`
/// must decode the class's single visible parameter from `.get(1)`.
pub(super) fn tuple_array_decode_arguments(variant: &EnumVariant, payload: &str) -> String {
    visible_variant_fields(variant)
        .into_iter()
        .map(|(idx, field)| {
            let node = format!("{payload}.get({idx})");
            if !is_integer_primitive(&field.ty) {
                return payload_decode_expression(&field.ty, &node);
            }
            // Tagged/heterogeneous decoders do not structurally fall through, so an integer element
            // still has to reject a fractional number explicitly rather than let Jackson truncate.
            format!(
                "run {{ if ({node}?.isIntegralNumber != true) throw \
                 com.fasterxml.jackson.databind.exc.MismatchedInputException.from(parser, \
                 {}::class.java, \"Expected an integral tuple element\"); {} }}",
                kotlin_class_name_for_type(&field.ty),
                payload_decode_expression(&field.ty, &node)
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Kotlin `listOf(...)` expression for a tuple-array payload of the ORIGINAL arity, with `null`
/// at skipped positions and the visible properties at their original positions.
pub(super) fn tuple_array_list_expression(variant: &EnumVariant, value_expr: &str) -> String {
    let visible = visible_variant_fields(variant);
    let elements: Vec<String> = (0..variant.fields.len())
        .map(
            |idx| match visible.iter().find(|(visible_idx, _)| *visible_idx == idx) {
                Some((_, field)) => format!("{value_expr}.{}", kotlin_variant_field_name(variant, idx, field)),
                None => "null".to_string(),
            },
        )
        .collect();
    format!("listOf({})", elements.join(", "))
}

/// Write a tuple-array variant payload to `gen` at `indent`, preserving the original arity.
///
/// Rust serde still expects the skipped positions; the binding cannot supply those values, so it
/// writes `null` there and the visible values at their original indices.
pub(super) fn emit_tuple_array_payload_write(out: &mut String, indent: &str, variant: &EnumVariant, value_expr: &str) {
    let visible = visible_variant_fields(variant);
    out.push_str(&format!("{indent}gen.writeStartArray()\n"));
    for idx in 0..variant.fields.len() {
        match visible.iter().find(|(visible_idx, _)| *visible_idx == idx) {
            Some((_, field)) => {
                let expr = format!("{value_expr}.{}", kotlin_variant_field_name(variant, idx, field));
                if !runtime_typed::try_emit_runtime_typed_payload_write(out, indent, &expr, &field.ty, field.optional) {
                    out.push_str(indent);
                    out.push_str("mapper.writeValue(gen, ");
                    out.push_str(&expr);
                    out.push_str(")\n");
                }
            }
            None => out.push_str(&format!("{indent}gen.writeNull()\n")),
        }
    }
    out.push_str(&format!("{indent}gen.writeEndArray()\n"));
}

pub(crate) fn emit_enum(en: &EnumDef, out: &mut String, package: &str, text_types: &[String]) {
    emit_kdoc_for_item(out, &en.doc, &en.version, "");
    let all_unit = en
        .variants
        .iter()
        .all(|v| !has_visible_variant_fields(v) && !v.originally_had_data_fields);
    if all_unit {
        out.push_str(&crate::backends::kotlin::template_env::render(
            "enum_class_header.jinja",
            crate::alef_context! {
                name => &en.name,
            },
        ));
        let names: Vec<String> = en.variants.iter().map(|v| to_screaming_snake(&v.name)).collect();
        for (idx, name) in names.iter().enumerate() {
            emit_kdoc_for_item(out, &en.variants[idx].doc, &en.variants[idx].version, "    ");
            // when the Rust source uses `#[serde(rename_all = "snake_case")]`
            // or per-variant `#[serde(rename = "...")]`.
            let discriminator = wire_variant_value(
                &en.variants[idx].name,
                en.variants[idx].serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            );
            let comma = if idx + 1 == names.len() { ";" } else { "," };

            if discriminator != *name {
                let annotation = format!(
                    "@com.fasterxml.jackson.annotation.JsonProperty(\"{}\")",
                    escape_kotlin_string(&discriminator)
                );
                let variant_line = format!("{}{}", name, comma);
                let total_length = 4 + annotation.len() + 1 + variant_line.len();

                if total_length <= KTFMT_LINE_WIDTH {
                    out.push_str(&crate::backends::kotlin::template_env::render(
                        "enum_json_property_variant_inline.jinja",
                        crate::alef_context! {
                            annotation => annotation,
                            variant_line => variant_line,
                        },
                    ));
                } else {
                    out.push_str(&crate::backends::kotlin::template_env::render(
                        "enum_json_property_variant_multiline.jinja",
                        crate::alef_context! {
                            annotation => annotation,
                            variant_line => variant_line,
                        },
                    ));
                }
            } else {
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "enum_variant.jinja",
                    crate::alef_context! {
                        name => name,
                        comma => comma,
                    },
                ));
            }
        }

        out.push_str("\n    @com.fasterxml.jackson.annotation.JsonValue\n");
        out.push_str("    fun toWire(): String =\n");
        out.push_str("        when (this) {\n");
        for (idx, name) in names.iter().enumerate() {
            let discriminator = wire_variant_value(
                &en.variants[idx].name,
                en.variants[idx].serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            );
            out.push_str("            ");
            out.push_str(name);
            out.push_str(" -> \"");
            out.push_str(&escape_kotlin_string(&discriminator));
            out.push_str("\"\n");
        }
        out.push_str("        }\n");

        // A generated enum stands for a serde wire value, so that is what it must render as.
        // The Kotlin default prints the constant name (`ANCHOR`), which no consumer comparing
        // against the wire form (`anchor`) can match — case-sensitively it never will. Mirrors
        // `toString()` on the Java emitter's enums. ~keep
        out.push_str("\n    override fun toString(): String = toWire()\n");

        out.push_str("\n    companion object {\n");
        out.push_str("        @com.fasterxml.jackson.annotation.JsonCreator\n");
        out.push_str("        @JvmStatic\n");
        out.push_str("        fun fromWire(value: String): ");
        out.push_str(&en.name);
        out.push_str(" =\n");
        out.push_str("            when (value) {\n");
        for (idx, name) in names.iter().enumerate() {
            let discriminator = wire_variant_value(
                &en.variants[idx].name,
                en.variants[idx].serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            );
            let discriminator_lower = discriminator.to_lowercase();
            if discriminator != discriminator_lower {
                // either convention without forcing the core to add #[serde(rename_all)].
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "enum_wire_multivalue_arm.jinja",
                    crate::alef_context! {
                        discriminator => escape_kotlin_string(&discriminator),
                        discriminator_lower => escape_kotlin_string(&discriminator_lower),
                        name => name,
                    },
                ));
            } else {
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "enum_wire_arm.jinja",
                    crate::alef_context! {
                        discriminator => escape_kotlin_string(&discriminator),
                        name => name,
                    },
                ));
            }
        }
        out.push_str("                else -> throw IllegalArgumentException(\"Unknown ");
        out.push_str(&en.name);
        out.push_str(" value: $value\")\n");
        out.push_str("            }\n");
        out.push_str("    }\n");

        out.push_str("}\n");
    } else {
        // Default serde encoding (no `#[serde(tag)]` and no `#[serde(untagged)]`) on
        let has_unit_variant = en.variants.iter().any(|v| !has_visible_variant_fields(v));
        let has_data_variant = en
            .variants
            .iter()
            .any(|v| has_visible_variant_fields(v) || v.originally_had_data_fields);
        let needs_heterogeneous_default =
            has_unit_variant && has_data_variant && en.serde_tag.is_none() && !en.serde_untagged;
        let repr = crate::codegen::serde_enum_repr::serde_enum_repr(en);
        let declarative = uses_declarative_polymorphism(en, &repr);
        if declarative {
            push_declarative_polymorphism_annotations(out, en, repr.tag().unwrap_or_default());
        }
        let needs_deserializer =
            !declarative && (en.serde_tag.is_some() || en.serde_untagged || needs_heterogeneous_default);
        if needs_deserializer {
            out.push_str("@com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = ");
            out.push_str(&en.name);
            out.push_str("Deserializer::class)\n");
        }
        let needs_serializer =
            !declarative && (en.serde_tag.is_some() || en.serde_untagged || needs_heterogeneous_default);
        if needs_serializer {
            out.push_str("@com.fasterxml.jackson.databind.annotation.JsonSerialize(using = ");
            out.push_str(&en.name);
            out.push_str("Serializer::class)\n");
        }
        out.push_str(&crate::backends::kotlin::template_env::render(
            "sealed_class_header.jinja",
            crate::alef_context! {
                name => &en.name,
            },
        ));

        let variant_names: std::collections::HashSet<&str> = en.variants.iter().map(|v| v.name.as_str()).collect();

        for variant in &en.variants {
            emit_kdoc_for_item(out, &variant.doc, &variant.version, "    ");
            let visible_fields = visible_variant_fields(variant);
            if visible_fields.is_empty() {
                if declarative {
                    out.push_str("    @com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = ");
                    out.push_str(&singleton_deserializer_name(&en.name, &variant.name));
                    out.push_str("::class)\n");
                }
                out.push_str(&crate::backends::kotlin::template_env::render(
                    "sealed_object_variant.jinja",
                    crate::alef_context! {
                        name => &variant.name,
                        parent_name => &en.name,
                    },
                ));
            } else {
                let is_newtype_variant = is_newtype_variant(variant);
                let emit_reset = !is_newtype_variant;
                if needs_deserializer && emit_reset {
                    out.push_str("    @com.fasterxml.jackson.databind.annotation.JsonDeserialize(using = com.fasterxml.jackson.databind.JsonDeserializer.None::class)\n");
                }
                if needs_serializer && emit_reset {
                    out.push_str("    @com.fasterxml.jackson.databind.annotation.JsonSerialize(using = com.fasterxml.jackson.databind.JsonSerializer.None::class)\n");
                }

                let mut has_annotations = (needs_deserializer || needs_serializer) && emit_reset;
                let mut variant_field_strings: Vec<String> = Vec::with_capacity(visible_fields.len());
                for (idx, f) in &visible_fields {
                    let ty_str = kotlin_type_disambiguated(&f.ty, f.optional, &variant_names, package);
                    let field_type_name = match &f.ty {
                        TypeRef::Named(name) => Some(name.as_str()),
                        TypeRef::String => Some("String"),
                        TypeRef::Primitive(p) => Some(primitive_type_name(p)),
                        _ => None,
                    };
                    let name = kotlin_field_name_with_type(
                        &f.name,
                        *idx,
                        field_type_name,
                        &variant.name,
                        visible_fields.len(),
                    );
                    // A newtype variant's payload is flattened, so only struct variant fields have
                    // wire names of their own. ~keep
                    let annotations = if variant.is_tuple {
                        Vec::new()
                    } else {
                        variant_field_annotations(en, f, &name)
                    };
                    has_annotations |= !annotations.is_empty();
                    let annotations: String = annotations.iter().map(|line| format!("{line}\n        ")).collect();
                    // Jackson passes the any-setter nothing when the document has no other member. ~keep
                    let (ty_str, default) = if field_is_flattened_json_map(f) {
                        (ty_str.trim_end_matches('?').to_string(), " = emptyMap()")
                    } else {
                        (ty_str, "")
                    };
                    variant_field_strings.push(format!("{annotations}val {name}: {ty_str}{default}"));
                }

                let variant_prefix = format!("data class {}", variant.name);
                let variant_suffix = format!(" : {}()", en.name);
                let use_single_line = !has_annotations
                    && fits_single_line("    ", &variant_prefix, &variant_field_strings, &variant_suffix);

                if use_single_line {
                    out.push_str(&crate::backends::kotlin::template_env::render(
                        "sealed_variant_inline.jinja",
                        crate::alef_context! {
                            variant_prefix => variant_prefix,
                            fields => variant_field_strings.join(", "),
                            variant_suffix => variant_suffix,
                        },
                    ));
                } else {
                    out.push_str(&crate::backends::kotlin::template_env::render(
                        "sealed_variant_header.jinja",
                        crate::alef_context! {
                            variant_prefix => variant_prefix,
                        },
                    ));
                    for field_str in &variant_field_strings {
                        out.push_str(&crate::backends::kotlin::template_env::render(
                            "sealed_variant_field.jinja",
                            crate::alef_context! {
                                field => field_str,
                            },
                        ));
                    }
                    out.push_str(&crate::backends::kotlin::template_env::render(
                        "sealed_variant_close.jinja",
                        crate::alef_context! {
                            variant_suffix => variant_suffix,
                        },
                    ));
                }
            }
        }

        let emit_text = en.serde_untagged && text_types.iter().any(|t| t == &en.name);
        if emit_text {
            untagged::emit_kotlin_text_accessor(out, en);
        }

        out.push_str("}\n");

        if declarative {
            for variant in en.variants.iter().filter(|v| !has_visible_variant_fields(v)) {
                push_singleton_variant_deserializer(out, &en.name, &variant.name);
            }
            return;
        }

        let tagged_repr = match repr {
            repr @ (SerdeEnumRepr::Internal { .. } | SerdeEnumRepr::Adjacent { .. }) => Some(repr),
            SerdeEnumRepr::External | SerdeEnumRepr::Untagged => None,
        };
        if needs_deserializer {
            if let Some(repr) = &tagged_repr {
                emit_kotlin_tagged_deserializer(out, en, repr);
            } else if en.serde_untagged {
                emit_kotlin_untagged_deserializer(out, en);
            } else if needs_heterogeneous_default {
                emit_kotlin_heterogeneous_default_deserializer(out, en);
            }
        }
        if let Some(repr) = &tagged_repr {
            emit_kotlin_tagged_serializer(out, en, repr);
        } else if en.serde_untagged {
            emit_kotlin_untagged_serializer(out, en);
        } else if needs_heterogeneous_default {
            emit_kotlin_heterogeneous_default_serializer(out, en);
        }
    }
}

/// The Jackson annotations of a struct variant field whose property is `name`, by the same rules
/// as a data class field: a flattened map is the any-property bag, and a wire name is spelled out
/// when serde renames it or Jackson's bean introspection would mangle it.
fn variant_field_annotations(en: &EnumDef, field: &FieldDef, name: &str) -> Vec<String> {
    if field_is_flattened_json_map(field) {
        return [
            "get:com.fasterxml.jackson.annotation.JsonAnyGetter",
            "param:com.fasterxml.jackson.annotation.JsonAnySetter",
        ]
        .map(|annotation| format!("@{annotation}"))
        .to_vec();
    }
    let renamed = field.serde_rename.is_some() || en.rename_all_fields.is_some();
    if !renamed && !kotlin_property_name_defeats_bean_introspection(name) {
        return Vec::new();
    }
    let wire = wire_field_name(
        &field.name,
        field.serde_rename.as_deref(),
        en.rename_all_fields.as_deref(),
    );
    crate::backends::kotlin::template_env::render(
        "json_property_annotation.jinja",
        crate::alef_context! {
            indent => "",
            value => escape_kotlin_string(&wire),
        },
    )
    .lines()
    .map(str::to_owned)
    .collect()
}

/// True when Jackson's declarative polymorphism — `@JsonTypeInfo` + `@JsonSubTypes` — expresses
/// this enum's wire form, which is the model the Java emitter uses.
///
/// The declarative form matters because Jackson resolves a serializer by the value's *runtime*
/// class. A custom serializer on the sealed base has to be cancelled on every subclass
/// (`using = JsonSerializer.None::class`) or it recurses through `valueToTree`, and that reset is
/// exactly what a `List<Base>` erased to `Object` finds — so the tag-writing code never runs.
/// `@JsonTypeInfo` is inherited by the subclasses instead of suppressed, so it fires on runtime
/// dispatch.
///
/// `@JsonTypeInfo(Id.NAME, property = tag)` writes the tag *beside* the payload's fields, which is
/// serde's *internal* tagging and nothing else; and a newtype variant's payload is not a bean with
/// fields to sit beside. Both stay on the hand-written codecs. Same predicate as the Java
/// backend's `needs_unwrapped`. ~keep
fn uses_declarative_polymorphism(en: &EnumDef, repr: &SerdeEnumRepr) -> bool {
    matches!(repr, SerdeEnumRepr::Internal { .. }) && !en.variants.iter().any(is_newtype_variant)
}

/// [`uses_declarative_polymorphism`] for callers that hold only the enum.
///
/// Lets the DTO emitter skip the `@field:JsonSerialize(`as`/`contentAs` = Sealed::class)`
/// annotation for these types. That annotation exists to pin the *declared* type so the custom
/// base serializer is reached; a declarative type has none, so pinning it would ask Jackson to
/// serialize the field through the abstract base — which has no properties of its own. Java
/// annotates no field this way for the same reason. ~keep
pub(crate) fn enum_uses_declarative_polymorphism(en: &EnumDef) -> bool {
    uses_declarative_polymorphism(en, &crate::codegen::serde_enum_repr::serde_enum_repr(en))
}

fn push_declarative_polymorphism_annotations(out: &mut String, en: &EnumDef, tag: &str) {
    out.push_str("@com.fasterxml.jackson.annotation.JsonTypeInfo(use = ");
    out.push_str("com.fasterxml.jackson.annotation.JsonTypeInfo.Id.NAME, property = \"");
    out.push_str(&escape_kotlin_string(tag));
    out.push_str("\", visible = false)\n");

    let subtypes: Vec<String> = en
        .variants
        .iter()
        .map(|variant| {
            let discriminator = wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                en.serde_rename_all.as_deref(),
            );
            format!(
                "    com.fasterxml.jackson.annotation.JsonSubTypes.Type(value = {}.{}::class, name = \"{}\")",
                en.name,
                variant.name,
                escape_kotlin_string(&discriminator)
            )
        })
        .collect();
    out.push_str("@com.fasterxml.jackson.annotation.JsonSubTypes(\n");
    out.push_str(&subtypes.join(",\n"));
    out.push_str("\n)\n");

    out.push_str("@com.fasterxml.jackson.annotation.JsonIgnoreProperties(ignoreUnknown = true)\n");
}

fn singleton_deserializer_name(enum_name: &str, variant_name: &str) -> String {
    format!("{enum_name}{variant_name}Deserializer")
}

/// Emit a deserializer that returns a unit variant's singleton rather than a fresh instance.
///
/// A unit variant is a Kotlin `object`, whose equality is identity. Jackson's bean path reaches
/// the private constructor and builds a *second* instance, so `decoded == Enum.Variant` stops
/// holding — a regression against the hand-written codec this path replaces, and one the Java
/// emitter never has because its unit variants are value-equal empty records. ~keep
fn push_singleton_variant_deserializer(out: &mut String, enum_name: &str, variant_name: &str) {
    let class_name = singleton_deserializer_name(enum_name, variant_name);
    out.push_str(&format!(
        "\nprivate class {class_name} : \
         com.fasterxml.jackson.databind.deser.std.StdDeserializer<{enum_name}.{variant_name}>\
         ({enum_name}.{variant_name}::class.java) {{\n\
         \x20   override fun deserialize(\n\
         \x20       parser: com.fasterxml.jackson.core.JsonParser,\n\
         \x20       ctx: com.fasterxml.jackson.databind.DeserializationContext,\n\
         \x20   ): {enum_name}.{variant_name} {{\n\
         \x20       parser.skipChildren()\n\
         \x20       return {enum_name}.{variant_name}\n\
         \x20   }}\n\
         }}\n"
    ));
}

/// True when a field's name is a tuple-field index (e.g. `"0"`, `"_0"`).
pub(super) fn is_tuple_field_name(name: &str) -> bool {
    let stripped = name.trim_start_matches('_');
    !stripped.is_empty() && stripped.chars().all(|c| c.is_ascii_digit())
}

/// Return the simple Kotlin class name that Jackson can deserialise a TypeRef into
/// using `readTreeAsValue(node, <name>::class.java)`.
/// For user-defined Named types it is the short class name (same package, no import needed).
pub(super) fn kotlin_class_name_for_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "String".to_string(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "Boolean".to_string(),
                PrimitiveType::U8 | PrimitiveType::I8 => "Byte".to_string(),
                PrimitiveType::U16 | PrimitiveType::I16 => "Short".to_string(),
                PrimitiveType::U32 | PrimitiveType::I32 => "Int".to_string(),
                PrimitiveType::U64 | PrimitiveType::I64 | PrimitiveType::Usize | PrimitiveType::Isize => {
                    "Long".to_string()
                }
                PrimitiveType::F32 => "Float".to_string(),
                PrimitiveType::F64 => "Double".to_string(),
            }
        }
        TypeRef::Named(n) => n.clone(),
        TypeRef::Vec(_) => "List".to_string(),
        TypeRef::Map(_, _) => "Map".to_string(),
        _ => "Any".to_string(),
    }
}

/// Complete Kotlin type for a newtype variant payload, including generic arguments.
///
/// Unlike [`kotlin_class_name_for_type`], this keeps `Vec`/`Map` element types, so a decoder
/// declaration can never collapse to a bare `List`/`Map` type argument.
pub(super) fn kotlin_payload_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Vec(inner) => format!("kotlin.collections.List<{}>", kotlin_payload_type(inner)),
        TypeRef::Map(key, value) => format!(
            "kotlin.collections.Map<{}, {}>",
            kotlin_payload_type(key),
            kotlin_payload_type(value)
        ),
        TypeRef::Optional(inner) => format!("{}?", kotlin_payload_type(inner)),
        other => kotlin_class_name_for_type(other),
    }
}

/// A Java type that carries the complete payload type into Jackson.
///
/// Scalar arguments are wrapped in `constructType`, so a nested `List<Map<String, Int>>` never
/// falls back to a raw `List::class.java` that has lost its element type.
fn payload_java_type_argument(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Vec(_) | TypeRef::Map(_, _) => payload_container_java_type(ty),
        TypeRef::Optional(inner) => payload_java_type_argument(inner),
        other => format!(
            "ctx.typeFactory.constructType({}::class.java)",
            kotlin_class_name_for_type(other)
        ),
    }
}

/// The `JavaType` expression for a `Vec`/`Map` payload with full generic arguments.
fn payload_container_java_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Vec(inner) => format!(
            "ctx.typeFactory.constructCollectionType(List::class.java, {})",
            payload_java_type_argument(inner)
        ),
        TypeRef::Map(key, value) => format!(
            "ctx.typeFactory.constructMapType(Map::class.java, {}, {})",
            payload_java_type_argument(key),
            payload_java_type_argument(value)
        ),
        TypeRef::Optional(inner) => payload_container_java_type(inner),
        other => format!("{}::class.java", kotlin_class_name_for_type(other)),
    }
}

/// Expression that decodes a newtype variant payload node into its declared Kotlin type.
///
/// A container payload passes a constructed `JavaType`, so Jackson recovers the element type.
/// The scalar form keeps the existing `<Class>::class.java` shape. The explicit type argument is
/// always non-null: `Class` is invariant, so `readTreeAsValue<String?>(..., String::class.java)`
/// does not compile on Kotlin 2.4. The Java method returns a platform type, so a JSON `null` still
/// flows into the variant's nullable constructor parameter.
pub(super) fn payload_decode_expression(ty: &TypeRef, payload: &str) -> String {
    let kotlin_type = kotlin_payload_type(ty);
    let kotlin_type = kotlin_type.trim_end_matches('?');
    let base = match ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    let java_type = match base {
        TypeRef::Vec(_) | TypeRef::Map(_, _) => payload_container_java_type(base),
        other => format!("{}::class.java", kotlin_class_name_for_type(other)),
    };
    format!("ctx.readTreeAsValue<{kotlin_type}>({payload}, {java_type})")
}
