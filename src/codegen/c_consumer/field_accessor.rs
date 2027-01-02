//! Which fields the FFI crate exports an accessor for, and so which `{prefix}_{type}_{name}`
//! symbols a method cannot have. The FFI backend emits by this decision and every backend that
//! calls the C ABI leaves out by it, so it is read from the unfiltered surface: a backend's own
//! excludes do not change what the FFI crate exports. ~keep

use crate::core::config::{BridgeBinding, Language, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, FieldDef, MethodDef, TypeDef, TypeRef};
use ahash::AHashSet;
use std::borrow::Cow;

/// The accessor decision for one surface.
pub(crate) struct FieldAccessors {
    borrowed_types: AHashSet<String>,
    bridges: Vec<TraitBridgeConfig>,
}

impl FieldAccessors {
    pub(crate) fn new(api: &ApiSurface, config: &ResolvedCrateConfig) -> Self {
        Self {
            borrowed_types: borrowed_handle_types(&api.types),
            bridges: config.trait_bridges_for(Language::Ffi).cloned().collect(),
        }
    }

    /// Whether the FFI crate exports the accessor of `field`.
    pub(crate) fn emits(&self, typ: &TypeDef, field: &FieldDef) -> bool {
        !typ.is_trait
            && !field.sanitized
            && !field.binding_excluded
            && !crosses_borrowed_handle_boundary(&field.ty, &self.borrowed_types)
            && getter_is_reachable(typ, field, &self.bridges)
    }

    /// Whether the accessor of a field of `typ` takes the symbol a method called `name` would have.
    pub(crate) fn takes_symbol_of(&self, typ: &TypeDef, name: &str) -> bool {
        typ.fields
            .iter()
            .any(|field| field.name == name && self.emits(typ, field))
    }

    /// A static method whose symbol an accessor takes: no handle can stand in for it, so the C ABI
    /// and its consumers leave it out.
    pub(crate) fn shadows(&self, typ: &TypeDef, method: &MethodDef) -> bool {
        method.is_static && self.takes_symbol_of(typ, &method.name)
    }
}

/// `api` without the static methods a field accessor shadows. For a backend that calls the C ABI,
/// before it filters the surface by its own rules.
pub(crate) fn without_shadowed_statics<'a>(api: &'a ApiSurface, config: &ResolvedCrateConfig) -> Cow<'a, ApiSurface> {
    let accessors = FieldAccessors::new(api, config);
    let shadowed = |typ: &TypeDef| typ.methods.iter().any(|method| accessors.shadows(typ, method));
    if !api.types.iter().any(shadowed) {
        return Cow::Borrowed(api);
    }
    let mut narrowed = api.clone();
    for (typ, source) in narrowed.types.iter_mut().zip(&api.types) {
        typ.methods.retain(|method| !accessors.shadows(source, method));
    }
    Cow::Owned(narrowed)
}

/// Types with a lifetime parameter, which no accessor can hand out a handle to.
pub(crate) fn borrowed_handle_types(types: &[TypeDef]) -> AHashSet<String> {
    types
        .iter()
        .filter(|typ| typ.has_lifetime_params)
        .map(|typ| typ.name.clone())
        .collect()
}

pub(crate) fn crosses_borrowed_handle_boundary(ty: &TypeRef, borrowed_types: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Named(name) => borrowed_types.contains(name),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => crosses_borrowed_handle_boundary(inner, borrowed_types),
        TypeRef::Map(key, value) => {
            crosses_borrowed_handle_boundary(key, borrowed_types)
                || crosses_borrowed_handle_boundary(value, borrowed_types)
        }
        _ => false,
    }
}

/// Whether a field carrying a full `#[serde(skip)]` can still be written through some other FFI
/// entry point, despite the type's only generic constructor (`_from_json`) never reaching it.
///
/// The one such entry point alef currently generates is a
/// `[[crates.trait_bridges]] bind_via = "options_field"` setter (see
/// `gen_bridge_field::gen_options_set_bridge`, wired up below via
/// `TraitBridgeConfig::resolved_options_field`): it writes `options.<field>` directly, bypassing
/// serde entirely. A bridge only counts when both its configured `options_type` AND its
/// resolved field name (`options_field`, falling back to `param_name` when the two differ --
/// see `TraitBridgeConfig::resolved_options_field`) match this exact `(type, field)` pair; a
/// bridge aimed at a different options type, or a different field on the same type, proves
/// nothing about reachability here.
fn serde_skip_field_reachable_via_options_bridge(
    typ_name: &str,
    field_name: &str,
    trait_bridges: &[TraitBridgeConfig],
) -> bool {
    trait_bridges.iter().any(|bridge| {
        bridge.bind_via == BridgeBinding::OptionsField
            && bridge.options_type.as_deref() == Some(typ_name)
            && bridge.resolved_options_field() == Some(field_name)
    })
}

/// A field's FFI getter must not be emitted when the field is structurally guaranteed to always
/// read back the same Rust-side default regardless of what a caller supplies: a full
/// `#[serde(skip)]` on a field of a non-opaque, serde-derived type is invisible to
/// `Deserialize`, and `_from_json` -- gated on exactly `!typ.is_opaque && typ.has_serde`
/// elsewhere in this file -- is the ONLY generic FFI constructor such a type gets. Emitting a
/// getter there documents an "owned handle the caller must free" contract
/// (`field_accessor_ownership_lines`) that no caller-supplied JSON payload can ever satisfy.
///
/// The one known escape hatch is a field reachable through an `options_field` trait-bridge
/// setter (`{prefix}_options_set_{field}`), which writes the field directly and bypasses serde
/// -- see `serde_skip_field_reachable_via_options_bridge`. Opaque types are excluded from this
/// check entirely: their constructors are arbitrary Rust methods alef does not model from IR
/// alone, so it cannot prove such a field is unreachable there the way it can for a type whose
/// only construction path IS the generic `_from_json` this backend itself emits.
fn getter_is_reachable(typ: &TypeDef, field: &FieldDef, trait_bridges: &[TraitBridgeConfig]) -> bool {
    if !field.serde_skip || typ.is_opaque || !typ.has_serde {
        return true;
    }
    serde_skip_field_reachable_via_options_bridge(&typ.name, &field.name, trait_bridges)
}
