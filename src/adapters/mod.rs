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

/// Take the lock of each mutex-held owner in the PHP method adapters, by building their bodies again
/// around the guard: a qualified path borrows it, so no rewrite of `self.inner.` reaches every call.
///
/// The guard is a `std` one and lives to the end of the statement, so an async call holds it across
/// `.await`. `block_on` polls that future on the one thread that took the lock, which the other
/// generated async methods of such an owner rely on too.
pub(crate) fn lock_php_receivers(
    bodies: &mut AdapterBodies,
    config: &ResolvedCrateConfig,
    locked_owners: &AHashSet<String>,
) -> anyhow::Result<()> {
    let guard = "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)";
    let borrowed = format!("&mut {guard}");
    for adapter in &config.adapters {
        let Some(owner) = adapter.owner_type.as_deref() else {
            continue;
        };
        if !locked_owners.contains(owner) {
            continue;
        }
        // A skipped stream has no body to lock.
        let Some(body) = bodies.get_mut(&format!("{owner}.{}", adapter.name)) else {
            continue;
        };
        *body = match adapter.pattern {
            AdapterPattern::SyncFunction => sync_function::php_method_body(adapter, guard, &borrowed)?,
            AdapterPattern::AsyncMethod => async_method::php_method_body(adapter, guard, &borrowed)?,
            AdapterPattern::Streaming => streaming::php_method_body(adapter, config, guard, &borrowed)?,
            AdapterPattern::CallbackBridge => continue,
        };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(name: &str, pattern: AdapterPattern, core_path: &str) -> AdapterConfig {
        AdapterConfig {
            name: name.into(),
            pattern,
            core_path: core_path.into(),
            params: Vec::new(),
            returns: Some("String".into()),
            error_type: Some("Error".into()),
            owner_type: Some("Source".into()),
            item_type: Some("String".into()),
            gil_release: false,
            trait_name: None,
            trait_method: None,
            detect_async: false,
            request_type: None,
            skip_languages: Vec::new(),
        }
    }

    #[test]
    fn every_php_method_adapter_locks_a_mutex_held_owner_for_either_spelling_of_its_path() {
        let guard = "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)";
        let owners = ["Source".to_owned()].into_iter().collect();
        let mut checked = 0;
        for pattern in [
            AdapterPattern::SyncFunction,
            AdapterPattern::AsyncMethod,
            AdapterPattern::Streaming,
        ] {
            for (core_path, call) in [
                ("peek", format!("{guard}.peek()")),
                ("sample::Source::peek", format!("sample::Source::peek(&mut {guard})")),
            ] {
                let config = ResolvedCrateConfig {
                    adapters: vec![adapter("peek", pattern.clone(), core_path)],
                    ..ResolvedCrateConfig::default()
                };
                let mut bodies = build_adapter_bodies(&config, Language::Php).unwrap();

                lock_php_receivers(&mut bodies, &config, &owners).unwrap();

                let body = &bodies["Source.peek"];
                assert!(body.contains(&call), "{pattern:?} `{core_path}`:\n{body}");
                assert_eq!(body.matches("self.inner").count(), 1, "{body}");
                checked += 1;
            }
        }
        assert_eq!(checked, 6);
    }
}
