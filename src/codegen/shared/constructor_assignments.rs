use super::{core_default_field_access, format_default_value, unwrap_or_else_default};
use crate::codegen::field_init::struct_field_init;
use crate::core::ir::{DefaultValue, FieldDef, TypeDef, TypeRef};
use std::collections::HashMap;

/// The options that decide how one field of a config-style constructor is initialised from its
/// (possibly optionalised) constructor parameter.
pub(super) struct ConstructorAssignments<'a> {
    pub(super) option_duration_on_defaults: bool,
    pub(super) optionalize_all_defaults: bool,
    pub(super) optionalize_all_fields: bool,
    pub(super) field_renames: Option<&'a HashMap<String, String>>,
    pub(super) never_skip_cfg_field_names: &'a [String],
    pub(super) type_mapper: &'a dyn Fn(&TypeRef) -> String,
    pub(super) typ: &'a TypeDef,
}

impl ConstructorAssignments<'_> {
    pub(super) fn assignment(&self, f: &FieldDef) -> String {
        let binding_name = self
            .field_renames
            .and_then(|r| r.get(&f.name))
            .map_or_else(|| f.name.as_str(), |s| s.as_str());
        if f.cfg.is_some() {
            if self.never_skip_cfg_field_names.contains(&f.name) {
                if f.optional || matches!(&f.ty, TypeRef::Optional(_)) {
                    return struct_field_init(binding_name, &f.name);
                }
                return format!("{}: {}.unwrap_or_default()", binding_name, f.name);
            }
            return format!("{}: Default::default()", binding_name);
        }
        if (self.option_duration_on_defaults && matches!(f.ty, TypeRef::Duration)) || self.optionalize_all_defaults {
            return struct_field_init(binding_name, &f.name);
        }
        if f.optional || matches!(&f.ty, TypeRef::Optional(_)) {
            struct_field_init(binding_name, &f.name)
        } else if !self.optionalize_all_fields && !f.has_bare_serde_enum_default() {
            struct_field_init(binding_name, &f.name)
        } else if let Some(ref typed_default) = f.typed_default {
            match typed_default {
                // `Empty` *is* `Default::default()`, so the binding type's own default is the
                // right answer by construction.
                DefaultValue::Empty => {
                    format!("{}: {}.unwrap_or_default()", binding_name, f.name)
                }
                // `EnumVariant` is not. `unwrap_or_default()` here calls the *field type's*
                // `Default`, which is a different value from the variant this field defaults
                // to whenever the two disagree — `#[derive(Default)] enum Mode { #[default]
                // Slow, Fast }` with `mode: Mode::Fast` shipped `Slow` to every wasm, pyo3 and
                // extendr caller. The variant name alone cannot be spelled as a path (the
                // extractor drops the enum), so the value is read back off the owning type's
                // own `Default` instead. Types with no `Default` to read keep the old
                // rendering: it is the only expression available, not a claim of correctness. ~keep
                DefaultValue::EnumVariant(_) if core_default_field_access(f, self.typ).is_none() => {
                    format!("{}: {}.unwrap_or_default()", binding_name, f.name)
                }
                _ => {
                    let default_val = format_default_value(f, self.typ, &(self.type_mapper)(&f.ty));
                    // clippy::unnecessary_lazy_evaluations; use unwrap_or_else for heap types.
                    match typed_default {
                        DefaultValue::BoolLiteral(_) | DefaultValue::IntLiteral(_) | DefaultValue::FloatLiteral(_) => {
                            format!("{}: {}.unwrap_or({})", binding_name, f.name, default_val)
                        }
                        _ => unwrap_or_else_default(binding_name, &f.name, &default_val),
                    }
                }
            }
        } else if self.optionalize_all_fields {
            format!("{}: {}.unwrap_or_default()", binding_name, f.name)
        } else {
            struct_field_init(binding_name, &f.name)
        }
    }
}
