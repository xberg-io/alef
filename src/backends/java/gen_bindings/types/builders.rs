use crate::backends::java::type_map::{java_boxed_type, java_type};
use crate::codegen::java_literal::escape_java_string_literal;
use crate::codegen::naming::{
    field_is_flattened_json_bag, field_uses_duration_map_wire, to_class_name, wire_field_name,
};
use crate::codegen::shared::binding_fields;
use crate::core::config::{JavaBuilderMode, TraitBridgeConfig};
use crate::core::ir::{DefaultValue, PrimitiveType, TypeDef, TypeRef};
use ahash::AHashSet;

use super::shared::{is_options_field_bridge, options_field_bridge_trait_name, resolve_field_type};
use crate::backends::java::gen_bindings::helpers::{
    boxes_to_carry_literal_default, format_optional_value, is_serde_default_marker, safe_java_field_name,
    serde_default_collection_literal,
};

pub(super) const BUILDER_AUTO_THRESHOLD: usize = 8;

/// Check if a field type is complex (nested object, collection of complex types, etc.).
fn is_complex_field_type(ty: &TypeRef) -> bool {
    matches!(
        ty,
        TypeRef::Named(_) | TypeRef::Vec(_) | TypeRef::Map(_, _) | TypeRef::Json
    )
}

/// Decide whether to emit a builder for this type based on its field count and configuration.
pub(super) fn should_emit_builder(typ: &TypeDef, builder_mode: JavaBuilderMode) -> bool {
    match builder_mode {
        JavaBuilderMode::Always => true,
        JavaBuilderMode::Never => false,
        JavaBuilderMode::Auto => {
            if typ.has_serde {
                return true;
            }

            if !typ.has_default {
                return false;
            }

            let visible_fields: Vec<_> = binding_fields(&typ.fields).collect();
            let field_count = visible_fields.len();

            // A flattened any-property bag needs the builder's `@JsonAnySetter` to be read back.
            if visible_fields.iter().any(|f| field_is_flattened_json_bag(f)) {
                return true;
            }

            if field_count >= BUILDER_AUTO_THRESHOLD {
                return true;
            }

            if field_count >= 5 {
                return visible_fields.iter().any(|f| is_complex_field_type(&f.ty));
            }

            false
        }
    }
}

/// Emit a Javadoc comment block into `out` at the given indentation level.
///
/// `indent` is the leading whitespace prepended to each line (e.g. `""` for
/// top-level declarations, `"    "` for class members).  Does nothing when
/// `doc` is empty.
/// Generate the Jackson POJO builder as a nested static class body, indented with 4 spaces.
///
/// The returned string is meant to be inlined inside the owning record class body — it does NOT
/// include a file header or import block.  All imports required by the builder body (e.g.
/// `@JsonPOJOBuilder`, `@JsonProperty`, `Optional`) must be added by the caller
/// (`gen_record_type`) to the combined file's import block.
pub(super) fn gen_builder_nested_class(
    typ: &TypeDef,
    trait_bridges: &[TraitBridgeConfig],
    enum_defaults: &ahash::AHashMap<String, crate::extract::default_value_for_enum::DefaultEnumVariant>,
    sealed_interface_names: &AHashSet<String>,
    visible_type_names: &std::collections::HashSet<&str>,
) -> String {
    let mut body = String::with_capacity(2048);

    body.push_str("    /** Jackson builder for ");
    body.push_str(&typ.name);
    body.push_str(" deserialization. */\n");
    body.push_str("    @com.fasterxml.jackson.annotation.JsonIgnoreProperties(ignoreUnknown = true)\n");
    body.push_str("    @JsonPOJOBuilder(withPrefix = \"with\", buildMethodName = \"build\")\n");
    body.push_str("    public static final class Builder {\n");
    body.push('\n');

    for field in binding_fields(&typ.fields) {
        let field_name = safe_java_field_name(&field.name);

        if field.name.starts_with('_') && field.name[1..].chars().all(|c| c.is_ascii_digit())
            || field.name.chars().next().is_none_or(|c| c.is_ascii_digit())
        {
            continue;
        }

        let visitor_trait_name =
            options_field_bridge_trait_name(typ.name.as_str(), field.name.as_str(), &field.ty, trait_bridges);
        let is_visitor_field = visitor_trait_name.is_some();

        // A flattened `serde_json::Value`, or map of them — store as
        let is_flattened_json = field_is_flattened_json_bag(field);

        // Similarly, non-optional fields with #[serde(default)] use boxed types so that
        let has_serde_default = is_serde_default_marker(field.default.as_deref());

        // alef could not read the real value out of `impl Default`: no Java literal can restore
        // it, so this field must box (to carry `null` as "not set") and never fall through to
        // the type-zero table below — a zero there would ship a value the source never
        // specified, underneath a doc comment quoting the real (unreadable) Rust default. ~keep
        // `TupleVariant`/`StructVariant` are resolved values (alef read them), not `Unresolved`,
        // but this backend has no per-argument Java expression for "construct enum variant X
        // with these field values" either — the type-zero table below has no arm for them, and
        // without this guard they would fall to its `_ => "0"` catch-all exactly like
        // `Unresolved` used to. Grouping them here is what keeps that incidental safety net from
        // becoming load-bearing. ~keep
        let is_unresolved_default = matches!(
            &field.typed_default,
            Some(DefaultValue::Unresolved(_) | DefaultValue::TupleVariant(..) | DefaultValue::StructVariant(..))
        );

        let resolved_field_ty = resolve_field_type(&field.ty, visible_type_names);

        let field_is_optional_in_binding = field.optional && !matches!(resolved_field_ty, TypeRef::Optional(_));
        let field_type = if is_visitor_field {
            format!(
                "Optional<{}>",
                visitor_trait_name.expect("visitor field type is resolved")
            )
        } else if is_flattened_json {
            "Map<String, Object>".to_string()
        } else if matches!(resolved_field_ty, TypeRef::Optional(_)) {
            format!("Optional<{}>", java_boxed_type(&resolved_field_ty))
        } else if field_is_optional_in_binding {
            java_boxed_type(&resolved_field_ty).to_string()
        } else if matches!(resolved_field_ty, TypeRef::Duration) {
            java_boxed_type(&resolved_field_ty).to_string()
        } else if has_serde_default
            || is_unresolved_default
            || boxes_to_carry_literal_default(&field.ty, field.typed_default.as_ref())
        {
            // Non-optional fields with #[serde(default)], an unresolved default, or a literal
            // default use boxed types so null can represent "not set"
            java_boxed_type(&resolved_field_ty).to_string()
        } else {
            java_type(&resolved_field_ty).to_string()
        };

        let default_value = if is_visitor_field {
            "Optional.empty()".to_string()
        } else if is_flattened_json {
            "new java.util.HashMap<>()".to_string()
        } else if field_is_optional_in_binding {
            "null".to_string()
        } else if !field.optional && is_unresolved_default {
            // Always `null`, regardless of `field.default`/type kind — never consult the
            // enum-default lookup or the type-zero table below, both of which would fabricate a
            // value alef never actually read. ~keep
            "null".to_string()
        } else if field.optional {
            // when a field carries #[serde(default)] — they must NOT be emitted as a
            if let Some(default) = &field.default
                && !is_serde_default_marker(Some(default))
            {
                format_optional_value(&field.ty, default)
            } else {
                "Optional.empty()".to_string()
            }
        } else {
            if let Some(default) = &field.default
                && !is_serde_default_marker(Some(default))
            {
                match (&field.ty, &field.typed_default) {
                    (
                        TypeRef::Primitive(
                            PrimitiveType::U64 | PrimitiveType::I64 | PrimitiveType::Usize | PrimitiveType::Isize,
                        ),
                        Some(DefaultValue::IntLiteral(value)),
                    ) => format!("{value}L"),
                    _ => default.clone(),
                }
            } else if is_serde_default_marker(field.default.as_deref()) {
                // Field has #[serde(default)]: special handling per type.
                if matches!(&field.ty, TypeRef::Named(_)) {
                    // Non-optional enum field with #[serde(default)].
                    match &field.ty {
                        TypeRef::Named(name) => enum_defaults
                            .get(name.as_str())
                            .map(|variant_meta| {
                                if sealed_interface_names.contains(name.as_str()) {
                                    // Sealed-interface variants are record *class* names, not
                                    // enum constants — Java idiom keeps these PascalCase, so
                                    // this arm must not run them through the constant-casing
                                    // authority below. ~keep
                                    let variant_name = &variant_meta.variant_name;
                                    if variant_meta.is_zero_field {
                                        format!("new {name}.{variant_name}()")
                                    } else {
                                        "null".to_string()
                                    }
                                } else {
                                    // Plain `enum` constants: cased through the shared casing
                                    // authority so this reference always agrees with the
                                    // constant `enums::gen_enum_class` declares. ~keep
                                    let variant_name = crate::codegen::naming::public_host_identifier(
                                        crate::core::config::Language::Java,
                                        crate::codegen::naming::PublicIdentifierKind::EnumVariant,
                                        &variant_meta.variant_name,
                                    );
                                    format!("{name}.{variant_name}")
                                }
                            })
                            .unwrap_or_else(|| "null".to_string()),
                        _ => "null".to_string(),
                    }
                } else if field.serde_skip_serializing_if {
                    // Non-optional, non-enum field with `#[serde(default, skip_serializing_if =
                    // "...")]` (e.g. `#[serde(default, skip_serializing_if = "Vec::is_empty")]
                    // children: Vec<T>`). `skip_serializing_if` is what makes the wire key
                    // actually go missing on an empty collection, so this arm must build the same
                    // empty collection the plain non-defaulted arm below already emits for
                    // `TypeRef::Vec`/`TypeRef::Map` — a bare `"null"` here made every such
                    // builder default the field to `null`, leaving the Java DTO's `children`
                    // genuinely null instead of an empty list and throwing
                    // `NullPointerException` on `.isEmpty()`.
                    //
                    // A bare `#[serde(default)]` with no `skip_serializing_if` has no such
                    // failure mode — the field stays `@Nullable` with no eager initializer here,
                    // matching the nullable-without-eager-default contract this backend uses for
                    // every other `#[serde(default)]` field (see `is_serde_default_marker`'s
                    // doc). Applying `List.of()`/`Map.of()` unconditionally would silently ship a
                    // non-null value for a field callers never set, which
                    // `@JsonInclude(NON_ABSENT)` would then never drop from the wire.
                    //
                    // Delegates to `serde_default_collection_literal` so `records.rs`'s
                    // `@Nullable`-on-the-record-component decision and compact-constructor restore
                    // use this exact same value — otherwise the record component and the builder
                    // default drift independently, which is how `@Nullable List<T> children` ended
                    // up next to a builder that never actually produces a null `children`. ~keep
                    // Folded string-list defaults are restored faithfully; unknown defaults
                    // remain null so Rust's serde supplies the value. ~keep
                    serde_default_collection_literal(&field.ty, true, true, field.typed_default.as_ref())
                        .unwrap_or_else(|| "null".to_string())
                } else {
                    "null".to_string()
                }
            } else {
                match &field.ty {
                    TypeRef::Path => "null".to_string(),
                    TypeRef::String | TypeRef::Char => match &field.typed_default {
                        Some(DefaultValue::StringLiteral(s)) => {
                            format!("\"{}\"", escape_java_string_literal(s))
                        }
                        _ => "\"\"".to_string(),
                    },
                    TypeRef::Json => "null".to_string(),
                    TypeRef::Bytes => "new byte[0]".to_string(),
                    TypeRef::Primitive(p) => match p {
                        PrimitiveType::Bool => match &field.typed_default {
                            Some(DefaultValue::BoolLiteral(b)) => b.to_string(),
                            _ => "false".to_string(),
                        },
                        PrimitiveType::F32 => "0.0f".to_string(),
                        PrimitiveType::F64 => "0.0".to_string(),
                        _ => "0".to_string(),
                    },
                    TypeRef::Vec(_) => "List.of()".to_string(),
                    TypeRef::Map(_, _) => "Map.of()".to_string(),
                    TypeRef::Optional(_) => "Optional.empty()".to_string(),
                    TypeRef::Duration => "null".to_string(),
                    _ => "null".to_string(),
                }
            }
        };

        let wire_name: Option<String> = if is_flattened_json {
            None
        } else {
            let wire = wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                typ.serde_rename_all.as_deref(),
            );
            if field.serde_rename.is_some() || typ.serde_rename_all.is_some() || field_name != wire {
                Some(wire)
            } else {
                None
            }
        };
        if let Some(wire) = wire_name {
            body.push_str("        @JsonProperty(\"");
            body.push_str(&escape_java_string_literal(&wire));
            body.push_str("\")\n");
        }

        let needs_nullable_annotation = !is_visitor_field
            && (field_is_optional_in_binding
                || matches!(resolved_field_ty, TypeRef::Duration)
                || is_unresolved_default
                || (has_serde_default && !matches!(resolved_field_ty, TypeRef::Optional(_))));

        body.push_str("        ");
        let nullable_at_leading_pos = needs_nullable_annotation && !field_type.contains('.');
        if nullable_at_leading_pos {
            body.push_str("@Nullable ");
        }
        body.push_str("private ");
        if needs_nullable_annotation && !nullable_at_leading_pos {
            if let Some(idx) = field_type.rfind('.') {
                let (pkg, simple) = field_type.split_at(idx);
                let simple = simple.trim_start_matches('.');
                body.push_str(pkg);
                body.push_str(".@Nullable ");
                body.push_str(simple);
                body.push(' ');
                body.push_str(&field_name);
            } else {
                body.push_str("@Nullable ");
                body.push_str(&field_type);
                body.push(' ');
                body.push_str(&field_name);
            }
        } else {
            body.push_str(&field_type);
            body.push(' ');
            body.push_str(&field_name);
        }

        let is_redundant_default = default_value == "null"
            || default_value == "false"
            || default_value == "0"
            || default_value == "0L"
            || default_value == "0.0"
            || default_value == "0.0f"
            || default_value == "\"\"";
        if !is_redundant_default {
            body.push_str(" = ");
            body.push_str(&default_value);
        }
        body.push_str(";\n");
    }

    body.push('\n');

    for field in binding_fields(&typ.fields) {
        if field.name.starts_with('_') && field.name[1..].chars().all(|c| c.is_ascii_digit())
            || field.name.chars().next().is_none_or(|c| c.is_ascii_digit())
        {
            continue;
        }

        let field_name = safe_java_field_name(&field.name);
        let field_name_pascal = to_class_name(&field.name);
        let visitor_trait_name =
            options_field_bridge_trait_name(typ.name.as_str(), field.name.as_str(), &field.ty, trait_bridges);
        let is_visitor_field = visitor_trait_name.is_some();
        let is_flattened_json = field_is_flattened_json_bag(field);
        let has_serde_default = is_serde_default_marker(field.default.as_deref());
        // `TupleVariant`/`StructVariant` are resolved values (alef read them), not `Unresolved`,
        // but this backend has no per-argument Java expression for "construct enum variant X
        // with these field values" either — the type-zero table below has no arm for them, and
        // without this guard they would fall to its `_ => "0"` catch-all exactly like
        // `Unresolved` used to. Grouping them here is what keeps that incidental safety net from
        // becoming load-bearing. ~keep
        let is_unresolved_default = matches!(
            &field.typed_default,
            Some(DefaultValue::Unresolved(_) | DefaultValue::TupleVariant(..) | DefaultValue::StructVariant(..))
        );

        let resolved_field_ty = resolve_field_type(&field.ty, visible_type_names);

        let field_type = if is_visitor_field {
            visitor_trait_name.expect("visitor field type is resolved")
        } else if is_flattened_json {
            "Map<String, Object>".to_string()
        } else if matches!(resolved_field_ty, TypeRef::Optional(_)) {
            java_boxed_type(&resolved_field_ty).to_string()
        } else if field.optional
            || has_serde_default
            || matches!(resolved_field_ty, TypeRef::Duration)
            || is_unresolved_default
            || boxes_to_carry_literal_default(&field.ty, field.typed_default.as_ref())
        {
            java_boxed_type(&resolved_field_ty).to_string()
        } else {
            java_type(&resolved_field_ty).to_string()
        };

        body.push_str("        /** Sets the ");
        body.push_str(&field_name);
        body.push_str(" field. */\n");
        let setter_wire_name: Option<String> = if is_flattened_json {
            None
        } else {
            let wire = wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                typ.serde_rename_all.as_deref(),
            );
            if field.serde_rename.is_some() || typ.serde_rename_all.is_some() || field_name != wire {
                Some(wire)
            } else {
                None
            }
        };
        if is_flattened_json {
            body.push_str("        @com.fasterxml.jackson.annotation.JsonIgnore\n");
        } else {
            let wire = if let Some(w) = &setter_wire_name {
                w.clone()
            } else {
                wire_field_name(
                    &field.name,
                    field.serde_rename.as_deref(),
                    typ.serde_rename_all.as_deref(),
                )
            };
            body.push_str("        @JsonProperty(\"");
            body.push_str(&escape_java_string_literal(&wire));
            body.push_str("\")\n");
        }
        // A type-level @JsonDeserialize(builder = ...) routes deserialization through this
        // setter instead of the record's canonical constructor, so the record component's own
        // Duration converter annotation (see records.rs) is invisible to Jackson here — the
        // setter needs its own copy or a Duration field silently reverts to the bare-integer
        // wire shape the core cannot parse. A field carrying `#[serde(with = "...")]` already
        // writes that bare integer, so it must not get this converter either — see
        // `crate::codegen::naming::field_uses_duration_map_wire`. ~keep
        if field_uses_duration_map_wire(field) {
            body.push_str("        @JsonDeserialize(using = DurationMillisDeserializer.class)\n");
        }
        body.push_str("        public Builder with");
        body.push_str(&field_name_pascal);
        body.push_str("(final ");
        let needs_nullable_on_param = (field.optional
            || has_serde_default
            || matches!(field.ty, TypeRef::Duration)
            || is_unresolved_default
            || boxes_to_carry_literal_default(&field.ty, field.typed_default.as_ref()))
            && !is_visitor_field;
        if needs_nullable_on_param {
            if let Some(idx) = field_type.rfind('.') {
                let (pkg, simple) = field_type.split_at(idx);
                let simple = simple.trim_start_matches('.');
                body.push_str(pkg);
                body.push_str(".@Nullable ");
                body.push_str(simple);
            } else {
                body.push_str("@Nullable ");
                body.push_str(&field_type);
            }
        } else {
            body.push_str(&field_type);
        }
        body.push_str(" value) {\n");
        let field_stored_as_optional = is_visitor_field
            || (!is_flattened_json
                && field.optional
                && matches!(resolve_field_type(&field.ty, visible_type_names), TypeRef::Optional(_)));
        if field_stored_as_optional {
            body.push_str("            this.");
            body.push_str(&field_name);
            body.push_str(" = Optional.ofNullable(value);\n");
        } else {
            // For non-optional fields with #[serde(default)] or Duration, we also accept
            body.push_str("            this.");
            body.push_str(&field_name);
            body.push_str(" = value;\n");
        }
        body.push_str("            return this;\n");
        body.push_str("        }\n");
        body.push('\n');

        if field.optional && matches!(resolved_field_ty, TypeRef::Primitive(_)) {
            body.push_str(&crate::backends::java::template_env::render(
                "record_builder_primitive_overload.jinja",
                crate::alef_context! {
                    setter_name => format!("with{field_name_pascal}"),
                    primitive_type => java_type(&resolved_field_ty),
                    boxed_type => &field_type,
                },
            ));
        }

        if is_flattened_json {
            body.push_str("        /** Absorbs unknown sibling fields (serde flatten). */\n");
            body.push_str("        @com.fasterxml.jackson.annotation.JsonAnySetter\n");
            body.push_str("        public Builder ");
            body.push_str(&field_name);
            body.push_str("Entry(final String key, final Object value) {\n");
            body.push_str("            this.");
            body.push_str(&field_name);
            body.push_str(".put(key, value);\n");
            body.push_str("            return this;\n");
            body.push_str("        }\n");
            body.push('\n');
        }
    }

    body.push_str("        /** Constructs a ");
    body.push_str(&typ.name);
    body.push_str(" instance from the builder's current state. */\n");
    body.push_str("        public ");
    body.push_str(&typ.name);
    body.push_str(" build() {\n");
    body.push_str("            return new ");
    body.push_str(&typ.name);
    body.push_str("(\n");
    let non_tuple_fields: Vec<_> = binding_fields(&typ.fields)
        .filter(|f| {
            !(f.name.starts_with('_') && f.name[1..].chars().all(|c| c.is_ascii_digit())
                || f.name.chars().next().is_none_or(|c| c.is_ascii_digit()))
        })
        .collect();
    for (i, field) in non_tuple_fields.iter().enumerate() {
        let field_name = safe_java_field_name(&field.name);
        let comma = if i < non_tuple_fields.len() - 1 { "," } else { "" };
        let is_visitor_field =
            is_options_field_bridge(typ.name.as_str(), field.name.as_str(), &field.ty, trait_bridges);
        let field_stored_as_optional = is_visitor_field
            || (!field_is_flattened_json_bag(field)
                && field.optional
                && matches!(resolve_field_type(&field.ty, visible_type_names), TypeRef::Optional(_)));
        if field_stored_as_optional {
            body.push_str("                ");
            body.push_str(&field_name);
            body.push_str(".orElse(null)");
            body.push_str(comma);
            body.push('\n');
        } else {
            body.push_str("                ");
            body.push_str(&field_name);
            body.push_str(comma);
            body.push('\n');
        }
    }
    body.push_str("            );\n");
    body.push_str("        }\n");

    body.push_str("    }\n");

    body
}
