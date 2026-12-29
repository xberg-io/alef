//! Adds enum methods and value comparisons to a wrapper's `#[pymethods]` block.

use crate::backends::pyo3::enum_methods::exposed_enum_methods;
use crate::backends::pyo3::value_traits::{enum_comparisons, type_comparisons};
use crate::codegen::generators::{AdapterBodies, RustBindingConfig, methods::gen_associated_method};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, EnumDef, MethodDef, ReceiverKind, TypeDef};
use ahash::AHashSet;

pub(super) struct MethodEnv<'a> {
    pub(super) api: &'a ApiSurface,
    pub(super) config: &'a ResolvedCrateConfig,
    pub(super) mapper: &'a dyn TypeMapper,
    pub(super) cfg: &'a RustBindingConfig<'a>,
    pub(super) opaque_types: &'a AHashSet<String>,
    pub(super) mutex_types: &'a AHashSet<String>,
}

fn enum_method(enum_def: &EnumDef, method: &MethodDef, core_path: &str, env: &MethodEnv<'_>) -> String {
    let owner = TypeDef {
        name: enum_def.name.clone(),
        rust_path: core_path.to_string(),
        ..Default::default()
    };
    let receiver = match method.receiver {
        Some(ReceiverKind::Owned) => Some("self.inner.clone()"),
        Some(_) => Some("&self.inner"),
        None => None,
    };
    let code = gen_associated_method(
        method,
        env.mapper,
        env.cfg,
        &owner,
        &AdapterBodies::default(),
        env.opaque_types,
        env.mutex_types,
        receiver,
    );
    match &method.cfg {
        Some(cfg) => format!("\n    #[cfg({cfg})]\n{code}\n"),
        None => format!("\n{code}\n"),
    }
}

/// Insert the methods and comparisons of a data enum at the top of its `#[pymethods]` block.
pub(super) fn add_enum_members(code: String, enum_def: &EnumDef, core_path: &str, env: &MethodEnv<'_>) -> String {
    let mut members: String = exposed_enum_methods(enum_def, env.api, env.config)
        .into_iter()
        .map(|method| enum_method(enum_def, method, core_path, env))
        .collect();
    if let Some(comparisons) = enum_comparisons(enum_def, env.api) {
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
    let Some(comparisons) = type_comparisons(typ, api, config, convertible) else {
        return impl_block;
    };
    let members = comparisons.rust_methods();
    let mut block = impl_block;
    match block.rfind('}') {
        Some(close) => block.insert_str(close, &members),
        None => block = format!("#[pymethods]\nimpl {} {{\n{members}}}", typ.name),
    }
    block
}
