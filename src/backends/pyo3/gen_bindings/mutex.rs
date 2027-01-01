use crate::adapters::AdapterBodies;
use crate::adapters::streaming::{OwnerLock, python_locked_body};
use crate::codegen::generators;
use crate::core::config::{AdapterPattern, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, FunctionDef, ReceiverKind};
use ahash::AHashSet;

/// Make the streaming bodies of owners wrapped in a mutex for their `&mut self` methods open the
/// stream under the lock, however the core method is named.
pub(super) fn lock_stream_owners(
    bodies: &mut AdapterBodies,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<()> {
    for adapter in &config.adapters {
        if !matches!(adapter.pattern, AdapterPattern::Streaming) {
            continue;
        }
        let Some(owner) = api.types.iter().find(|typ| {
            adapter.owner_type.as_deref() == Some(typ.name.as_str())
                && typ.is_opaque
                && generators::type_needs_mutex(typ)
        }) else {
            continue;
        };
        let Some(body) = bodies.get_mut(&format!("{}.{}", owner.name, adapter.name)) else {
            continue;
        };
        let lock = if generators::type_needs_tokio_mutex(owner) {
            OwnerLock::Tokio
        } else {
            OwnerLock::Std
        };
        let mutable = owner
            .methods
            .iter()
            .any(|method| method.name == adapter.name && method.receiver == Some(ReceiverKind::RefMut));
        *body = python_locked_body(adapter, config, lock, mutable)?;
    }
    Ok(())
}

/// Whether a free function's return type involves an opaque type that requires the
/// tokio variant of `Mutex` (because every `&mut self` method on that type is async).
pub(super) fn returns_tokio_mutex_type(func: &FunctionDef, tokio_mutex_types: &AHashSet<String>) -> bool {
    use crate::core::ir::TypeRef;
    fn check(ty: &TypeRef, set: &AHashSet<String>) -> bool {
        match ty {
            TypeRef::Named(n) => set.contains(n.as_str()),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => check(inner, set),
            _ => false,
        }
    }
    check(&func.return_type, tokio_mutex_types)
}

pub(super) fn rewrite_to_tokio_mutex_struct(struct_code: &str) -> String {
    struct_code.replace("Arc<std::sync::Mutex<", "Arc<tokio::sync::Mutex<")
}

pub(super) fn rewrite_to_tokio_mutex_impl(impl_code: &str) -> String {
    impl_code
        .replace("Arc<std::sync::Mutex<", "Arc<tokio::sync::Mutex<")
        .replace("Arc::new(std::sync::Mutex::new(", "Arc::new(tokio::sync::Mutex::new(")
        // A synchronous method cannot await the lock.
        .replace("py.detach(move || inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)", "py.detach(move || inner.blocking_lock()")
        .replace("self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)", "self.inner.blocking_lock()")
        .replace(".lock().unwrap_or_else(std::sync::PoisonError::into_inner)", ".lock().await")
}
