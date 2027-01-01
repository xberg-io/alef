//! serde's default representation of a data enum: a unit variant is its bare name, any other
//! variant an object whose sole key is that name.

use crate::codegen::naming::{go_variant_name, wire_variant_value};
use crate::core::ir::{EnumDef, EnumVariant};

pub(super) fn is_unit_variant(variant: &EnumVariant) -> bool {
    variant.fields.is_empty() && !variant.is_tuple
}

pub(super) fn unit_variant_marshalers(variant_struct_name: &str, wire_value: &str) -> String {
    crate::backends::go::template_env::render(
        "data_enum_scalar_marshalers.jinja",
        crate::alef_context! {
            variant_struct_name => variant_struct_name,
            unit_wire_value => wire_value,
        },
    )
}

/// The body of `Unmarshal{Enum}`: the discriminator is the string itself or the object's sole key.
pub(super) fn external_tagged_unmarshal_body(go_enum_name: &str, enum_def: &EnumDef) -> String {
    let variants: Vec<(bool, String, String)> = enum_def
        .variants
        .iter()
        .map(|variant| {
            let wire_value = wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enum_def.serde_rename_all.as_deref(),
            );
            let struct_name = format!("{go_enum_name}{}", go_variant_name(&variant.name));
            (is_unit_variant(variant), wire_value, struct_name)
        })
        .collect();
    let unit_variants: Vec<minijinja::Value> = variants
        .iter()
        .filter(|(is_unit, ..)| *is_unit)
        .map(|(_, wire_value, struct_name)| crate::alef_context! { wire_value, struct_name })
        .collect();
    let mut out = crate::backends::go::template_env::render(
        "data_enum_unmarshal_external_header.jinja",
        crate::alef_context! {
            go_enum_name => go_enum_name,
            unit_variants => unit_variants,
        },
    );
    for (_, wire_value, variant_struct_name) in &variants {
        out.push_str(&crate::backends::go::template_env::render(
            "data_enum_unmarshal_external_variant.jinja",
            crate::alef_context! {
                wire_value => wire_value,
                variant_struct_name => variant_struct_name,
            },
        ));
    }
    out.push_str(&crate::backends::go::template_env::render(
        "data_enum_unmarshal_external_footer.jinja",
        crate::alef_context! {
            go_enum_name => go_enum_name,
        },
    ));
    out
}
