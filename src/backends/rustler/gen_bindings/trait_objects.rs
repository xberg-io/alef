use crate::codegen::generators::trait_bridge::{find_bridge_field, find_bridge_param, is_trait_bridge_managed_fn};
use crate::core::config::{Language, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};

/// Remove the functions and methods that take or return a `dyn Trait` no trait bridge carries.
/// An Elixir caller has no way to build one, and the NIF would name a resource never declared.
pub(super) fn drop_unbridged_trait_object_items(api: &mut ApiSurface, config: &ResolvedCrateConfig) {
    let traits: Vec<String> = api
        .types
        .iter()
        .filter(|typ| typ.is_trait)
        .map(|typ| typ.name.clone())
        .collect();
    if traits.is_empty() {
        return;
    }
    let bridges: Vec<TraitBridgeConfig> = config.trait_bridges_for(Language::Elixir).cloned().collect();
    let is_trait = |ty: &TypeRef| traits.iter().any(|name| ty.references_named(name));
    let takes_trait = |params: &[ParamDef], bridged: Option<usize>| {
        params
            .iter()
            .enumerate()
            .any(|(index, param)| Some(index) != bridged && is_trait(&param.ty))
    };

    let types = std::mem::take(&mut api.types);
    api.functions.retain(|func| {
        let bridged = find_bridge_param(func, &bridges).map(|(index, _)| index);
        let keep = is_trait_bridge_managed_fn(&func.name, &bridges)
            || find_bridge_field(func, &types, &bridges).is_some()
            || !(takes_trait(&func.params, bridged) || is_trait(&func.return_type));
        if !keep {
            tracing::warn!(function = %func.name, "not bound for Elixir: it uses a trait object with no trait bridge");
        }
        keep
    });
    api.types = types;

    for typ in api.types.iter_mut().filter(|typ| !typ.is_trait) {
        let type_name = &typ.name;
        typ.methods.retain(|method| {
            let keep = !(takes_trait(&method.params, None) || is_trait(&method.return_type));
            if !keep {
                tracing::warn!(
                    method = %format!("{type_name}.{}", method.name),
                    "not bound for Elixir: it uses a trait object with no trait bridge"
                );
            }
            keep
        });
    }
}
