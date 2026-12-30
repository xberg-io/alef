//! The strings a PHP function returns for a string enum, as `AlefVariantName` on the core enum:
//! `alef_wire_name` is what serde writes, and `alef_variant_name` what a free function returns for an
//! enum serde does not write as its variant's wire name. Without serde both name the variant, and a
//! unit enum is matched variant by variant, so it does not have to derive `Debug` either.

use crate::codegen::conversions::{VariantDeclaration, enum_variant_declaration};
use crate::core::ir::EnumDef;
use std::collections::HashSet;

/// The trait the generated return expressions call, implemented by [`variant_name_impl`].
pub(super) const VARIANT_NAME_TRAIT: &str = "#[allow(dead_code)]\ntrait AlefVariantName {\n    fn alef_variant_name(&self) -> String;\n\
     \x20   fn alef_wire_name(&self) -> String;\n}";

/// `AlefVariantName` for the core enum `enum_def`. An enum with data needs `Debug` for its variant name.
pub(super) fn variant_name_impl(enum_def: &EnumDef, is_host_enum: bool, features: &HashSet<&str>) -> String {
    let core_path = enum_def.rust_path.replace('-', "_");
    let variants = || enum_def.variants.iter().chain(&enum_def.excluded_variants);
    let is_unit = variants().all(|variant| variant.fields.is_empty() && !variant.originally_had_data_fields);
    let body = if is_unit {
        let arms: String = variants()
            .filter_map(|variant| {
                let guard = match enum_variant_declaration(variant, is_host_enum, Some(features)) {
                    VariantDeclaration::Drop => return None,
                    VariantDeclaration::Keep { cfg } => {
                        cfg.map_or_else(String::new, |cfg| format!("            #[cfg({cfg})]\n"))
                    }
                };
                let name = &variant.name;
                Some(format!(
                    "{guard}            {core_path}::{name} {{ .. }} => \"{name}\",\n"
                ))
            })
            .collect();
        format!("match self {{\n{arms}            _ => \"\",\n        }}\n        .to_string()")
    } else {
        "format!(\"{self:?}\")".to_string()
    };
    // `has_serde` means both derives. A `serde` attribute shows that one of them is there, and a
    // rename then changes what serde writes. ~keep
    let renamed = enum_def.serde_rename_all.is_some()
        || enum_def.serde_tag.is_some()
        || enum_def.serde_untagged
        || variants().any(|variant| variant.serde_rename.is_some() || variant.serde_untagged);
    let wire = if enum_def.has_serde || renamed {
        "serde_json::to_value(self)\n            .ok()\n            .and_then(|v| v.as_str().map(str::to_string))\n            .unwrap_or_default()"
    } else {
        "self.alef_variant_name()"
    };
    format!(
        "impl AlefVariantName for {core_path} {{\n    #[allow(unreachable_patterns)]\n    \
         fn alef_variant_name(&self) -> String {{\n        {body}\n    }}\n\n    \
         fn alef_wire_name(&self) -> String {{\n        {wire}\n    }}\n}}"
    )
}
