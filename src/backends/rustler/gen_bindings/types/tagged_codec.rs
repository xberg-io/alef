//! The Rustler codec of an internally tagged enum. It encodes the shapes `NifTaggedEnum` and
//! `NifUnitEnum` produce (atom, `{atom, map}`) and additionally decodes serde's own map form,
//! `%{"mode" => "auto"}`, which neither derive can read.

use super::{field_type_for_rustler, variant_wire_name};
use crate::codegen::naming::{internal_rust_identifier, wire_field_name};
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};
use heck::ToSnakeCase;

/// Whether `enum_def` takes this codec instead of a Rustler derive.
pub(super) fn uses_tagged_codec(enum_def: &EnumDef) -> bool {
    enum_def.serde_tag.is_some() && enum_def.serde_content.is_none() && !enum_def.serde_untagged
}

pub(super) fn gen_tagged_codec(enum_def: &EnumDef, variants: &[&EnumVariant]) -> String {
    let name = &enum_def.name;
    let tag = enum_def.serde_tag.as_deref().unwrap_or_default();
    let encode_arms: String = variants.iter().map(|variant| encode_arm(variant)).collect();
    let tag_arms: String = variants.iter().map(|variant| tag_arm(variant, enum_def)).collect();
    let decode_arms: String = variants.iter().map(|variant| decode_arm(variant)).collect();
    format!(
        "
impl ::rustler::Encoder for {name} {{
    fn encode<'a>(&self, env: ::rustler::Env<'a>) -> ::rustler::Term<'a> {{
        let atom = |name: &str| {{
            let atom = ::rustler::types::atom::Atom::from_str(env, name).expect(\"variant atom\");
            ::rustler::Encoder::encode(&atom, env)
        }};
        match self {{
{encode_arms}        }}
    }}
}}

impl<'a> ::rustler::Decoder<'a> for {name} {{
    fn decode(term: ::rustler::Term<'a>) -> ::rustler::NifResult<Self> {{
        fn alef_field<'a>(map: ::rustler::Term<'a>, name: &str) -> Option<::rustler::Term<'a>> {{
            ::rustler::types::atom::Atom::from_str(map.get_env(), name)
                .ok()
                .and_then(|key| map.map_get(key).ok())
                .or_else(|| map.map_get(name).ok())
        }}
        let invalid = || ::rustler::Error::RaiseAtom(\"invalid_variant\");
        let (variant, payload) = if let Ok(variant) = term.atom_to_string() {{
            (variant, None)
        }} else if let Ok((variant, payload)) = term.decode::<(::rustler::Term<'a>, ::rustler::Term<'a>)>() {{
            (variant.atom_to_string()?, Some(payload))
        }} else {{
            let value = alef_field(term, \"{tag}\").ok_or_else(invalid)?;
            let wire = value.atom_to_string().or_else(|_| value.decode::<String>())?;
            let variant = match wire.as_str() {{
{tag_arms}                _ => return Err(invalid()),
            }};
            (variant.to_string(), Some(term))
        }};
        match (variant.as_str(), payload) {{
{decode_arms}            _ => Err(invalid()),
        }}
    }}
}}
"
    )
}

fn variant_atom(variant: &EnumVariant) -> String {
    variant.name.to_snake_case()
}

fn atom_name(field: &FieldDef) -> &str {
    field.name.trim_start_matches("r#")
}

fn encode_arm(variant: &EnumVariant) -> String {
    let (rust, atom) = (&variant.name, variant_atom(variant));
    if variant.fields.is_empty() {
        return format!("            Self::{rust} => atom(\"{atom}\"),\n");
    }
    let bindings: Vec<String> = variant
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| format!("{}: field_{index}", internal_rust_identifier(&field.name)))
        .collect();
    let puts: String = variant
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            format!(
                "\n                    .map_put(atom(\"{}\"), ::rustler::Encoder::encode(field_{index}, env))\
                 \n                    .expect(\"map_put\")",
                atom_name(field)
            )
        })
        .collect();
    format!(
        "            Self::{rust} {{ {} }} => {{\n                let payload = ::rustler::Term::map_new(env){puts};\n                \
         ::rustler::Encoder::encode(&(atom(\"{atom}\"), payload), env)\n            }}\n",
        bindings.join(", ")
    )
}

fn tag_arm(variant: &EnumVariant, enum_def: &EnumDef) -> String {
    let (wire, atom) = (variant_wire_name(variant, enum_def), variant_atom(variant));
    let pattern = if wire == atom {
        format!("\"{wire}\"")
    } else {
        format!("\"{wire}\" | \"{atom}\"")
    };
    format!("                {pattern} => \"{atom}\",\n")
}

fn decode_arm(variant: &EnumVariant) -> String {
    let (rust, atom) = (&variant.name, variant_atom(variant));
    if variant.fields.is_empty() {
        return format!("            (\"{atom}\", _) => Ok(Self::{rust}),\n");
    }
    let fields: String = variant.fields.iter().map(decode_field).collect();
    format!("            (\"{atom}\", Some(payload)) => Ok(Self::{rust} {{\n{fields}            }}),\n")
}

fn decode_field(field: &FieldDef) -> String {
    let ident = internal_rust_identifier(&field.name);
    let name = atom_name(field);
    let wire = wire_field_name(&field.name, field.serde_rename.as_deref(), None);
    let lookup = if wire == name {
        format!("alef_field(payload, \"{name}\")")
    } else {
        format!("alef_field(payload, \"{name}\").or_else(|| alef_field(payload, \"{wire}\"))")
    };
    let ty = field_type_for_rustler(field);
    let value = if field.optional || matches!(field.ty, TypeRef::Optional(_)) {
        format!(
            "match {lookup} {{\n                    Some(value) => value.decode::<{ty}>()?,\n                    None => None,\n                }}"
        )
    } else {
        format!("{lookup}.ok_or_else(invalid)?.decode::<{ty}>()?")
    };
    format!("                {ident}: {value},\n")
}
