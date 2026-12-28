//! Payload getters for the named variant fields of a data enum that has no serde wire form.

use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};

/// Whether the variant's payload can be read field by field: named fields, every one of a type
/// PyO3 converts by value.
pub(crate) fn has_field_dict_getter(variant: &EnumVariant) -> bool {
    !variant.is_tuple && !variant.fields.is_empty() && variant.fields.iter().all(is_readable)
}

fn is_readable(field: &FieldDef) -> bool {
    !field.sanitized
        && !field.binding_excluded
        && !field.is_boxed
        && field.cfg.is_none()
        && field.newtype_wrapper.is_none()
        && field.core_wrapper == Default::default()
        && field.vec_inner_core_wrapper == Default::default()
        && is_value_type(&field.ty)
}

fn is_value_type(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Char => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => is_value_type(inner),
        _ => false,
    }
}

fn is_copy(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::Char => true,
        TypeRef::Optional(inner) => is_copy(inner),
        _ => false,
    }
}

/// Write the `<variant>` getter that returns the fields as a `dict`, or `None` for another variant.
pub(super) fn write(
    out: &mut String,
    enum_def: &EnumDef,
    variant: &EnumVariant,
    core_path: &str,
    is_host_enum: bool,
    fn_name: &str,
) {
    let fields: Vec<_> = variant
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let binding = format!("field_{index}");
            let value = if is_copy(&field.ty) {
                format!("*{binding}")
            } else {
                format!("{binding}.clone()")
            };
            crate::alef_context! {
                name => crate::core::keywords::rust_raw_ident(&field.name),
                key => field.name.trim_start_matches("r#"),
                binding => binding,
                value => value,
            }
        })
        .collect();
    out.push('\n');
    out.push_str("    #[getter]\n");
    out.push_str(&crate::codegen::template_env::render(
        "generators/enums/py_field_dict_getter.jinja",
        crate::alef_context! {
            fn_name => fn_name,
            core_path => core_path,
            variant => &variant.name,
            fields => fields,
            // A foreign crate's gate cannot be declared here, so its arm is dropped. ~keep
            keep_arm => variant.cfg.is_none() || is_host_enum,
            cfg => variant.cfg.as_deref(),
            open => enum_def.variants.len() > 1
                || enum_def.is_non_exhaustive
                || !enum_def.excluded_variants.is_empty()
                || variant.cfg.is_some(),
        },
    ));
}
