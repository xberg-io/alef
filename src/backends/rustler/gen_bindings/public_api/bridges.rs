//! Which parameter of a function, if any, a trait bridge owns.

use crate::core::config::{BridgeBinding, Language, ResolvedCrateConfig};
use crate::core::ir::{ParamDef, TypeRef};

fn named_type(ty: &TypeRef) -> Option<&str> {
    match ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name),
            _ => None,
        },
        _ => None,
    }
}

/// The parameter a bridge takes over directly, matched by parameter name or type alias.
pub(super) fn visitor_bridge_param_index(params: &[ParamDef], config: &ResolvedCrateConfig) -> Option<usize> {
    params.iter().position(|param| {
        config.trait_bridges_for(Language::Elixir).any(|bridge| {
            bridge.param_name.as_deref() == Some(param.name.as_str())
                || named_type(&param.ty).is_some_and(|name| bridge.type_alias.as_deref() == Some(name))
        })
    })
}

/// The options parameter whose field carries a bridge, and that field's name.
pub(super) fn options_field_bridge(params: &[ParamDef], config: &ResolvedCrateConfig) -> Option<(usize, String)> {
    params.iter().enumerate().find_map(|(index, param)| {
        let type_name = named_type(&param.ty)?;
        config.trait_bridges_for(Language::Elixir).find_map(|bridge| {
            (bridge.bind_via == BridgeBinding::OptionsField && bridge.options_type.as_deref() == Some(type_name))
                .then(|| (index, bridge.resolved_options_field().unwrap_or("visitor").to_string()))
        })
    })
}

/// Whether a bridge owns one of `params`, which keeps the Elixir function positional.
pub(crate) fn has_bridge_param(params: &[ParamDef], config: &ResolvedCrateConfig) -> bool {
    visitor_bridge_param_index(params, config).is_some() || options_field_bridge(params, config).is_some()
}
