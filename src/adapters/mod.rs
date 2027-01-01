//! Adapter layer for connecting language-specific patterns to alef's backend trait.
//! Handles callback bridges and custom registrations.

pub mod async_method;
pub mod callback_bridge;
pub(crate) mod rust_callable;
pub mod streaming;
pub mod sync_function;

use crate::core::config::{AdapterConfig, AdapterPattern, Language, ResolvedCrateConfig};
use ahash::{AHashMap, AHashSet};

/// Key: "TypeName.method_name" for methods, "function_name" for free functions.
/// For streaming adapters, an additional entry "Owner.adapter_name.__stream_struct__"
/// (or "adapter_name.__stream_struct__" when no owner is set) holds the iterator
/// struct definition. The adapter-name qualifier is required so that multiple
/// streaming adapters declared on the same owner with the same item_type each get
/// their own iterator/handle struct instead of colliding under a shared item_type key.
pub type AdapterBodies = AHashMap<String, String>;

/// Build the streaming-struct lookup key for an adapter. Mirrors the writer in
/// [`build_adapter_bodies`] so per-backend `gen_bindings/mod.rs` files can look up
/// the body via the same canonical scheme.
pub fn stream_struct_key(adapter: &AdapterConfig) -> String {
    match adapter.owner_type.as_deref() {
        Some(owner) => format!("{}.{}.__stream_struct__", owner, adapter.name),
        None => format!("{}.__stream_struct__", adapter.name),
    }
}

/// Get the key for looking up a streaming adapter's method body.
pub fn stream_adapter_body_key(method_name: &str) -> String {
    format!("{}.__stream_body__", method_name)
}

/// Make streaming bodies take the lock of an owner that is wrapped in a mutex for its `&mut self`
/// methods: `from` is the receiver the body names and `to` the locked one. The guard only has to
/// live until the core returns the `'static` stream.
pub(crate) fn lock_stream_receivers(
    bodies: &mut AdapterBodies,
    adapters: &[AdapterConfig],
    locked_owners: &AHashSet<String>,
    from: &str,
    to: &str,
) {
    for adapter in adapters {
        let Some(owner) = adapter.owner_type.as_deref() else {
            continue;
        };
        if !matches!(adapter.pattern, AdapterPattern::Streaming) || !locked_owners.contains(owner) {
            continue;
        }
        if let Some(body) = bodies.get_mut(&format!("{owner}.{}", adapter.name)) {
            *body = body.replace(from, to);
        }
    }
}

/// Take the lock of each mutex-held owner in the PHP method adapters.
pub(crate) fn lock_php_receivers(
    bodies: &mut AdapterBodies,
    adapters: &[AdapterConfig],
    locked_owners: &AHashSet<String>,
) -> anyhow::Result<()> {
    let locked = "self.inner.lock().unwrap_or_else(|e| e.into_inner()).";
    lock_stream_receivers(bodies, adapters, locked_owners, "self.inner.", locked);
    for adapter in adapters {
        let Some(owner) = adapter.owner_type.as_deref() else {
            continue;
        };
        if matches!(adapter.pattern, AdapterPattern::SyncFunction) && locked_owners.contains(owner) {
            bodies.insert(
                format!("{owner}.{}", adapter.name),
                sync_function::locked_php_method_body(adapter)?,
            );
        }
    }
    Ok(())
}

/// Build a map of adapter-generated method/function bodies for a language.
pub fn build_adapter_bodies(config: &ResolvedCrateConfig, language: Language) -> anyhow::Result<AdapterBodies> {
    let mut bodies = AHashMap::new();

    for adapter in &config.adapters {
        let key = if let Some(owner) = &adapter.owner_type {
            format!("{}.{}", owner, adapter.name)
        } else {
            adapter.name.clone()
        };

        match adapter.pattern {
            AdapterPattern::SyncFunction => {
                let body = sync_function::generate_body(adapter, language, config)?;
                bodies.insert(key, body);
            }
            AdapterPattern::AsyncMethod => {
                let body = async_method::generate_body(adapter, language, config)?;
                bodies.insert(key, body);
            }
            AdapterPattern::Streaming => {
                let lang_str = language.to_string();
                if adapter.skip_languages.iter().any(|l| l == &lang_str) {
                    continue;
                }
                let (method_body, struct_def) = streaming::generate_body(adapter, language, config)?;
                bodies.insert(key, method_body);
                if let Some(struct_code) = struct_def {
                    bodies.insert(stream_struct_key(adapter), struct_code);
                }
            }
            AdapterPattern::CallbackBridge => {
                let (struct_code, impl_code) = callback_bridge::generate(adapter, language, config)?;
                let struct_key = format!("{}.__bridge_struct__", adapter.name);
                bodies.insert(struct_key, struct_code);
                let impl_key = format!("{}.__bridge_impl__", adapter.name);
                bodies.insert(impl_key, impl_code);
                continue;
            }
        }
    }

    Ok(bodies)
}
