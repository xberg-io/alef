//! The classes a Ruby extension defines, which an exception class cannot reuse.

use super::{classes, is_reserved_enum};
use crate::codegen::error_gen::{ReservedClassNames, reserve_class_names};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{EnumDef, TypeDef};

/// Reserve the class names for as long as the returned value lives. Only an enum that gets a class
/// counts: a unit enum travels as a `Symbol`, so an exception may keep its name. ~keep
pub(crate) fn reserve_ruby_class_names(
    config: &ResolvedCrateConfig,
    types: &[TypeDef],
    enums: &[EnumDef],
) -> ReservedClassNames {
    let ruby = config.ruby.as_ref();
    let absent = |name: &str| ruby.is_some_and(|ruby| ruby.exclude_types.iter().any(|excluded| excluded == name));
    let core_import = config.core_import_name();
    let features = crate::codegen::cfg::enabled_features_for_language(config, Language::Ruby);
    reserve_class_names(types, enums, absent, |item| {
        if is_reserved_enum(&item.name) || absent(&item.name) {
            return false;
        }
        if classes::is_native_payload_enum(item) {
            return true;
        }
        // A tagged data enum gets its classes from `native.rb`.
        if item.serde_tag.is_some() {
            return item.variants.iter().any(|variant| !variant.fields.is_empty());
        }
        !classes::data_enum_variant_constructor_registrations(item, &core_import, Some(features.as_slice())).is_empty()
    })
}
