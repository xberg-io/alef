//! The hand-written term decoder of a flat data enum.

use super::{field_type_for_rustler, rustler_flat_variant_kept, tagged_codec, variant_wire_name};
use crate::backends::rustler::template_env;
use crate::codegen::naming::{internal_rust_identifier, pascal_to_snake, rustler_variant_atom};
use crate::core::ir::{EnumDef, EnumVariant};

/// Emit `{Enum}::from_term` and the `Decoder` that delegates to it, so every place that decodes the
/// enum (fields, lists, maps and NIF parameters) accepts the same shapes: the generated struct, the
/// atom or wire string of a unit variant, and serde's own form, read through the core type.
pub(super) fn gen_from_term(
    enum_def: &EnumDef,
    module_prefix: &str,
    core_import: &str,
    declared_variants: &[&EnumVariant],
) -> String {
    let name = &enum_def.name;
    let is_host_enum = crate::codegen::cfg::is_host_owned_rust_path(core_import, &enum_def.rust_path);
    let discriminator = super::super::helpers::flat_data_enum_discriminator(enum_def);
    let (unit, data): (Vec<&EnumVariant>, Vec<&EnumVariant>) = declared_variants
        .iter()
        .copied()
        .filter(|variant| rustler_flat_variant_kept(enum_def, variant, is_host_enum, "from_term"))
        .partition(|variant| variant.fields.is_empty());
    let wires = |variants: &[&EnumVariant]| -> Vec<String> {
        variants
            .iter()
            .map(|variant| variant_wire_name(variant, enum_def))
            .collect()
    };
    let (unit_wires, data_wires) = (wires(&unit), wires(&data));
    let mut accepted = unit_wires.join(", ");
    if !data_wires.is_empty() {
        accepted.push_str(&format!("; data variants: {}", data_wires.join(", ")));
    }

    let arms = unit_arms(&unit, &unit_wires, is_host_enum);
    let payloads = payload_fields(declared_variants);

    let reads_serde =
        enum_def.has_serde && crate::codegen::conversions::can_generate_enum_conversion_from_core(enum_def);
    // serde reads a bare string or boolean as data only for an untagged enum or variant. An ~keep
    // untagged enum writes its unit variants as `null`, so there every string belongs to serde. ~keep
    let reads_untagged = reads_serde && (enum_def.serde_untagged || data.iter().any(|variant| variant.serde_untagged));
    let match_strings = !arms.is_empty() && !(reads_serde && enum_def.serde_untagged);

    template_env::render(
        "flat_enum_decoder.rs.jinja",
        crate::alef_context! {
            name => name,
            module => format!("{:?}", format!("Elixir.{module_prefix}.{name}")),
            module_name => format!("{module_prefix}.{name}"),
            core_path => crate::codegen::conversions::core_enum_path(enum_def, core_import),
            discriminator => internal_rust_identifier(discriminator),
            discriminator_key => discriminator,
            payloads => payloads,
            arms => arms,
            wires => unit_wires.iter().chain(&data_wires).map(|wire| format!("{wire:?}")).collect::<Vec<_>>(),
            accepted => format!("{accepted:?}"),
            reads_serde => reads_serde,
            match_strings => match_strings,
            reads_untagged => reads_untagged,
            json_helper => tagged_codec::JSON_VALUE_HELPER,
        },
    )
}

/// One match arm per unit variant: its wire string, plus its atom when spelled differently, and
/// the spelling accepted before the atom followed Rustler's.
fn unit_arms(unit: &[&EnumVariant], wires: &[String], is_host_enum: bool) -> Vec<minijinja::Value> {
    // Wire names win over an atom spelled the same, a current atom over an earlier spelling, and no
    // pattern repeats. ~keep
    let mut seen = wires.to_vec();
    let mut aliases: Vec<Vec<String>> = vec![Vec::new(); unit.len()];
    for spell in [rustler_variant_atom, pascal_to_snake] {
        for (variant, aliases) in unit.iter().zip(&mut aliases) {
            let atom = spell(&variant.name);
            if !seen.contains(&atom) {
                aliases.push(format!("{atom:?}"));
                seen.push(atom);
            }
        }
    }
    unit.iter()
        .zip(wires)
        .zip(aliases)
        .map(|((variant, wire), aliases)| {
            crate::alef_context! {
                wire => format!("{wire:?}"),
                alias => (!aliases.is_empty()).then(|| aliases.join(" | ")),
                cfg => if is_host_enum { variant.cfg.clone() } else { None },
            }
        })
        .collect()
}

/// The payload fields of the generated struct, matching the ones it declares.
fn payload_fields(declared_variants: &[&EnumVariant]) -> Vec<minijinja::Value> {
    declared_variants
        .iter()
        .filter(|variant| variant.is_tuple)
        .filter_map(|variant| {
            let field = variant.fields.first()?;
            Some(crate::alef_context! {
                name => pascal_to_snake(&variant.name),
                ty => format!("Option<{}>", field_type_for_rustler(field)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{FieldDef, TypeRef};

    fn variant(name: &str) -> EnumVariant {
        EnumVariant {
            name: name.to_string(),
            ..Default::default()
        }
    }

    fn output_enum(has_serde: bool, variants: Vec<EnumVariant>) -> EnumDef {
        EnumDef {
            name: "Output".to_string(),
            rust_path: "my_lib::Output".to_string(),
            serde_rename_all: Some("lowercase".to_string()),
            has_serde,
            variants,
            ..Default::default()
        }
    }

    fn custom(serde_untagged: bool) -> EnumVariant {
        EnumVariant {
            is_tuple: true,
            serde_untagged,
            fields: vec![FieldDef {
                name: "_0".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            }],
            ..variant("Custom")
        }
    }

    fn render(enum_def: &EnumDef) -> String {
        let declared: Vec<&EnumVariant> = enum_def.variants.iter().collect();
        gen_from_term(enum_def, "Demo", "my_lib", &declared)
    }

    #[test]
    fn mixed_enum_decodes_the_struct_unit_names_and_serde_form() {
        let enum_def = output_enum(true, vec![variant("Plain"), variant("DocTags"), custom(true)]);

        let expected = [BEFORE_HELPER, tagged_codec::JSON_VALUE_HELPER, AFTER_HELPER].concat();

        assert_eq!(render(&enum_def), expected);
    }

    /// `:rdfa` was accepted before the atom followed Rustler's `rd_fa`.
    #[test]
    fn a_unit_variant_takes_its_rustler_atom_and_the_earlier_spelling() {
        let enum_def = EnumDef {
            serde_rename_all: None,
            ..output_enum(true, vec![variant("RDFa"), custom(false)])
        };

        let rendered = render(&enum_def);

        assert!(
            rendered.contains("\"RDFa\" | \"rd_fa\" | \"rdfa\" => Ok(Self {"),
            "{rendered}"
        );
    }

    /// Without serde on the core type there is no serde form to read, so anything unnamed fails.
    #[test]
    fn enum_without_serde_rejects_every_unnamed_value() {
        let enum_def = output_enum(false, vec![variant("Plain"), custom(false)]);

        assert_eq!(render(&enum_def), WITHOUT_SERDE);
    }

    /// With no untagged data, serde reads neither strings nor booleans, so an unknown atom is an
    /// unknown variant.
    #[test]
    fn tagged_data_keeps_unknown_atoms_out_of_serde() {
        let enum_def = output_enum(true, vec![variant("Plain"), custom(false)]);

        let rendered = render(&enum_def);

        assert!(!rendered.contains("_ => from_serde(value),"), "{rendered}");
        assert_eq!(
            rendered
                .matches("other => Err(format!(\"unknown variant `{other}`, expected one of: {}\", \"plain; data variants: custom\")),")
                .count(),
            3,
            "the struct, atom and string matches each reject: {rendered}"
        );
    }

    /// An untagged enum writes unit variants as `null`, so every string is payload data.
    #[test]
    fn untagged_enum_hands_every_string_to_serde() {
        let enum_def = EnumDef {
            serde_untagged: true,
            ..output_enum(true, vec![variant("Plain"), custom(false)])
        };

        let rendered = render(&enum_def);

        assert!(!rendered.contains("value.decode::<String>()"), "{rendered}");
        assert!(
            rendered.contains(
                "                    r#type: \"plain\".to_string(),\n                    ..Default::default()\n                \
                 }),\n                _ => from_serde(value),\n            };"
            ),
            "`true` and `false` must reach serde: {rendered}"
        );
        assert!(
            rendered.contains("if value.atom_to_string().is_ok_and(|atom| atom == \"nil\") {"),
            "{rendered}"
        );
        assert!(
            rendered.ends_with(
                "        from_serde(value)\n    }\n}\n\nimpl<'a> ::rustler::Decoder<'a> for Output {\n    \
             fn decode(term: ::rustler::Term<'a>) -> ::rustler::NifResult<Self> {\n        \
             Self::from_term(term).map_err(|error| ::rustler::Error::RaiseTerm(Box::new(error)))\n    }\n}\n"
            ),
            "{rendered}"
        );
    }

    const BEFORE_HELPER: &str = r##"impl Output {
    /// Decode the generated struct, the atom or wire string of a unit variant, or serde's form.
    pub fn from_term(value: ::rustler::Term<'_>) -> Result<Self, String> {
"##;

    const AFTER_HELPER: &str = r##"        let from_serde = |value: ::rustler::Term<'_>| -> Result<Self, String> {
            // `nil` is an absent value: failing here lets `Option<Self>` decode it as `None`.
            if value.atom_to_string().is_ok_and(|atom| atom == "nil") {
                return Err(format!("expected one of: {}", "plain, doctags; data variants: custom"));
            }
            let json = alef_json_value(value).ok_or_else(|| format!("expected one of: {}", "plain, doctags; data variants: custom"))?;
            let parsed = serde_json::from_value::<my_lib::Output>(json)
                .map_err(|error| format!("{error}; expected one of: {}", "plain, doctags; data variants: custom"))?;
            let decoded = Self::from(parsed);
            if decoded.r#type.is_empty() {
                return Err(format!("variant is not available, expected one of: {}", "plain, doctags; data variants: custom"));
            }
            Ok(decoded)
        };
        let env = value.get_env();
        let atom = |name: &str| {
            ::rustler::types::atom::Atom::from_str(env, name)
                .map_err(|error| format!("could not intern atom `{name}`: {error:?}"))
        };
        if let Ok(module) = value.map_get(atom("__struct__")?) {
            if !module.atom_to_string().is_ok_and(|module| module == "Elixir.Demo.Output") {
                return Err("expected a %Demo.Output{} struct".to_string());
            }
            let field = |name: &str| {
                atom(name).and_then(|key| {
                    value
                        .map_get(key)
                        .map_err(|_| format!("missing struct key `{name}`"))
                })
            };
            let decoded = Self {
                r#type: field("type")?
                    .decode()
                    .map_err(|_| "type: expected a string".to_string())?,
                custom: field("custom")?
                    .decode()
                    .map_err(|_| "custom: expected Option<String>".to_string())?,
            };
            // The empty discriminator is the `Default` value the NIF itself can hand out.
            return match decoded.r#type.as_str() {
                "" | "plain" | "doctags" | "custom" => Ok(decoded),
                other => Err(format!("unknown variant `{other}`, expected one of: {}", "plain, doctags; data variants: custom")),
            };
        }
        if let Ok(name) = value.atom_to_string() {
            return match name.as_str() {
                "plain" => Ok(Self {
                    r#type: "plain".to_string(),
                    ..Default::default()
                }),
                "doctags" | "doc_tags" => Ok(Self {
                    r#type: "doctags".to_string(),
                    ..Default::default()
                }),
                _ => from_serde(value),
            };
        }
        if let Ok(wire) = value.decode::<String>() {
            return match wire.as_str() {
                "plain" => Ok(Self {
                    r#type: "plain".to_string(),
                    ..Default::default()
                }),
                "doctags" => Ok(Self {
                    r#type: "doctags".to_string(),
                    ..Default::default()
                }),
                _ => from_serde(value),
            };
        }
        from_serde(value)
    }
}

impl<'a> ::rustler::Decoder<'a> for Output {
    fn decode(term: ::rustler::Term<'a>) -> ::rustler::NifResult<Self> {
        Self::from_term(term).map_err(|error| ::rustler::Error::RaiseTerm(Box::new(error)))
    }
}
"##;

    const WITHOUT_SERDE: &str = r##"impl Output {
    /// Decode the generated struct, the atom or wire string of a unit variant, or serde's form.
    pub fn from_term(value: ::rustler::Term<'_>) -> Result<Self, String> {
        let env = value.get_env();
        let atom = |name: &str| {
            ::rustler::types::atom::Atom::from_str(env, name)
                .map_err(|error| format!("could not intern atom `{name}`: {error:?}"))
        };
        if let Ok(module) = value.map_get(atom("__struct__")?) {
            if !module.atom_to_string().is_ok_and(|module| module == "Elixir.Demo.Output") {
                return Err("expected a %Demo.Output{} struct".to_string());
            }
            let field = |name: &str| {
                atom(name).and_then(|key| {
                    value
                        .map_get(key)
                        .map_err(|_| format!("missing struct key `{name}`"))
                })
            };
            let decoded = Self {
                r#type: field("type")?
                    .decode()
                    .map_err(|_| "type: expected a string".to_string())?,
                custom: field("custom")?
                    .decode()
                    .map_err(|_| "custom: expected Option<String>".to_string())?,
            };
            // The empty discriminator is the `Default` value the NIF itself can hand out.
            return match decoded.r#type.as_str() {
                "" | "plain" | "custom" => Ok(decoded),
                other => Err(format!("unknown variant `{other}`, expected one of: {}", "plain; data variants: custom")),
            };
        }
        if let Ok(name) = value.atom_to_string() {
            return match name.as_str() {
                "plain" => Ok(Self {
                    r#type: "plain".to_string(),
                    ..Default::default()
                }),
                other => Err(format!("unknown variant `{other}`, expected one of: {}", "plain; data variants: custom")),
            };
        }
        if let Ok(wire) = value.decode::<String>() {
            return match wire.as_str() {
                "plain" => Ok(Self {
                    r#type: "plain".to_string(),
                    ..Default::default()
                }),
                other => Err(format!("unknown variant `{other}`, expected one of: {}", "plain; data variants: custom")),
            };
        }
        Err(format!("expected a %Demo.Output{{}} struct or one of: {}", "plain; data variants: custom"))
    }
}

impl<'a> ::rustler::Decoder<'a> for Output {
    fn decode(term: ::rustler::Term<'a>) -> ::rustler::NifResult<Self> {
        Self::from_term(term).map_err(|error| ::rustler::Error::RaiseTerm(Box::new(error)))
    }
}
"##;
}
