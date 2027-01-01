//! Trait-object parameters of opaque methods, passed from Ruby as the object to bridge.

use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, CoreWrapper, MethodDef, ParamDef, TypeRef};
use ahash::AHashMap;

/// Active bridges keyed by trait name: the Ruby wrapper struct and the core trait path.
pub(crate) type BridgedTraits = AHashMap<String, (String, String)>;

pub(crate) fn bridged_traits(api: &ApiSurface, bridges: &[TraitBridgeConfig], core_import: &str) -> BridgedTraits {
    bridges
        .iter()
        .filter(|bridge| super::active_bridge_trait(bridge, api).is_some())
        .map(|bridge| {
            let wrapper = crate::codegen::generators::trait_bridge::bridge_wrapper_name("Rb", bridge);
            let path = crate::codegen::generators::trait_bridge::bridge_handle_path(api, bridge, core_import);
            (bridge.trait_name.clone(), (wrapper, path))
        })
        .collect()
}

fn trait_name(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) => trait_name(inner),
        _ => None,
    }
}

/// The Rust type a Ruby-facing parameter is received as.
pub(crate) fn param_type(ty: &TypeRef, traits: &BridgedTraits) -> String {
    match trait_name(ty) {
        Some(name) if traits.contains_key(name) => "magnus::Value".to_string(),
        _ => crate::backends::magnus::type_map::param_type(ty),
    }
}

/// The method's bridged parameters rewritten for the call, and the bindings that wrap each Ruby
/// object in its bridge. `None` when a bridged parameter is not an owned `Arc<dyn Trait>`, which
/// the binding cannot lend to the core method.
pub(crate) fn wrap_params(method: &MethodDef, traits: &BridgedTraits) -> Option<(Vec<ParamDef>, String)> {
    let mut preamble = String::new();
    let mut params = method.params.clone();
    for param in &mut params {
        let Some((wrapper, path)) = trait_name(&param.ty).and_then(|name| traits.get(name)) else {
            continue;
        };
        let optional = param.optional || matches!(param.ty, TypeRef::Optional(_));
        if optional || param.is_ref || param.core_wrapper != CoreWrapper::Arc {
            return None;
        }
        let name = &param.name;
        preamble.push_str(&format!(
            "let {name} = std::sync::Arc::new({wrapper}::new({name}, String::new())?) as std::sync::Arc<dyn {path}>;\n        "
        ));
        // The bound value is passed by move, exactly like an owned string. ~keep
        param.ty = TypeRef::String;
        param.core_wrapper = CoreWrapper::None;
    }
    Some((params, preamble))
}
