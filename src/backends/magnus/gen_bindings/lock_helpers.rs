//! The lock helpers a binding with mutex-held handles or an async runtime carries.

use crate::codegen::builder::RustFileBuilder;
use crate::core::ir::{ApiSurface, FunctionDef};
use ahash::AHashSet;

pub(super) fn add_lock_helpers(
    builder: &mut RustFileBuilder,
    has_shared_runtime: bool,
    api: &ApiSurface,
    mutex_types: &AHashSet<String>,
) {
    if !mutex_types.is_empty() {
        builder.add_item(&crate::codegen::handle_locks::each_lock_helpers());
    }
    if has_shared_runtime || !super::classes::busy_types(api, mutex_types).is_empty() {
        builder.add_item(&crate::backends::magnus::template_env::render(
            "magnus_lock_helper.rs.jinja",
            crate::alef_context! {},
        ));
    }
}

/// A trait bridge function locking the handles beside its bridge parameter, as other functions do.
pub(super) fn lock_bridge(
    code: String,
    api: &ApiSurface,
    func: &FunctionDef,
    bridge_index: usize,
    mutex_types: &AHashSet<String>,
    core_import: &str,
) -> anyhow::Result<String> {
    crate::codegen::handle_locks::lock_bridge_function(
        code,
        &crate::codegen::handle_locks::core_function_path(func, core_import),
        func,
        bridge_index,
        mutex_types,
        &Default::default(),
        Some((
            crate::codegen::handle_locks::Busy::Ruby,
            &super::classes::busy_types(api, mutex_types),
        )),
    )
}
