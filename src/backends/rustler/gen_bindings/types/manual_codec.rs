use crate::core::ir::{FieldDef, TypeDef};
use heck::ToSnakeCase;

/// Generate Encoder/Decoder impls matching Rustler's NifStruct/NifMap derive while omitting
/// the private carried fields, which exist only on the Rust mirror.
pub(super) fn gen_rustler_manual_codec(
    typ: &TypeDef,
    visible_fields: &[&FieldDef],
    carried_fields: &[&FieldDef],
    module_prefix: &str,
) -> String {
    let struct_name = &typ.name;
    let atoms_module = format!("rustler_atoms_{}", struct_name.to_snake_case());
    let include_carry = crate::codegen::skipped_fields::carried_fields_are_json_roundtrippable(typ);
    let atoms = rustler_manual_atoms(typ, visible_fields, module_prefix, include_carry);
    let encoder = rustler_manual_encoder(typ, visible_fields, carried_fields, &atoms_module, include_carry);
    let decoder = rustler_manual_decoder(typ, visible_fields, carried_fields, &atoms_module, include_carry);
    format!(
        "\n#[allow(non_snake_case)]\nmod {atoms_module} {{\n    ::rustler::atoms! {{\n{atoms}    }}\n}}\n{encoder}{decoder}"
    )
}

/// Generate a manual Encoder plus a Decoder delegating to the marker-aware `from_term`.
///
/// A derived `NifMap` decoder cannot understand the private `$alef_default` sentinel, so every
/// defaulted mirror struct uses this codec and nested/defaulted decoders go through `from_term`.
pub(super) fn gen_rustler_from_term_codec(
    typ: &TypeDef,
    visible_fields: &[&FieldDef],
    carried_fields: &[&FieldDef],
    module_prefix: &str,
) -> String {
    let struct_name = &typ.name;
    let atoms_module = format!("rustler_atoms_{}", struct_name.to_snake_case());
    let include_carry = crate::codegen::skipped_fields::carried_fields_are_json_roundtrippable(typ);
    let atoms = rustler_manual_atoms(typ, visible_fields, module_prefix, include_carry);
    let encoder = rustler_manual_encoder(typ, visible_fields, carried_fields, &atoms_module, include_carry);
    let decoder = format!(
        "impl<'__rustler_decode_lifetime> ::rustler::Decoder<'__rustler_decode_lifetime> for {struct_name} {{\n    \
         fn decode(term: ::rustler::Term<'__rustler_decode_lifetime>) -> ::rustler::NifResult<Self> {{\n        \
         Self::from_term(term).map_err(|error| ::rustler::Error::Term(Box::new(error)))\n    \
         }}\n}}\n"
    );
    format!(
        "\n#[allow(non_snake_case)]\nmod {atoms_module} {{\n    ::rustler::atoms! {{\n{atoms}    }}\n}}\n{encoder}{decoder}"
    )
}

fn carried_tuple_type(carried_fields: &[&FieldDef]) -> String {
    let types: Vec<String> = carried_fields
        .iter()
        .map(|field| {
            let core = crate::codegen::skipped_fields::carried_core_type(field, "", None, &[]);
            format!("Option<{core}>")
        })
        .collect();
    if types.len() == 1 {
        format!("({},)", types[0])
    } else {
        format!("({})", types.join(", "))
    }
}

fn carried_default_tuple(carried_fields: &[&FieldDef]) -> String {
    let defaults = std::iter::repeat_n("None", carried_fields.len())
        .collect::<Vec<_>>()
        .join(", ");
    if carried_fields.len() == 1 {
        format!("({defaults},)")
    } else {
        format!("({defaults})")
    }
}

fn rustler_manual_atoms(
    typ: &TypeDef,
    visible_fields: &[&FieldDef],
    module_prefix: &str,
    include_carry: bool,
) -> String {
    let struct_name = &typ.name;
    let mut atoms = format!(
        "        atom_struct = \"__struct__\",\n        atom_module = \"Elixir.{module_prefix}.{struct_name}\",\n"
    );
    for field in visible_fields {
        let wire = field.name.trim_start_matches("r#");
        atoms.push_str(&format!("        atom_{} = \"{wire}\",\n", wire.to_snake_case()));
    }
    if include_carry {
        atoms.push_str("        atom_alef_carried_state = \"__alef_carried_state\",\n");
    }
    atoms
}

fn rustler_manual_encoder(
    typ: &TypeDef,
    visible_fields: &[&FieldDef],
    carried_fields: &[&FieldDef],
    atoms_module: &str,
    include_carry: bool,
) -> String {
    let struct_name = &typ.name;
    // Defaulted structs still decode from partial maps, but always encode as the Elixir struct: a
    // bare map skips the struct's `Jason.Encoder`, which restores serde's enum tags. ~keep
    let mut keys = vec!["::rustler::Encoder::encode(&atom_struct(), env)".to_string()];
    let mut values = vec!["::rustler::Encoder::encode(&atom_module(), env)".to_string()];
    let mut carry_json = String::new();
    if include_carry {
        let fields = carried_fields
            .iter()
            .map(|field| {
                format!(
                    "self.{}.clone()",
                    crate::codegen::skipped_fields::carried_field_name(&field.name)
                )
            })
            .collect::<Vec<_>>();
        let tuple = if fields.len() == 1 {
            format!("({},)", fields[0])
        } else {
            format!("({})", fields.join(", "))
        };
        carry_json = format!(
            "        let __alef_carried_json = ::serde_json::to_string(&{tuple})\n            \
             .unwrap_or_else(|_| \"null\".to_string());\n"
        );
        keys.push("::rustler::Encoder::encode(&atom_alef_carried_state(), env)".to_string());
        values.push("::rustler::Encoder::encode(&__alef_carried_json, env)".to_string());
    }
    for field in visible_fields {
        let wire = field.name.trim_start_matches("r#");
        let atom = format!("atom_{}", wire.to_snake_case());
        let ident = crate::codegen::naming::internal_rust_identifier(&field.name);
        keys.push(format!("::rustler::Encoder::encode(&{atom}(), env)"));
        values.push(format!("::rustler::Encoder::encode(&self.{ident}, env)"));
    }
    format!(
        "impl ::rustler::Encoder for {struct_name} {{\n    \
         fn encode<'__rustler_encode_lifetime>(&self, env: ::rustler::Env<'__rustler_encode_lifetime>) \
         -> ::rustler::Term<'__rustler_encode_lifetime> {{\n        \
         use {atoms_module}::*;\n{carry_json}        \
         let keys: ::std::vec::Vec<::rustler::Term<'_>> = vec![{keys}];\n        \
         let values: ::std::vec::Vec<::rustler::Term<'_>> = vec![{values}];\n        \
         ::rustler::Term::map_from_term_arrays(env, &keys, &values).unwrap_or_else(|_| {{\n            \
         keys.iter().zip(&values).fold(::rustler::Term::map_new(env), |map, (key, value)| {{\n                \
         map.map_put(*key, *value).unwrap_or(map)\n            }})\n        }})\n    \
         }}\n}}\n",
        keys = keys.join(", "),
        values = values.join(", "),
    )
}

fn rustler_manual_decoder(
    typ: &TypeDef,
    visible_fields: &[&FieldDef],
    carried_fields: &[&FieldDef],
    atoms_module: &str,
    include_carry: bool,
) -> String {
    let struct_name = &typ.name;
    let mut decode_stmts = String::new();
    for (index, field) in visible_fields.iter().enumerate() {
        let wire = field.name.trim_start_matches("r#");
        let atom = format!("atom_{}", wire.to_snake_case());
        decode_stmts.push_str(&format!(
            "            let __alef_field_{index} = try_decode_field(term, {atom}())?;\n"
        ));
    }
    let mut decoded_fields = String::new();
    for (index, field) in visible_fields.iter().enumerate() {
        let ident = crate::codegen::naming::internal_rust_identifier(&field.name);
        decoded_fields.push_str(&format!("                {ident}: __alef_field_{index},\n"));
    }
    let mut carried_decode = String::new();
    if include_carry {
        let tuple_type = carried_tuple_type(carried_fields);
        let default = carried_default_tuple(carried_fields);
        let redact = crate::codegen::secret_errors::redact_json(&tuple_type);
        carried_decode = format!(
            "            let __alef_carried: {tuple_type} = match term.map_get(atom_alef_carried_state()) {{\n                \
             Err(_) => {default},\n                \
             Ok(value) => {{\n                    \
             let __alef_carried_json: String = ::rustler::Decoder::decode(value)?;\n                    \
             ::serde_json::from_str::<{tuple_type}>(&__alef_carried_json){redact}.map_err(|error| ::rustler::Error::RaiseTerm(Box::new(format!(\"Could not decode carried fields on %{struct_name}: {{error}}\"))))?\n                \
             }}\n            }};\n"
        );
        for (index, field) in carried_fields.iter().enumerate() {
            decoded_fields.push_str(&format!(
                "                {}: __alef_carried.{index},\n",
                crate::codegen::skipped_fields::carried_field_name(&field.name)
            ));
        }
    } else {
        for field in carried_fields {
            decoded_fields.push_str(&format!(
                "                {}: None,\n",
                crate::codegen::skipped_fields::carried_field_name(&field.name)
            ));
        }
    }
    let module_check = if typ.has_default {
        ""
    } else {
        "            let module: ::rustler::types::atom::Atom = term.map_get(atom_struct())?.decode()?;\n            \
         if module != atom_module() {\n                \
         return Err(::rustler::Error::RaiseAtom(\"invalid_struct\"));\n            }\n"
    };
    format!(
        "impl<'__rustler_decode_lifetime> ::rustler::Decoder<'__rustler_decode_lifetime> for {struct_name} {{\n    \
         fn decode(term: ::rustler::Term<'__rustler_decode_lifetime>) -> ::rustler::NifResult<Self> {{\n        \
         use {atoms_module}::*;\n        \
         use ::rustler::Encoder;\n        \
         fn try_decode_field<'a, T>(term: ::rustler::Term<'a>, field: ::rustler::Atom) -> ::rustler::NifResult<T> \
         where T: ::rustler::Decoder<'a> {{\n            \
         match ::rustler::Decoder::decode(term.map_get(&field)?) {{\n                \
         Err(_) => Err(::rustler::Error::RaiseTerm(Box::new(format!(\"Could not decode field :{{:?}} on %{struct_name}{{{{}}}}\", field)))),\n                \
         Ok(value) => Ok(value),\n            \
         }}\n        \
         }}\n{module_check}{carried_decode}{decode_stmts}        \
         Ok(Self {{\n{decoded_fields}        }})\n    \
         }}\n}}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A defaulted struct returned as a bare map skips its `Jason.Encoder`, which is what restores
    /// the serde tag of internally tagged enum fields (#1151).
    #[test]
    fn defaulted_struct_encodes_as_the_elixir_struct() {
        let field = FieldDef {
            name: "label".to_string(),
            ..FieldDef::default()
        };
        let typ = TypeDef {
            name: "Settings".to_string(),
            has_default: true,
            fields: vec![field.clone()],
            ..TypeDef::default()
        };

        let rendered = gen_rustler_from_term_codec(&typ, &[&field], &[], "Demo");

        assert!(
            rendered.contains("atom_module = \"Elixir.Demo.Settings\""),
            "{rendered}"
        );
        assert!(
            rendered.contains("::rustler::Encoder::encode(&atom_struct(), env)"),
            "{rendered}"
        );
        assert!(
            rendered.contains("::rustler::Encoder::encode(&atom_module(), env)"),
            "{rendered}"
        );
    }
}
