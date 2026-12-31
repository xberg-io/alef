//! The `_` arm of a match that names one variant of a foreign enum.

use crate::core::ir::{EnumDef, EnumVariant};

/// The arm `_ => {value}` after the arm of `variant`, or nothing where no build could reach it,
/// which `-D warnings` rejects. `is_host_enum` says whether the binding can name the enum's gates.
pub(super) fn arm(enum_def: &EnumDef, variant: &EnumVariant, is_host_enum: bool, value: &str) -> String {
    let arm = format!("            _ => {value},\n");
    let hidden = enum_def.is_non_exhaustive || !enum_def.excluded_variants.is_empty();
    // A foreign gate drops the variant's own arm, which leaves this one alone in the match. ~keep
    if hidden || (variant.cfg.is_some() && !is_host_enum) {
        return arm;
    }
    let mut reached_when: Vec<String> = Vec::new();
    for other in enum_def.variants.iter().filter(|other| other.name != variant.name) {
        match &other.cfg {
            Some(cfg) if is_host_enum => reached_when.push(cfg.clone()),
            _ => return arm,
        }
    }
    if let Some(cfg) = &variant.cfg {
        reached_when.push(format!("not({cfg})"));
    }
    match reached_when.as_slice() {
        [] => String::new(),
        [only] => format!("            #[cfg({only})]\n{arm}"),
        many => format!("            #[cfg(any({}))]\n{arm}", many.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variant(name: &str, cfg: Option<&str>) -> EnumVariant {
        EnumVariant {
            name: name.into(),
            cfg: cfg.map(str::to_string),
            ..Default::default()
        }
    }

    fn arm_of(variants: &[EnumVariant], is_host_enum: bool) -> String {
        let enum_def = EnumDef {
            variants: variants.to_vec(),
            ..Default::default()
        };
        arm(&enum_def, &variants[0], is_host_enum, "None")
    }

    #[test]
    fn a_sole_variant_needs_no_catch_all() {
        assert_eq!(arm_of(&[variant("A", None)], true), "");
    }

    #[test]
    fn an_ungated_sibling_needs_a_plain_catch_all() {
        let arm = arm_of(&[variant("A", None), variant("B", None)], true);
        assert_eq!(arm, "            _ => None,\n");
    }

    #[test]
    fn the_catch_all_of_gated_variants_is_compiled_only_where_it_is_reachable() {
        let sole = arm_of(&[variant("A", Some("feature = \"a\""))], true);
        assert_eq!(
            sole,
            "            #[cfg(not(feature = \"a\"))]\n            _ => None,\n"
        );

        let gated_sibling = arm_of(&[variant("A", None), variant("B", Some("feature = \"b\""))], true);
        assert_eq!(
            gated_sibling,
            "            #[cfg(feature = \"b\")]\n            _ => None,\n"
        );
    }

    #[test]
    fn a_dropped_foreign_arm_leaves_the_catch_all() {
        let arm = arm_of(&[variant("A", Some("feature = \"a\""))], false);
        assert_eq!(arm, "            _ => None,\n");
    }
}
