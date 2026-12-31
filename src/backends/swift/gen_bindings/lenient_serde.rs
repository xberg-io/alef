//! `[crates.swift] lenient_serde_types`: a per-type opt-out of strict Swift decoding.

use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::ApiSurface;

/// Clears `serde(deny_unknown_fields)` on every listed type or enum, so its Swift decoder is
/// generated as for a permissive one: unknown keys are ignored and custom input codecs (`deserialize_with`,
/// `with`) are no longer a strict-policy error. The Rust type keeps its own policy.
///
/// Entries are checked against the whole extracted API, before feature and exclusion filtering, so
/// one entry serves every feature set; a name that matches no strict type fails generation.
pub(super) fn apply(mut api: ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<ApiSurface> {
    let names = config
        .swift
        .as_ref()
        .map_or(&[][..], |swift| &swift.lenient_serde_types[..]);
    for name in names {
        let flag = api
            .types
            .iter_mut()
            .filter(|ty| &ty.name == name)
            .map(|ty| &mut ty.serde_deserialization.deny_unknown_fields)
            .chain(
                api.enums
                    .iter_mut()
                    .filter(|item| &item.name == name)
                    .map(|item| &mut item.serde_deny_unknown_fields),
            )
            .find(|strict| **strict)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "[crates.swift] lenient_serde_types entry '{name}' names no type with serde(deny_unknown_fields)"
                )
            })?;
        *flag = false;
    }
    Ok(api)
}
