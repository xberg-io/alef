//! The hand-written term decoder of a unit enum.

use super::variant_wire_name;
use crate::codegen::cfg_variants::{cfg_prefix, host_variant_cfg};
use crate::core::ir::{EnumDef, EnumVariant};

/// Emit `{Enum}::from_term`, which accepts the atom or the serde wire-name string.
pub(super) fn gen_from_term(enum_def: &EnumDef, declared_variants: &[&EnumVariant], is_host_enum: bool) -> String {
    let name = &enum_def.name;
    let wire_names: Vec<(&str, String)> = declared_variants
        .iter()
        .map(|variant| (variant.name.as_str(), variant_wire_name(variant, enum_def)))
        .collect();
    let accepted = wire_names
        .iter()
        .map(|(_, wire)| wire.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    // Wire names are arbitrary serde renames, so each is emitted as an escaped Rust literal and ~keep
    // the accepted list is passed as an argument rather than spliced into the format string. ~keep
    let arms = wire_names
        .iter()
        .zip(declared_variants)
        .map(|((variant, wire), declared)| {
            let cfg = cfg_prefix(host_variant_cfg(declared, is_host_enum));
            format!("            {cfg}{wire:?} => Ok(Self::{variant}),")
        })
        .collect::<Vec<_>>()
        .join("\n");
    format!(
        "impl {name} {{\n    /// Decode an atom or the serde wire-name string for this unit enum.\n    pub fn from_term(value: rustler::Term<'_>) -> Result<Self, String> {{\n        if let Ok(value) = value.decode::<Self>() {{\n            return Ok(value);\n        }}\n        let wire: String = value\n            .decode()\n            .map_err(|_| \"expected an atom or string\".to_string())?;\n        match wire.as_str() {{\n{arms}\n            other => Err(format!(\"unknown variant `{{other}}`, expected one of: {{}}\", {accepted:?})),\n        }}\n    }}\n}}\n"
    )
}
