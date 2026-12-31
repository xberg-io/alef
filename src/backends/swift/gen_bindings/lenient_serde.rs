//! `[crates.swift] lenient_serde_types`: a per-type opt-out of strict Swift decoding.

use std::collections::HashSet;

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, TypeRef};

/// The types and enums whose `*FromJson` helper must run the Rust deserializer before it decodes in
/// Swift: each listed one, and each one whose document can hold a listed one.
///
/// A trait bridge's `result_type` enum is left out: the bridge crate declares no `*_from_json` for it.
pub(super) fn rust_validated(api: &ApiSurface, config: &ResolvedCrateConfig) -> HashSet<String> {
    let mut names: HashSet<String> = config
        .swift
        .iter()
        .flat_map(|swift| swift.lenient_serde_types.iter().cloned())
        .collect();
    let owners: Vec<(&str, Vec<&TypeRef>)> = api
        .types
        .iter()
        .map(|ty| {
            let fields = ty.fields.iter().filter(|field| !field.serde_skip);
            (ty.name.as_str(), fields.map(|field| &field.ty).collect())
        })
        .chain(api.enums.iter().map(|item| {
            let fields = item.variants.iter().flat_map(|variant| &variant.fields);
            let fields = fields.filter(|field| !field.serde_skip);
            (item.name.as_str(), fields.map(|field| &field.ty).collect())
        }))
        .collect();
    loop {
        let holders: Vec<String> = owners
            .iter()
            .filter(|(owner, fields)| {
                !names.contains(*owner)
                    && fields
                        .iter()
                        .any(|ty| names.iter().any(|name| ty.references_named(name)))
            })
            .map(|(owner, _)| (*owner).to_owned())
            .collect();
        if holders.is_empty() {
            break;
        }
        names.extend(holders);
    }
    for bridge in config.trait_bridges_for(Language::Swift) {
        if let Some(result_type) = bridge.result_type.as_deref() {
            names.remove(result_type);
        }
    }
    names
}

/// Clears `serde(deny_unknown_fields)` on every listed type or enum, so its Swift decoder is
/// generated as for a permissive one: unknown keys are ignored and custom input codecs (`deserialize_with`,
/// `with`) are no longer a strict-policy error. The Rust type keeps its own policy, and [`rust_validated`] makes the
/// `*FromJson` helpers apply it.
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
