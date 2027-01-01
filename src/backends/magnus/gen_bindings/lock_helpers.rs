//! The lock helpers a binding with mutex-held handles or an async runtime carries.

use crate::codegen::builder::RustFileBuilder;
use crate::core::ir::ApiSurface;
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
