//! Adapter layer for connecting language-specific patterns to alef's backend trait.
//! Handles callback bridges and custom registrations.

pub mod async_method;
pub mod callback_bridge;
pub(crate) mod rust_callable;
pub mod streaming;
pub mod sync_function;

use crate::core::config::{AdapterConfig, AdapterPattern, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, TypeRef};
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

/// Build the PHP method adapters again with what the configuration alone does not say.
///
/// That is the lock of a mutex-held owner and the parameters the core takes as an owned `String`. A
/// qualified path borrows the guard, so no rewrite of `self.inner.` reaches every call.
///
/// The guard is a `std` one and lives to the end of the statement, so an async call holds it across
/// `.await`. `block_on` polls that future on the one thread that took the lock, which the other
/// generated async methods of such an owner rely on too.
pub(crate) fn finish_php_method_bodies(
    bodies: &mut AdapterBodies,
    config: &ResolvedCrateConfig,
    api: &ApiSurface,
    locked_owners: &AHashSet<String>,
) -> anyhow::Result<()> {
    let guard = "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)";
    let borrowed = format!("&mut {guard}");
    for adapter in &config.adapters {
        let Some(owner) = adapter.owner_type.as_deref() else {
            continue;
        };
        let locked = locked_owners.contains(owner);
        let owned = owned_strings(api, owner, adapter);
        if !locked && (owned.is_empty() && adapter.returns.is_some()) {
            continue;
        }
        let (receiver, borrowed) = if locked {
            (guard, borrowed.as_str())
        } else {
            ("self.inner", "&self.inner")
        };
        // A skipped stream has no body to lock.
        let Some(body) = bodies.get_mut(&format!("{owner}.{}", adapter.name)) else {
            continue;
        };
        *body = match adapter.pattern {
            AdapterPattern::SyncFunction => sync_function::php_method_body(adapter, receiver, borrowed)?,
            AdapterPattern::AsyncMethod => async_method::php_method_body(adapter, receiver, borrowed, &owned)?,
            AdapterPattern::Streaming => streaming::php_method_body(adapter, config, receiver, borrowed)?,
            AdapterPattern::CallbackBridge => continue,
        };
    }
    Ok(())
}

/// Build the async method adapters again that pass a string the core takes as an owned `String`,
/// which the configuration alone does not say.
pub(crate) fn finish_async_method_bodies(
    bodies: &mut AdapterBodies,
    config: &ResolvedCrateConfig,
    api: &ApiSurface,
    language: Language,
) -> anyhow::Result<()> {
    for adapter in &config.adapters {
        let Some(owner) = adapter.owner_type.as_deref() else {
            continue;
        };
        let owned = owned_strings(api, owner, adapter);
        if !matches!(adapter.pattern, AdapterPattern::AsyncMethod) || owned.is_empty() {
            continue;
        }
        if let Some(body) = bodies.get_mut(&format!("{owner}.{}", adapter.name)) {
            *body = async_method::generate_body_with_owned(adapter, language, config, &owned)?;
        }
    }
    Ok(())
}

/// The parameters of the adapted method that the core takes as an owned `String`.
pub(crate) fn owned_strings<'a>(api: &'a ApiSurface, owner: &str, adapter: &AdapterConfig) -> Vec<&'a str> {
    let method = adapter.core_path.rsplit("::").next().unwrap_or_default();
    api.types
        .iter()
        .filter(|ty| ty.name == owner)
        .flat_map(|ty| &ty.methods)
        .filter(|candidate| candidate.name == method)
        .flat_map(|method| &method.params)
        .filter(|param| !param.is_ref && is_string(&param.ty))
        .map(|param| param.name.as_str())
        .collect()
}

fn is_string(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::String => true,
        TypeRef::Optional(inner) => is_string(inner),
        _ => false,
    }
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
    use crate::core::config::AdapterParam;
    use crate::core::ir::{MethodDef, ParamDef, TypeDef};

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

                finish_php_method_bodies(&mut bodies, &config, &ApiSurface::default(), &owners).unwrap();

                let body = &bodies["Source.peek"];
                assert!(body.contains(&call), "{pattern:?} `{core_path}`:\n{body}");
                assert_eq!(body.matches("self.inner").count(), 1, "{body}");
                checked += 1;
            }
        }
        assert_eq!(checked, 6);
    }

    fn name_param(is_ref: bool) -> (AdapterParam, ParamDef) {
        let configured = AdapterParam {
            name: "name".into(),
            ty: "String".into(),
            optional: false,
        };
        let extracted = ParamDef {
            name: "name".into(),
            ty: TypeRef::String,
            is_ref,
            ..ParamDef::default()
        };
        (configured, extracted)
    }

    #[test]
    fn a_php_async_adapter_passes_a_string_as_the_core_takes_it_and_converts_only_a_configured_return() {
        let mut checked = 0;
        for (is_ref, argument) in [(true, "peek(name.as_str())"), (false, "peek(name.clone())")] {
            let (configured, extracted) = name_param(is_ref);
            let mut peek = adapter("peek", AdapterPattern::AsyncMethod, "peek");
            peek.params = vec![configured];
            peek.returns = None;
            let mut api = ApiSurface::default();
            api.types.push(TypeDef {
                name: "Source".into(),
                methods: vec![MethodDef {
                    name: "peek".into(),
                    params: vec![extracted],
                    ..MethodDef::default()
                }],
                ..TypeDef::default()
            });
            for error_type in [Some("Error".to_owned()), None] {
                peek.error_type = error_type.clone();
                let config = ResolvedCrateConfig {
                    adapters: vec![peek.clone()],
                    ..ResolvedCrateConfig::default()
                };
                let mut bodies = build_adapter_bodies(&config, Language::Php).unwrap();

                finish_php_method_bodies(&mut bodies, &config, &api, &AHashSet::new()).unwrap();

                let body = &bodies["Source.peek"];
                assert!(body.contains(argument), "{body}");
                assert!(!body.contains("::from"), "{body}");
                assert_eq!(body.contains(".map_err"), error_type.is_some(), "{body}");
                checked += 1;
            }
        }
        assert_eq!(checked, 4);
    }

    fn peek_api(is_ref: bool) -> (AdapterConfig, ApiSurface) {
        let (configured, extracted) = name_param(is_ref);
        let mut peek = adapter("peek", AdapterPattern::AsyncMethod, "peek");
        peek.params = vec![configured];
        peek.returns = None;
        let mut api = ApiSurface::default();
        api.types.push(TypeDef {
            name: "Source".into(),
            methods: vec![MethodDef {
                name: "peek".into(),
                params: vec![extracted],
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        });
        (peek, api)
    }

    #[test]
    fn an_async_adapter_passes_a_string_as_the_core_takes_it_and_converts_only_a_configured_return() {
        let mut checked = 0;
        for (language, borrowed, owned) in [
            (Language::Python, "peek(core_name.as_str())", "peek(core_name)"),
            (Language::Node, "core_req = name.as_str();", "core_req = name;"),
            (Language::Elixir, "peek(name.as_str())", "peek(name)"),
            (Language::R, "peek(name.as_str())", "peek(name)"),
        ] {
            for (is_ref, argument) in [(true, borrowed), (false, owned)] {
                let (peek, api) = peek_api(is_ref);
                let config = ResolvedCrateConfig {
                    adapters: vec![peek],
                    ..ResolvedCrateConfig::default()
                };
                let mut bodies = build_adapter_bodies(&config, language).unwrap();

                finish_async_method_bodies(&mut bodies, &config, &api, language).unwrap();

                let body = &bodies["Source.peek"];
                assert!(body.contains(argument), "{language}:\n{body}");
                assert!(!body.contains("::from)"), "{language}:\n{body}");
                checked += 1;
            }
        }
        assert_eq!(checked, 8);
    }
}
