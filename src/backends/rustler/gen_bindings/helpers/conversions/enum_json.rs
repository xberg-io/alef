//! JSON encoding of Elixir enum values and of the struct fields that hold them.

use crate::backends::rustler::elixir_escape::{elixir_atom_body, escape_elixir_string_literal};
use crate::backends::rustler::template_env;
use crate::codegen::naming::{wire_field_name, wire_variant_value};
use crate::codegen::serde_enum_repr::{SerdeEnumRepr, serde_enum_repr};
use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, TypeRef};
use ahash::AHashSet;

use super::super::json_values::{elixir_safe_atom, elixir_variant_atom};
use super::{flat_data_enum_discriminator, is_flat_data_enum};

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
    let converted = elixir_enum_json_transform_expr("value", return_type, false, app_module, enums, false)?;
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

/// Rewrite a struct field value into the JSON-compatible value its type needs before Jason
/// encodes it. Non-flat `NifTaggedEnum` values are atoms/tuples in Elixir, so a field referencing
/// one goes through that enum module's generated `to_json/1` helper, recursing through
/// `Option`, `Vec` and map values. `binary_leaves` also converts `Bytes` and `Json` values, which
/// a struct encoder handles itself for its own fields but an enum payload does not.
pub(super) fn elixir_enum_json_transform_expr(
    expr: &str,
    ty: &TypeRef,
    optional: bool,
    app_module: &str,
    json_value_enums: &AHashSet<String>,
    binary_leaves: bool,
) -> Option<String> {
    let wrap_optional = |inner: String, source: &str| {
        if optional {
            format!("case {source} do\n            nil -> nil\n            _ -> {inner}\n          end")
        } else {
            inner
        }
    };
    match ty {
        TypeRef::Named(name) if json_value_enums.contains(name) => {
            let transformed = format!("{app_module}.{name}.to_json({expr})");
            if optional {
                Some(format!(
                    "case {expr} do\n            nil -> nil\n            alef_value -> {app_module}.{name}.to_json(alef_value)\n          end"
                ))
            } else {
                Some(transformed)
            }
        }
        TypeRef::Optional(inner) => {
            let transformed = elixir_enum_json_transform_expr(
                "alef_value",
                inner,
                false,
                app_module,
                json_value_enums,
                binary_leaves,
            )?;
            Some(format!(
                "case {expr} do\n            nil -> nil\n            alef_value -> {transformed}\n          end"
            ))
        }
        TypeRef::Vec(inner) => {
            let item = elixir_enum_json_transform_expr(
                "alef_item",
                inner,
                false,
                app_module,
                json_value_enums,
                binary_leaves,
            )?;
            let mapped = format!("Enum.map({expr}, fn alef_item -> {item} end)");
            Some(wrap_optional(mapped, expr))
        }
        TypeRef::Map(_, value) => {
            let item = elixir_enum_json_transform_expr(
                "alef_item",
                value,
                false,
                app_module,
                json_value_enums,
                binary_leaves,
            )?;
            let mapped = format!("Map.new({expr}, fn {{alef_key, alef_item}} -> {{alef_key, {item}}} end)");
            Some(wrap_optional(mapped, expr))
        }
        TypeRef::Bytes if binary_leaves => Some(format!(
            "if is_binary({expr}), do: :binary.bin_to_list({expr}), else: {expr}"
        )),
        TypeRef::Json if binary_leaves => {
            Some(format!("if is_binary({expr}), do: Jason.decode!({expr}), else: {expr}"))
        }
        _ => None,
    }
}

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
    let repr = serde_enum_repr(enum_def);
    let mut out = String::from("\n  @doc false\n");
    let mut helpers = PayloadHelpers::default();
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
        helpers.data = true;
        let payload = variant_payload_expr(enum_def, variant, app_module, json_value_enums);
        helpers.tuple |= variant.is_tuple;
        let body = match &variant_repr {
            SerdeEnumRepr::External => format!("%{{\"{wire}\" => {payload}}}"),
            SerdeEnumRepr::Internal { tag } => {
                helpers.merge_tag = true;
                format!(
                    "__alef_merge_tag({payload}, \"{}\", \"{wire}\")",
                    escape_elixir_string_literal(tag)
                )
            }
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
    helpers.emit(&mut out);
    out
}

/// The expression turning one data variant's runtime `payload` into its serde JSON shape: wire
/// keys and converted values for named fields, the bare value or a list for tuple fields.
fn variant_payload_expr(
    enum_def: &EnumDef,
    variant: &EnumVariant,
    app_module: &str,
    json_value_enums: &AHashSet<String>,
) -> String {
    let mut renames = Vec::new();
    let mut converters = Vec::new();
    for field in &variant.fields {
        let atom = elixir_atom_body(&field.name);
        if !variant.is_tuple {
            let wire = wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                enum_def.rename_all_fields.as_deref(),
            );
            if wire != field.name {
                renames.push(format!(":{atom} => \"{}\"", escape_elixir_string_literal(&wire)));
            }
        }
        if let Some(expr) = elixir_enum_json_transform_expr(
            "alef_value",
            &field.ty,
            field.optional,
            app_module,
            json_value_enums,
            true,
        ) {
            converters.push(format!(":{atom} => fn alef_value -> {expr} end"));
        }
    }
    let map = |entries: Vec<String>| format!("%{{{}}}", entries.join(", "));
    let wired = format!("__alef_wire_payload(payload, {}, {})", map(renames), map(converters));
    if !variant.is_tuple {
        return wired;
    }
    let keys = variant
        .fields
        .iter()
        .map(|field| format!("\"{}\"", escape_elixir_string_literal(&field.name)))
        .collect::<Vec<_>>()
        .join(", ");
    format!("__alef_tuple_payload({wired}, [{keys}])")
}

/// Which private helpers the emitted clauses call; an unused one is a compiler warning.
#[derive(Default)]
struct PayloadHelpers {
    data: bool,
    tuple: bool,
    merge_tag: bool,
}

impl PayloadHelpers {
    fn emit(&self, out: &mut String) {
        if !self.data {
            return;
        }
        out.push_str(
            "\n  defp __alef_wire_payload(%{} = data, renames, converters) do\n    \
             Enum.reduce(data, %{}, fn {key, value}, acc ->\n      \
             wire_key =\n        \
             if is_atom(key), do: Map.get(renames, key, Atom.to_string(key)), else: to_string(key)\n\n      \
             Map.put(acc, wire_key, Map.get(converters, key, &Function.identity/1).(value))\n    \
             end)\n  \
             end\n\n  \
             defp __alef_wire_payload(value, _renames, _converters), do: value\n",
        );
        if self.tuple {
            out.push_str(
                "\n  defp __alef_tuple_payload(%{} = data, [key]), do: Map.get(data, key)\n  \
                 defp __alef_tuple_payload(%{} = data, keys), do: Enum.map(keys, &Map.get(data, &1))\n  \
                 defp __alef_tuple_payload(value, _keys), do: value\n",
            );
        }
        if self.merge_tag {
            out.push_str(
                "\n  # A struct's encoder would drop an added key, so encode it before tagging.\n  \
                 defp __alef_merge_tag(%_{} = payload, tag, wire) do\n    \
                 payload |> Jason.encode!() |> Jason.decode!() |> __alef_merge_tag(tag, wire)\n  \
                 end\n\n  \
                 defp __alef_merge_tag(%{} = payload, tag, wire), do: Map.put(payload, tag, wire)\n\n  \
                 defp __alef_merge_tag(_payload, tag, wire), do: %{tag => wire}\n",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn should_bind_a_map_key_to_a_variable_without_a_leading_underscore() {
        let ty = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Named("Level".to_string())));
        let enums: AHashSet<String> = ["Level".to_string()].into_iter().collect();

        assert_eq!(
            elixir_enum_json_transform_expr("value", &ty, false, "App", &enums, false).as_deref(),
            Some("Map.new(value, fn {alef_key, alef_item} -> {alef_key, App.Level.to_json(alef_item)} end)")
        );
    }

    #[test]
    fn a_tagged_enum_with_only_unit_variants_needs_its_tag_restored() {
        let api = ApiSurface {
            enums: vec![tagged("Level", vec![unit("Low")])],
            ..ApiSurface::default()
        };

        assert!(json_value_enum_names(&api).contains("Level"));
    }
}
