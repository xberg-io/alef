//! The requirement a generated Swift trait bridge protocol declares for one trait method.

use super::{bridge_artifacts, effective_exclude_types, trait_bridge};
use crate::core::config::{BridgeBinding, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, MethodDef};
use heck::ToLowerCamelCase;
use std::collections::HashSet;

pub(crate) struct SwiftCallback {
    pub name: String,
    /// Each parameter's Swift name and type, in declaration order.
    pub params: Vec<(String, String)>,
    pub return_type: String,
    pub throws: bool,
    /// Visitor protocols declare `_` for every argument label.
    pub labelled: bool,
}

impl SwiftCallback {
    pub(crate) fn signature(&self) -> String {
        let prefix = if self.labelled { "" } else { "_ " };
        let params: Vec<String> = self
            .params
            .iter()
            .map(|(name, ty)| format!("{prefix}{name}: {ty}"))
            .collect();
        let throws = if self.throws { " throws" } else { "" };
        format!(
            "func {}({}){throws} -> {}",
            self.name,
            params.join(", "),
            self.return_type
        )
    }

    pub(crate) fn call(&self, receiver: &str) -> String {
        let args: Vec<String> = self
            .params
            .iter()
            .map(|(name, _)| {
                if self.labelled {
                    format!("{name}: {name}")
                } else {
                    name.clone()
                }
            })
            .collect();
        format!("{receiver}.{}({})", self.name, args.join(", "))
    }
}

/// `None` when `trait_name` has no Swift trait bridge.
pub(crate) fn swift_bridge_callback(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    trait_name: &str,
    method: &MethodDef,
) -> Option<SwiftCallback> {
    let bridge = config
        .trait_bridges_for(Language::Swift)
        .find(|bridge| bridge.trait_name == trait_name && !bridge.exclude_languages.iter().any(|l| l == "swift"))?;
    let name = method.name.to_lower_camel_case();

    if bridge.bind_via == BridgeBinding::OptionsField {
        let exclude_types = effective_exclude_types(config, api);
        return Some(SwiftCallback {
            name,
            params: bridge_artifacts::swift_protocol_param_list(method, &exclude_types),
            return_type: bridge.result_type.clone().unwrap_or_else(|| "Void".to_string()),
            throws: false,
            labelled: false,
        });
    }

    // Every `Named` type a plugin protocol mentions crosses as a JSON string.
    let mut named = HashSet::new();
    for param in &method.params {
        trait_bridge::collect_named_types(&param.ty, &mut named);
    }
    trait_bridge::collect_named_types(&method.return_type, &mut named);
    let opaque_types: HashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    Some(SwiftCallback {
        name,
        params: trait_bridge::swift_method_param_list(&method.params, &named),
        return_type: trait_bridge::protocol_method_return_type(method, &named, &opaque_types),
        throws: method.error_type.is_some(),
        labelled: true,
    })
}
