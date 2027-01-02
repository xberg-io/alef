//! The Rustler codec of an internally tagged enum. It encodes the shapes `NifTaggedEnum` and
//! `NifUnitEnum` produce (atom, `{atom, map}`) and additionally decodes serde's own map form,
//! `%{"mode" => "auto"}`, which neither derive can read.

use super::{field_type_for_rustler, variant_wire_name};
use crate::codegen::cfg_variants::{cfg_prefix, host_variant_cfg};
use crate::codegen::naming::{internal_rust_identifier, wire_field_name};
use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};

/// Whether `enum_def` takes this codec instead of a Rustler derive.
pub(super) fn uses_tagged_codec(enum_def: &EnumDef) -> bool {
    enum_def.serde_tag.is_some() && enum_def.serde_content.is_none() && !enum_def.serde_untagged
}

pub(super) fn gen_tagged_codec(enum_def: &EnumDef, variants: &[&EnumVariant], is_host_enum: bool) -> String {
    let name = &enum_def.name;
    let tag = enum_def.serde_tag.as_deref().unwrap_or_default();
    let gate = |variant: &EnumVariant| cfg_prefix(host_variant_cfg(variant, is_host_enum));
    let encode_arms: String = variants
        .iter()
        .map(|variant| format!("{}{}", gate(variant), encode_arm(variant)))
        .collect();
    let tag_arms = tag_arms(variants, enum_def);
    let decode_arms: String = variants
        .iter()
        .map(|variant| format!("{}{}", gate(variant), decode_arm(variant, enum_def)))
        .collect();
    let json_helper = if variants.iter().any(|variant| variant.fields.iter().any(is_json_field)) {
        format!("{JSON_VALUE_HELPER}{JSON_TEXT_HELPER}")
    } else {
        String::new()
    };
    format!(
        "
impl ::rustler::Encoder for {name} {{
    fn encode<'a>(&self, env: ::rustler::Env<'a>) -> ::rustler::Term<'a> {{
        let atom = |name: &str| {{
            ::rustler::types::atom::Atom::from_str(env, name)
                .map_or_else(|_| ::rustler::Encoder::encode(name, env), |atom| atom.to_term(env))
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
{json_helper}        let invalid = || ::rustler::Error::RaiseAtom(\"invalid_variant\");
        #[allow(unused_variables)]
        let serde_map = term.atom_to_string().is_err()
            && term.decode::<(::rustler::Term<'a>, ::rustler::Term<'a>)>().is_err();
        let (variant, payload) = if let Ok(variant) = term.atom_to_string() {{
            (variant, None)
        }} else if let Ok((variant, payload)) = term.decode::<(::rustler::Term<'a>, ::rustler::Term<'a>)>() {{
            (variant.atom_to_string()?, Some(payload))
        }} else {{
            let value = alef_field(term, {tag:?}).ok_or_else(invalid)?;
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
    crate::codegen::naming::rustler_variant_atom(&variant.name)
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
    // `map_put` refuses only a term that is not a map, and `payload` starts as one.
    let puts: String = variant
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            format!(
                "                let payload = payload\n                    \
                 .map_put(atom(\"{}\"), ::rustler::Encoder::encode(field_{index}, env))\n                    \
                 .unwrap_or(payload);\n",
                atom_name(field)
            )
        })
        .collect();
    format!(
        "            Self::{rust} {{ {} }} => {{\n                let payload = ::rustler::Term::map_new(env);\n\
         {puts}                \
         ::rustler::Encoder::encode(&(atom(\"{atom}\"), payload), env)\n            }}\n",
        bindings.join(", ")
    )
}

/// The arms mapping a serde tag value to a variant atom. Every variant's serde wire name is
/// matched first, so another variant's runtime atom spelled the same cannot shadow it.
fn tag_arms(variants: &[&EnumVariant], enum_def: &EnumDef) -> String {
    let wires: Vec<String> = variants
        .iter()
        .map(|variant| variant_wire_name(variant, enum_def))
        .collect();
    let mut arms: String = variants
        .iter()
        .zip(&wires)
        .map(|(variant, wire)| format!("                {wire:?} => {:?},\n", variant_atom(variant)))
        .collect();
    let mut aliased: Vec<String> = Vec::new();
    for variant in variants {
        let atom = variant_atom(variant);
        if !wires.contains(&atom) && !aliased.contains(&atom) {
            arms.push_str(&format!("                {atom:?} => {atom:?},\n"));
            aliased.push(atom);
        }
    }
    arms
}

fn decode_arm(variant: &EnumVariant, enum_def: &EnumDef) -> String {
    let (rust, atom) = (&variant.name, variant_atom(variant));
    if variant.fields.is_empty() {
        return format!("            (\"{atom}\", _) => Ok(Self::{rust}),\n");
    }
    let fields: String = variant
        .fields
        .iter()
        .map(|field| decode_field(field, enum_def))
        .collect();
    format!("            (\"{atom}\", Some(payload)) => Ok(Self::{rust} {{\n{fields}            }}),\n")
}

fn is_json_field(field: &FieldDef) -> bool {
    match &field.ty {
        TypeRef::Json => true,
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Json),
        _ => false,
    }
}

/// A returned enum carries a `Json` field as the decoded value, so the decoder has to turn a map,
/// list or scalar back into JSON text; a binary is already that text.
pub(super) const JSON_VALUE_HELPER: &str = r#"        fn alef_json_value(term: ::rustler::Term<'_>) -> Option<serde_json::Value> {
    use serde_json::Value;
    match term.get_type() {
        ::rustler::TermType::Atom => Some(match term.atom_to_string().ok()?.as_str() {
            "nil" => Value::Null,
            "true" => Value::Bool(true),
            "false" => Value::Bool(false),
            other => Value::String(other.to_string()),
        }),
        ::rustler::TermType::Binary => term.decode::<String>().ok().map(Value::String),
        ::rustler::TermType::Integer => term
            .decode::<i64>()
            .map(Value::from)
            .or_else(|_| term.decode::<u64>().map(Value::from))
            .ok(),
        ::rustler::TermType::Float => term
            .decode::<f64>()
            .ok()
            .and_then(serde_json::Number::from_f64)
            .map(Value::Number),
        ::rustler::TermType::List => term
            .decode::<Vec<::rustler::Term<'_>>>()
            .ok()?
            .into_iter()
            .map(alef_json_value)
            .collect::<Option<Vec<_>>>()
            .map(Value::Array),
        ::rustler::TermType::Map => {
            let mut object = serde_json::Map::new();
            for (key, value) in ::rustler::types::map::MapIterator::new(term)? {
                let key = key.atom_to_string().or_else(|_| key.decode::<String>()).ok()?;
                object.insert(key, alef_json_value(value)?);
            }
            Some(Value::Object(object))
        }
        _ => None,
    }
}
"#;

const JSON_TEXT_HELPER: &str = r#"
fn alef_json_text(term: ::rustler::Term<'_>) -> ::rustler::NifResult<String> {
    if let Ok(text) = term.decode::<String>() {
        return Ok(text);
    }
    alef_json_value(term)
        .map(|value| value.to_string())
        .ok_or(::rustler::Error::BadArg)
}
"#;

fn decode_field(field: &FieldDef, enum_def: &EnumDef) -> String {
    let ident = internal_rust_identifier(&field.name);
    let name = atom_name(field);
    let wire = wire_field_name(
        &field.name,
        field.serde_rename.as_deref(),
        enum_def.rename_all_fields.as_deref(),
    );
    let lookup = if wire == name {
        format!("alef_field(payload, {name:?})")
    } else {
        format!("alef_field(payload, if serde_map {{ {wire:?} }} else {{ {name:?} }})")
    };
    let ty = field_type_for_rustler(field);
    let optional = field.optional || matches!(field.ty, TypeRef::Optional(_));
    let value = match (is_json_field(field), optional) {
        (true, true) => format!(
            "match {lookup} {{\n                    Some(value) if value.atom_to_string().is_ok_and(|atom| atom == \"nil\") => None,\n                    Some(value) => Some(alef_json_text(value)?),\n                    None => None,\n                }}"
        ),
        (true, false) => format!("alef_json_text({lookup}.ok_or_else(invalid)?)?"),
        (false, true) => format!(
            "match {lookup} {{\n                    Some(value) => value.decode::<{ty}>()?,\n                    None => None,\n                }}"
        ),
        (false, false) => format!("{lookup}.ok_or_else(invalid)?.decode::<{ty}>()?"),
    };
    format!("                {ident}: {value},\n")
}
