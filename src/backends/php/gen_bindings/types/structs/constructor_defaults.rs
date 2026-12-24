//! `[crates.php] constructor_defaults`: every constructor argument of a type with a Rust `Default`
//! is optional. The constructor starts from the delegating `Default` impl of the binding struct and
//! overwrites what the caller passed, so an omitted argument is exactly the Rust default.

use ahash::AHashSet;

use super::constructor_init::{
    core_defaults_local, php_binding_keeps_field, php_constructor_param_name, representable_field_init,
};
use super::{php_field_can_be_constructor_param, php_sort_constructor_fields};
use crate::backends::php::gen_bindings::helpers::{
    gen_php_function_params, nested_vec_plain_struct_name, param_conversion_is_fallible,
};
use crate::backends::php::type_map::PhpMapper;
use crate::core::ir::{FieldDef, ParamDef, TypeDef, TypeRef};

pub(super) fn gen_constructor(
    typ: &TypeDef,
    mapper: &PhpMapper,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
) -> String {
    let mut fields: Vec<&FieldDef> = typ
        .fields
        .iter()
        .filter(|field| php_binding_keeps_field(field, never_skip_cfg_field_names) && field.cfg.is_none())
        .filter(|field| {
            php_field_can_be_constructor_param(&field.ty, enum_names, opaque_types, &mapper.untagged_data_enum_names)
        })
        .collect();
    // The order the constructor had without this option, so positional calls keep their meaning.
    php_sort_constructor_fields(typ, &mut fields, true);

    let local = core_defaults_local(typ);
    let mut params = Vec::new();
    let mut let_bindings = String::new();
    let mut assignments = String::new();
    for field in fields {
        let name = php_constructor_param_name(typ, field);
        let mut provided = field.clone();
        if let TypeRef::Optional(inner) = &field.ty {
            provided.ty = (**inner).clone();
        }
        provided.optional = true;
        let_bindings.push_str(&vec_let_binding(
            &provided.ty,
            &name,
            core_import,
            opaque_types,
            enum_names,
        ));
        let init = representable_field_init(&typ.name, &provided, &name, enum_names, opaque_types, false);
        let supplied = init
            .split_once(": ")
            .map_or(init.as_str(), |(_, expression)| expression);
        // `gen_php_struct` also makes a `Duration` nullable on a type with a `Default`.
        let nullable =
            field.optional || matches!(field.ty, TypeRef::Optional(_)) || matches!(field.ty, TypeRef::Duration);
        let value = if nullable { "Some(value)" } else { "value" };
        assignments.push_str(&format!(
            "if let Some(value) = {supplied} {{ {local}.{} = {value}; }}\n",
            field.name
        ));
        params.push(ParamDef {
            name,
            ty: provided.ty,
            optional: true,
            ..Default::default()
        });
    }

    let param_lines = gen_php_function_params(&params, mapper, opaque_types, &AHashSet::new());
    let fallible = params
        .iter()
        .any(|param| param_conversion_is_fallible(param, opaque_types, enum_names));
    let return_type = if fallible { "PhpResult<Self>" } else { "Self" };
    let mut tail = "<Self as ::core::default::Default>::default()".to_string();
    let mut statements = String::new();
    if !assignments.is_empty() {
        statements = format!("let mut {local} = {tail};\n{let_bindings}{assignments}");
        tail = local;
    }
    if fallible {
        tail = format!("Ok({tail})");
    }
    format!("#[php(constructor)]\npub fn new(\n{param_lines}\n) -> {return_type} {{\n{statements}{tail}\n}}")
}

/// The statement that decodes a PHP array of class instances into the `{name}_core` local
/// [`representable_field_init`] refers to.
fn vec_let_binding(
    ty: &TypeRef,
    name: &str,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
) -> String {
    let (template, struct_name) = if let Some(struct_name) = nested_vec_plain_struct_name(ty, opaque_types, enum_names)
    {
        ("php_vec_vec_named_struct_let_binding.jinja", struct_name)
    } else if let TypeRef::Vec(inner) = ty
        && let TypeRef::Named(struct_name) = inner.as_ref()
        && !opaque_types.contains(struct_name.as_str())
        && !enum_names.contains(struct_name.as_str())
    {
        ("php_vec_named_struct_let_binding.jinja", struct_name.as_str())
    } else {
        return String::new();
    };
    crate::backends::php::template_env::render(
        template,
        crate::alef_context! {
            php_name => name,
            core_import => core_import,
            struct_name => struct_name,
            is_optional => true,
            to_core => false,
        },
    )
}

#[cfg(test)]
mod tests {
    use crate::backends::php::PhpBackend;
    use crate::core::backend::Backend;
    use crate::core::config::new_config::NewAlefConfig;
    use crate::core::ir::ApiSurface;
    use tracing_test::traced_test;

    #[traced_test]
    #[test]
    fn constructor_defaults_without_serde_is_reported() {
        let raw: NewAlefConfig = toml::from_str(
            "[workspace]\nlanguages=[\"php\"]\n[[crates]]\nname=\"fixture\"\nsources=[\"src/lib.rs\"]\n\
             [crates.php]\nconstructor_defaults = true\n",
        )
        .unwrap();
        let mut config = raw.resolve().unwrap().remove(0);
        let directory = tempfile::tempdir().unwrap();
        std::fs::write(directory.path().join("Cargo.toml"), "[dependencies]\n").unwrap();
        config.output_paths.insert("php".into(), directory.path().join("src"));

        PhpBackend.generate_bindings(&ApiSurface::default(), &config).unwrap();

        assert!(logs_contain("constructor_defaults has no effect"));
    }
}
