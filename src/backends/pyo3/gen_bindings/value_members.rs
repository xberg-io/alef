//! Adds enum methods and value comparisons to a wrapper's `#[pymethods]` block.

use super::enum_method_body::enum_method;
use crate::backends::pyo3::enum_methods::{bound_enum_methods, warn_skipped_enum_methods};
use crate::backends::pyo3::value_traits::{
    enum_comparisons, fieldless_comparisons, type_comparisons_or_reason, warn_foreign_gates,
};
use crate::codegen::generators::RustBindingConfig;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, EnumDef, TypeDef};
use ahash::AHashSet;

pub(super) struct MethodEnv<'a> {
    pub(super) api: &'a ApiSurface,
    pub(super) config: &'a ResolvedCrateConfig,
    pub(super) mapper: &'a dyn TypeMapper,
    pub(super) cfg: &'a RustBindingConfig<'a>,
    pub(super) opaque_types: &'a AHashSet<String>,
    pub(super) mutex_types: &'a AHashSet<String>,
}

pub(super) fn warn_unbound_enum_members(enum_def: &EnumDef, api: &ApiSurface, config: &ResolvedCrateConfig) {
    warn_skipped_enum_methods(enum_def, api, config);
    warn_foreign_gates(api, config, &enum_def.rust_path, &enum_def.original_rust_path);
}

/// Insert the methods and comparisons of an enum at the top of its `#[pymethods]` block, adding the
/// block where the enum has none.
pub(super) fn add_enum_members(code: String, enum_def: &EnumDef, core_path: &str, env: &MethodEnv<'_>) -> String {
    let mut members: String = bound_enum_methods(enum_def, env.api, env.config)
        .iter()
        .map(|binding| enum_method(enum_def, binding, core_path, env))
        .collect();
    let code = match fieldless_comparisons(enum_def, env.api, env.config) {
        Ok(Some(comparisons)) => comparisons.apply_to_fieldless(&code, enum_def),
        Ok(None) => code,
        Err(reason) => {
            tracing::warn!("{reason}");
            code
        }
    };
    if let Some(comparisons) = enum_comparisons(enum_def, env.api, env.config) {
        members.push_str(&comparisons.rust_methods());
    }
    if members.is_empty() {
        return code;
    }
    let opening = format!("#[pymethods]\nimpl {} {{", enum_def.name);
    code.replacen(&opening, &format!("{opening}{members}"), 1)
}

/// Append the comparisons of a struct to its `#[pymethods]` block.
pub(super) fn add_type_comparisons(
    impl_block: String,
    typ: &TypeDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    convertible: &AHashSet<String>,
) -> String {
    warn_foreign_gates(api, config, &typ.rust_path, &typ.original_rust_path);
    let comparisons = match type_comparisons_or_reason(typ, api, config, convertible) {
        Ok(Some(comparisons)) => comparisons,
        Ok(None) => return impl_block,
        Err(reason) => {
            tracing::warn!("{reason}");
            return impl_block;
        }
    };
    let members = comparisons.rust_methods();
    let mut block = impl_block;
    match block.rfind('}') {
        Some(close) => block.insert_str(close, &members),
        None => block = format!("#[pymethods]\nimpl {} {{\n{members}}}", typ.name),
    }
    block
}
