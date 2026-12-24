//! Public entry points for PHP struct method generation.
//!
//! Split out of `structs.rs` so that file stays under the repository's 1,000-line cap after the
//! shared-view getter work; `gen_struct_methods_impl` remains in the parent module.

use crate::backends::php::type_map::PhpMapper;
use crate::core::ir::{EnumDef, TypeDef};
use ahash::AHashSet;

#[allow(clippy::too_many_arguments)]
/// Generate ext-php-rs methods for a struct.
#[allow(dead_code)]
pub(crate) fn gen_struct_methods(
    typ: &TypeDef,
    mapper: &PhpMapper,
    has_serde: bool,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    enums: &[EnumDef],
    mutex_types: &AHashSet<String>,
) -> anyhow::Result<String> {
    super::gen_struct_methods_impl(
        typ,
        mapper,
        has_serde,
        core_import,
        opaque_types,
        enum_names,
        enums,
        &[],
        &AHashSet::new(),
        &[],
        mutex_types,
        &[],
        false,
    )
}

#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub fn gen_struct_methods_with_exclude(
    typ: &TypeDef,
    mapper: &PhpMapper,
    has_serde: bool,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    enums: &[EnumDef],
    exclude_functions: &[String],
    bridge_type_aliases: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
    mutex_types: &AHashSet<String>,
    untagged_union_text_types: &[String],
) -> anyhow::Result<String> {
    super::gen_struct_methods_impl(
        typ,
        mapper,
        has_serde,
        core_import,
        opaque_types,
        enum_names,
        enums,
        exclude_functions,
        bridge_type_aliases,
        never_skip_cfg_field_names,
        mutex_types,
        untagged_union_text_types,
        false,
    )
}

/// [`gen_struct_methods_with_exclude`] plus the `[crates.php]` switches of the binding crate.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_struct_methods_configured(
    typ: &TypeDef,
    mapper: &PhpMapper,
    has_serde: bool,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    enums: &[EnumDef],
    exclude_functions: &[String],
    bridge_type_aliases: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
    mutex_types: &AHashSet<String>,
    untagged_union_text_types: &[String],
    constructor_defaults: bool,
) -> anyhow::Result<String> {
    super::gen_struct_methods_impl(
        typ,
        mapper,
        has_serde,
        core_import,
        opaque_types,
        enum_names,
        enums,
        exclude_functions,
        bridge_type_aliases,
        never_skip_cfg_field_names,
        mutex_types,
        untagged_union_text_types,
        constructor_defaults,
    )
}
