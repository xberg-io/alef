mod constructors;
mod impl_blocks;
mod instance;
mod opaque;
mod static_methods;
mod trait_names;

pub use constructors::{gen_constructor, gen_constructor_with_renames};
pub(crate) use impl_blocks::has_field_constructor;
pub use impl_blocks::{gen_impl_block, gen_impl_block_with_renames};
pub use instance::gen_method;
pub use opaque::{gen_opaque_constructor, gen_opaque_impl_block};
pub(crate) use static_methods::gen_associated_method;
pub use static_methods::gen_static_method;
pub use trait_names::is_trait_method_name;

fn python_export_name_attr(name: &str, cfg: &super::RustBindingConfig<'_>) -> String {
    if cfg.method_block_attr != Some("pymethods") {
        return String::new();
    }
    let exported = crate::core::keywords::python_ident(name);
    if exported == name {
        return String::new();
    }
    format!("    #[pyo3(name = \"{exported}\")]\n")
}

/// The Python name of a static method whose own name is taken by a field's getter, else `None`.
/// Both bind one class attribute and the method wins, so the factory moves to `from_<name>`. Every
/// site that names a static method in Python asks here. ~keep
pub(crate) fn python_static_export_name_in(
    typ: &crate::core::ir::TypeDef,
    method_name: &str,
    config: &crate::core::config::ResolvedCrateConfig,
) -> Option<String> {
    let field_renames = crate::codegen::shared::binding_fields(&typ.fields)
        .filter_map(|field| {
            let renamed = config.resolve_field_name(crate::core::config::Language::Python, &typ.name, &field.name)?;
            Some((field.name.clone(), renamed))
        })
        .collect();
    python_static_export_name(typ, method_name, Some(&field_renames))
}

/// [`python_static_export_name_in`] with the field renames already collected.
pub(crate) fn python_static_export_name(
    typ: &crate::core::ir::TypeDef,
    method_name: &str,
    field_renames: Option<&std::collections::HashMap<String, String>>,
) -> Option<String> {
    use crate::core::keywords::python_ident;

    let fields: Vec<String> = crate::codegen::shared::binding_fields(&typ.fields)
        .filter(|field| !crate::codegen::private_accessors::is_private_accessor_field(typ, field))
        .map(|field| {
            field_renames
                .and_then(|renames| renames.get(&field.name))
                .cloned()
                .unwrap_or_else(|| python_ident(&field.name))
        })
        .collect();
    if !fields.contains(&python_ident(method_name)) {
        return None;
    }
    let mut name = format!("from_{method_name}");
    while fields.contains(&name) || typ.methods.iter().any(|method| python_ident(&method.name) == name) {
        name.push('_');
    }
    Some(name)
}
