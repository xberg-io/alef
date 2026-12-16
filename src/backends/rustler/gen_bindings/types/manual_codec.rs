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
    let atoms = rustler_manual_atoms(typ, visible_fields, module_prefix);
    let encoder = rustler_manual_encoder(typ, visible_fields, &atoms_module);
    let decoder = rustler_manual_decoder(typ, visible_fields, carried_fields, &atoms_module);
    format!(
        "\n#[allow(non_snake_case)]\nmod {atoms_module} {{\n    ::rustler::atoms! {{\n{atoms}    }}\n}}\n{encoder}{decoder}"
    )
}

/// Generate a manual Encoder plus a Decoder delegating to the marker-aware `from_term`.
///
/// A derived `NifMap` decoder cannot understand the private `$alef_default` sentinel, so every
/// defaulted mirror struct uses this codec and nested/defaulted decoders go through `from_term`.
pub(super) fn gen_rustler_from_term_codec(typ: &TypeDef, visible_fields: &[&FieldDef], module_prefix: &str) -> String {
    let struct_name = &typ.name;
    let atoms_module = format!("rustler_atoms_{}", struct_name.to_snake_case());
    let atoms = rustler_manual_atoms(typ, visible_fields, module_prefix);
    let encoder = rustler_manual_encoder(typ, visible_fields, &atoms_module);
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

fn rustler_manual_atoms(typ: &TypeDef, visible_fields: &[&FieldDef], module_prefix: &str) -> String {
    let struct_name = &typ.name;
    let mut atoms = String::new();
    if !typ.has_default {
        atoms.push_str("        atom_struct = \"__struct__\",\n");
        atoms.push_str(&format!(
            "        atom_module = \"Elixir.{module_prefix}.{struct_name}\",\n"
        ));
    }
    for field in visible_fields {
        let wire = field.name.trim_start_matches("r#");
        atoms.push_str(&format!("        atom_{} = \"{wire}\",\n", wire.to_snake_case()));
    }
    atoms
}

fn rustler_manual_encoder(typ: &TypeDef, visible_fields: &[&FieldDef], atoms_module: &str) -> String {
    let struct_name = &typ.name;
    let mut keys: Vec<String> = Vec::new();
    let mut values: Vec<String> = Vec::new();
    if !typ.has_default {
        keys.push("::rustler::Encoder::encode(&atom_struct(), env)".to_string());
        values.push("::rustler::Encoder::encode(&atom_module(), env)".to_string());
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
         fn encode<'__rustler__encode_lifetime>(&self, env: ::rustler::Env<'__rustler__encode_lifetime>) \
         -> ::rustler::Term<'__rustler__encode_lifetime> {{\n        \
         use {atoms_module}::*;\n        \
         let keys: ::std::vec::Vec<::rustler::Term<'_>> = vec![{keys}];\n        \
         let values: ::std::vec::Vec<::rustler::Term<'_>> = vec![{values}];\n        \
         ::rustler::Term::map_from_term_arrays(env, &keys, &values).unwrap()\n    \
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
    for field in carried_fields {
        decoded_fields.push_str(&format!(
            "                {}: None,\n",
            crate::codegen::skipped_fields::carried_field_name(&field.name)
        ));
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
         }}\n{module_check}{decode_stmts}        \
         Ok(Self {{\n{decoded_fields}        }})\n    \
         }}\n}}\n"
    )
}
