//! Struct-level core↔binding conversion emission.
//!
//! A generated class stores its data in a copy-on-write mirror (`cow`), never inline, so both
//! conversion directions run against the mirror type and get a thin `From` impl for the exported
//! class. Split out of `mod.rs` so the orchestration file stays within its size budget.

use crate::backends::wasm::gen_bindings::cow::{self, COW_FIELD};
use crate::codegen::builder::RustFileBuilder;
use crate::codegen::conversions::ConversionConfig;
use crate::core::ir::ApiSurface;
use ahash::AHashSet;

use super::types;

#[allow(clippy::too_many_arguments)]
pub(super) fn add_struct_conversions(
    builder: &mut RustFileBuilder,
    api: &ApiSurface,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    exclude_types: &[String],
    convertible: &AHashSet<String>,
    core_to_binding_convertible: &AHashSet<String>,
    input_types: &AHashSet<String>,
    self_delegating_types: &AHashSet<String>,
    config: &ConversionConfig<'_>,
) {
    for typ in api.types.iter().filter(|typ| !typ.is_trait) {
        if exclude_types.contains(&typ.name) {
            continue;
        }
        let is_strict = crate::codegen::conversions::can_generate_conversion(typ, convertible);
        let is_relaxed = crate::codegen::conversions::can_generate_conversion(typ, core_to_binding_convertible);
        if !is_strict && !is_relaxed {
            continue;
        }

        let value_name = cow::value_type_name(typ, config.type_name_prefix, &api.types);
        let value_type = format!("{}{value_name}", config.type_name_prefix);
        let wrapper_type = format!("{}{}", config.type_name_prefix, typ.name);
        let core_path =
            crate::codegen::conversions::core_type_path_remapped(typ, core_import, config.source_crate_remaps);
        let core_type = if typ.has_lifetime_params {
            format!("{core_path}<'_>")
        } else {
            core_path
        };

        if is_strict && (input_types.contains(&typ.name) || self_delegating_types.contains(&typ.name)) {
            let mut mirror = typ.clone();
            mirror.name = value_name.clone();
            builder.add_item(&crate::codegen::conversions::gen_from_binding_to_core_cfg(
                &mirror,
                core_import,
                config,
            ));
            builder.add_item(&to_core_impl(&wrapper_type, &value_type, &core_type));
        }

        let mut mirror = types::types_helpers::suppress_explicit_newtype_flatten_for_core_to_binding(typ);
        mirror.name = value_name;
        builder.add_item(&crate::codegen::conversions::gen_from_core_to_binding_cfg(
            &mirror,
            core_import,
            opaque_types,
            config,
        ));
        builder.add_item(&from_core_impl(&wrapper_type, &value_type, &core_type));
    }
}

/// `impl From<core> for WasmT`: box the mirrored value the shared generator just produced.
fn from_core_impl(wrapper_type: &str, value_type: &str, core_type: &str) -> String {
    format!(
        "impl From<{core_type}> for {wrapper_type} {{\n    fn from(val: {core_type}) -> Self {{\n        \
         Self {{ {COW_FIELD}: ::std::rc::Rc::new(<{value_type} as From<{core_type}>>::from(val)) }}\n    }}\n}}"
    )
}

/// `impl From<WasmT> for core`: unwrap the shared mirror, converting in place when this handle is
/// the only owner and cloning it once otherwise (a getter result and the parent share it).
fn to_core_impl(wrapper_type: &str, value_type: &str, core_type: &str) -> String {
    format!(
        "impl From<{wrapper_type}> for {core_type} {{\n    fn from(val: {wrapper_type}) -> Self {{\n        \
         match ::std::rc::Rc::try_unwrap(val.{COW_FIELD}) {{\n            \
         Ok(value) => <{core_type} as From<{value_type}>>::from(value),\n            \
         Err(shared) => <{core_type} as From<{value_type}>>::from((*shared).clone()),\n        \
         }}\n    }}\n}}"
    )
}
