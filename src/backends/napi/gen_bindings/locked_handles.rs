//! Support for handles that are `Arc<std::sync::Mutex<_>>` because they have `&mut self` methods.

use crate::adapters::AdapterBodies;
use crate::codegen::builder::RustFileBuilder;
use crate::codegen::handle_locks::{distinct_lock_helpers, handles_held_across_await};
use crate::core::config::{AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use ahash::AHashSet;

/// Emit the locking helpers, lock the streaming adapter bodies of mutex-held owners, and return the
/// types an async export holds.
pub(super) fn add_mutex_support(
    builder: &mut RustFileBuilder,
    bodies: &mut AdapterBodies,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    mutex_types: &AHashSet<String>,
) -> anyhow::Result<AHashSet<String>> {
    if !mutex_types.is_empty() {
        builder.add_item(&super::functions::gen_run_local_helper());
        builder.add_item(&distinct_lock_helpers());
    }
    for adapter in &config.adapters {
        if matches!(adapter.pattern, AdapterPattern::Streaming)
            && let Some(owner) = &adapter.owner_type
            && mutex_types.contains(owner)
            && let Some(body) = bodies.get_mut(&format!("{owner}.{}", adapter.name))
        {
            *body = crate::adapters::streaming::node_locked_body(adapter, config)?;
        }
    }
    Ok(handles_held_across_await(api, config, mutex_types))
}
