//! JSON forms of enum values: Jason has no context for an atom's containing serde tag and cannot
//! encode the `{variant, payload}` tuples of a `NifTaggedEnum`.

use super::super::json_values::{elixir_safe_atom, elixir_variant_atom};
use super::{escape_elixir_string_literal, flat_data_enum_discriminator, is_flat_data_enum};
use crate::backends::rustler::template_env;
use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, TypeRef};
use ahash::AHashSet;

/// Enums whose Elixir runtime value is not their JSON form, so encoders must call `to_json/1`:
/// non-flat data enums, and unit enums serde writes as a tagged object.
pub(crate) fn json_value_enum_names(api: &ApiSurface) -> AHashSet<String> {
    api.enums
        .iter()
        .filter(|enum_def| {
            if enum_def.variants.iter().any(|variant| !variant.fields.is_empty()) {
                !is_flat_data_enum(enum_def)
            } else {
                is_tagged_object(enum_def)
            }
        })
        .map(|enum_def| enum_def.name.clone())
        .collect()
}

pub(super) fn is_tagged_object(enum_def: &EnumDef) -> bool {
    matches!(
        serde_enum_repr(enum_def),
        SerdeEnumRepr::Internal { .. } | SerdeEnumRepr::Adjacent { .. }
    )
}

/// Internally tagged enums, whose runtime atom or tuple has lost the tag when it is returned on
/// its own rather than inside a struct with a `Jason.Encoder`.
pub(crate) fn tagged_return_enum_names(api: &ApiSurface) -> AHashSet<String> {
    api.enums
        .iter()
        .filter(|enum_def| {
            matches!(serde_enum_repr(enum_def), SerdeEnumRepr::Internal { .. }) && !is_flat_data_enum(enum_def)
        })
        .map(|enum_def| enum_def.name.clone())
        .collect()
}

/// The pipeline step turning a NIF call's result into serde's map form, when `return_type`
/// holds one of `enums`. `ok_tuple` says the call yields `{:ok, value}` or an error tuple.
pub(crate) fn elixir_enum_return_pipe(
    return_type: &TypeRef,
    ok_tuple: bool,
    app_module: &str,
    enums: &AHashSet<String>,
) -> Option<String> {
    let converted = elixir_enum_json_transform_expr("value", return_type, false, app_module, enums)?;
    Some(if ok_tuple {
        format!("|> then(fn\n      {{:ok, value}} -> {{:ok, {converted}}}\n      error -> error\n    end)")
    } else {
        format!("|> then(fn value -> {converted} end)")
    })
}

/// `spec` with each of `enums`' types widened to the map a returned value is converted to.
pub(crate) fn elixir_enum_return_spec(spec: &str, app_module: &str, enums: &AHashSet<String>) -> String {
    enums.iter().fold(spec.to_string(), |spec, name| {
        spec.replace(&format!("{app_module}.{name}.t()"), "map()")
    })
}

/// The variant payload with every nested enum value replaced by its JSON form.
fn payload_with_converted_enums(
    variant: &EnumVariant,
    app_module: &str,
    json_value_enums: &AHashSet<String>,
) -> String {
    let convert = |expr: &str, ty: &TypeRef, optional: bool| {
        elixir_enum_json_transform_expr(expr, ty, optional, app_module, json_value_enums)
    };
    if variant.is_tuple {
        return variant
            .fields
            .first()
            .filter(|_| variant.fields.len() == 1)
            .and_then(|field| convert("payload", &field.ty, field.optional))
            .unwrap_or_else(|| "payload".to_string());
    }
    variant.fields.iter().fold("payload".to_string(), |payload, field| {
        match convert("nested", &field.ty, field.optional) {
            Some(expr) => format!(
                "__alef_replace({payload}, :{}, fn nested -> {expr} end)",
                crate::backends::rustler::elixir_escape::elixir_atom_body(&field.name)
            ),
            None => payload,
        }
    })
}

/// Rewrite a struct field value into the JSON-compatible value its type needs before Jason
/// encodes it. Non-flat `NifTaggedEnum` values are atoms/tuples in Elixir, so a field referencing
/// one goes through that enum module's generated `to_json/1` helper, recursing through
/// `Option`, `Vec` and map values.
pub(super) fn elixir_enum_json_transform_expr(
    expr: &str,
    ty: &TypeRef,
    optional: bool,
    app_module: &str,
    json_value_enums: &AHashSet<String>,
) -> Option<String> {
    let wrap_optional = |inner: String, source: &str| {
        if optional {
            format!("case {source} do\n            nil -> nil\n            alef_value -> {inner}\n          end")
        } else {
            inner
        }
    };
    match ty {
        TypeRef::Named(name) if json_value_enums.contains(name) => {
            let source = if optional { "alef_value" } else { expr };
            Some(wrap_optional(format!("{app_module}.{name}.to_json({source})"), expr))
        }
        TypeRef::Optional(inner) => {
            let transformed =
                elixir_enum_json_transform_expr("alef_value", inner, false, app_module, json_value_enums)?;
            Some(format!(
                "case {expr} do\n            nil -> nil\n            alef_value -> {transformed}\n          end"
            ))
        }
        TypeRef::Vec(inner) => {
            let item = elixir_enum_json_transform_expr("alef_item", inner, false, app_module, json_value_enums)?;
            let source = if optional { "alef_value" } else { expr };
            let mapped = format!("Enum.map({source}, fn alef_item -> {item} end)");
            Some(wrap_optional(mapped, expr))
        }
        TypeRef::Map(_, value) => {
            let item = elixir_enum_json_transform_expr("alef_item", value, false, app_module, json_value_enums)?;
            let source = if optional { "alef_value" } else { expr };
            let mapped = format!("Map.new({source}, fn {{alef_key, alef_item}} -> {{alef_key, {item}}} end)");
            Some(wrap_optional(mapped, expr))
        }
        _ => None,
    }
}

/// Emit the module-local `to_json/1` converter for a non-flat `NifTaggedEnum` (a data enum
/// whose Elixir runtime value is an atom for unit variants and `{:variant, payload}` for data
/// variants). Jason cannot encode tuples and has no context for an atom's containing serde tag,
/// so the parent struct encoder calls this helper on fields of this type. ~keep
pub(super) fn elixir_nonflat_enum_to_json(
    enum_def: &EnumDef,
    declared_variants: &[&EnumVariant],
    app_module: &str,
    json_value_enums: &AHashSet<String>,
) -> String {
    use crate::backends::rustler::elixir_escape::{elixir_atom_body, escape_elixir_string_literal};
    use crate::codegen::naming::{wire_field_name, wire_variant_value};

    let repr = serde_enum_repr(enum_def);
    let mut out = String::from("\n  @doc false\n");
    let mut has_data = false;
    for variant in declared_variants {
        let atom = elixir_variant_atom(&variant.name);
        let wire = escape_elixir_string_literal(&wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            enum_def.serde_rename_all.as_deref(),
        ));
        let variant_repr = if variant.serde_untagged {
            SerdeEnumRepr::Untagged
        } else {
            repr.clone()
        };
        if variant.fields.is_empty() {
            let json = match &variant_repr {
                SerdeEnumRepr::External => format!("\"{wire}\""),
                SerdeEnumRepr::Internal { tag } | SerdeEnumRepr::Adjacent { tag, .. } => {
                    format!("%{{\"{}\" => \"{wire}\"}}", escape_elixir_string_literal(tag))
                }
                SerdeEnumRepr::Untagged => "nil".to_string(),
            };
            out.push_str(&format!("  def to_json(:{atom}), do: {json}\n"));
            continue;
        }
        has_data = true;
        let rename_entries: Vec<String> = variant
            .fields
            .iter()
            .filter_map(|field| {
                let wire_field = wire_field_name(&field.name, field.serde_rename.as_deref(), None);
                (wire_field != field.name).then(|| {
                    format!(
                        ":{} => \"{}\"",
                        elixir_atom_body(&field.name),
                        escape_elixir_string_literal(&wire_field)
                    )
                })
            })
            .collect();
        let renames = if rename_entries.is_empty() {
            "%{}".to_string()
        } else {
            format!("%{{{}}}", rename_entries.join(", "))
        };
        let source = payload_with_converted_enums(variant, app_module, json_value_enums);
        let payload = format!("__alef_wire_payload({source}, {renames})");
        let body = match &variant_repr {
            SerdeEnumRepr::External => format!("%{{\"{wire}\" => {payload}}}"),
            SerdeEnumRepr::Internal { tag } => format!(
                "__alef_merge_tag({payload}, \"{}\", \"{wire}\")",
                escape_elixir_string_literal(tag)
            ),
            SerdeEnumRepr::Adjacent { tag, content } => format!(
                "%{{\"{}\" => \"{wire}\", \"{}\" => {payload}}}",
                escape_elixir_string_literal(tag),
                escape_elixir_string_literal(content)
            ),
            SerdeEnumRepr::Untagged => payload,
        };
        out.push_str(&format!("  def to_json({{:{atom}, payload}}) do\n    {body}\n  end\n"));
    }
    out.push_str("  def to_json(value), do: value\n");
    if out.contains("__alef_replace(") {
        // A helper, not an inline `Map.replace_lazy`: that would type the payload as a map and
        // make the non-map clauses below unreachable to the Elixir compiler. ~keep
        out.push_str(
            "\n  defp __alef_replace(%{} = data, key, fun), do: Map.replace_lazy(data, key, fun)\n\n  \
             defp __alef_replace(value, _key, _fun), do: value\n",
        );
    }
    if has_data {
        out.push_str(
            "\n  defp __alef_wire_payload(%{} = data, renames) do\n    \
             Enum.reduce(data, %{}, fn {key, value}, acc ->\n      \
             wire_key =\n        \
             if is_atom(key), do: Map.get(renames, key, Atom.to_string(key)), else: to_string(key)\n\n      \
             Map.put(acc, wire_key, value)\n    \
             end)\n  \
             end\n\n  \
             defp __alef_wire_payload(value, _renames), do: value\n\n  \
             defp __alef_merge_tag(%{} = payload, tag, wire), do: Map.put(payload, tag, wire)\n\n  \
             defp __alef_merge_tag(_payload, tag, wire), do: %{tag => wire}\n",
        );
    }
    out
}

/// Emit `defimpl Jason.Encoder` for a flat `NifStruct` enum.
///
/// The flat map exists only at the NIF boundary. A DTO that carries this enum is Jason-encoded
/// into the serde JSON the NIF deserializes. The encoder therefore emits
/// [`serde_enum_repr`]'s shape instead of the flat map. External tagging is the bare wire string
/// or `{"Variant": payload}`. Internal and adjacent tagging key the variant under the tag, and
/// untagged is the payload alone. A variant-level `#[serde(untagged)]` overrides the container
/// representation for that variant only, so each clause selects its own shape.
pub(super) fn elixir_flat_enum_jason_encoder(
    enum_def: &crate::core::ir::EnumDef,
    app_module: &str,
    declared_variants: &[&EnumVariant],
) -> String {
    let repr = serde_enum_repr(enum_def);
    let discriminator = elixir_safe_atom(flat_data_enum_discriminator(enum_def));
    let mut clauses = String::new();
    let mut needs_merge_payload = false;

    for variant in declared_variants {
        let variant_repr = if variant.serde_untagged {
            SerdeEnumRepr::Untagged
        } else {
            repr.clone()
        };
        let wire = escape_elixir_string_literal(&crate::codegen::naming::wire_variant_value(
            &variant.name,
            variant.serde_rename.as_deref(),
            enum_def.serde_rename_all.as_deref(),
        ));
        let is_unit = variant.fields.is_empty();
        let json = match &variant_repr {
            SerdeEnumRepr::External if is_unit => format!("\"{wire}\""),
            SerdeEnumRepr::External => format!("%{{\"{wire}\" => payload}}"),
            SerdeEnumRepr::Internal { tag } => {
                let tag = escape_elixir_string_literal(tag);
                let tagged = format!("%{{\"{tag}\" => \"{wire}\"}}");
                if is_unit {
                    tagged
                } else {
                    needs_merge_payload = true;
                    format!("merge_payload({tagged}, payload)")
                }
            }
            SerdeEnumRepr::Adjacent { tag, content } => {
                let tag = escape_elixir_string_literal(tag);
                if is_unit {
                    format!("%{{\"{tag}\" => \"{wire}\"}}")
                } else {
                    let content = escape_elixir_string_literal(content);
                    format!("%{{\"{tag}\" => \"{wire}\", \"{content}\" => payload}}")
                }
            }
            SerdeEnumRepr::Untagged if is_unit => "nil".to_string(),
            SerdeEnumRepr::Untagged => "payload".to_string(),
        };
        if is_unit {
            clauses.push_str(&format!(
                "    def encode(%{{{discriminator}: \"{wire}\"}}, opts) do\n      Jason.Encoder.encode({json}, opts)\n    end\n"
            ));
        } else {
            let payload_key = crate::codegen::naming::pascal_to_snake(&variant.name);
            clauses.push_str(&format!(
                "    def encode(%{{{discriminator}: \"{wire}\", {payload_key}: payload}}, opts) do\n      Jason.Encoder.encode({json}, opts)\n    end\n"
            ));
        }
    }

    template_env::render(
        "elixir_flat_enum_jason_encoder.jinja",
        crate::alef_context! {
            app_module => app_module,
            enum_name => &enum_def.name,
            clauses => &clauses,
            needs_merge_payload => needs_merge_payload,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::FieldDef;

    fn tagged(name: &str, variants: Vec<EnumVariant>) -> EnumDef {
        EnumDef {
            name: name.to_string(),
            serde_tag: Some("kind".to_string()),
            variants,
            ..EnumDef::default()
        }
    }

    fn unit(name: &str) -> EnumVariant {
        EnumVariant {
            name: name.to_string(),
            ..EnumVariant::default()
        }
    }

    #[test]
    fn a_tagged_enum_with_only_unit_variants_needs_its_tag_restored() {
        let api = ApiSurface {
            enums: vec![tagged("Level", vec![unit("Low")])],
            ..ApiSurface::default()
        };

        assert!(json_value_enum_names(&api).contains("Level"));
    }

    #[test]
    fn a_nested_enum_inside_a_variant_payload_is_converted() {
        let variant = EnumVariant {
            name: "Wrap".to_string(),
            fields: vec![FieldDef {
                name: "strategy".to_string(),
                ty: TypeRef::Named("Strategy".to_string()),
                ..FieldDef::default()
            }],
            ..EnumVariant::default()
        };
        let enums = AHashSet::from_iter(["Strategy".to_string()]);

        let rendered =
            elixir_nonflat_enum_to_json(&tagged("Outer", vec![variant.clone()]), &[&variant], "Demo", &enums);

        assert!(
            rendered.contains("__alef_replace(payload, :strategy, fn nested -> Demo.Strategy.to_json(nested) end)"),
            "{rendered}"
        );
    }

    #[test]
    fn an_optional_collection_maps_the_unwrapped_value() {
        let enums = AHashSet::from_iter(["Strategy".to_string()]);
        let ty = TypeRef::Vec(Box::new(TypeRef::Named("Strategy".to_string())));

        let rendered = elixir_enum_json_transform_expr("value", &ty, true, "Demo", &enums).expect("transform");

        assert!(rendered.contains("alef_value -> Enum.map(alef_value,"), "{rendered}");
    }
}
