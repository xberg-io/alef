//! Which free functions the extendr binding exchanges as JSON text. The binding generator emits
//! from this answer, and the R e2e generator reads it to know whether a result arrives as JSON.

use crate::codegen::conversions::helpers::map_holds_named;
use ahash::AHashSet;

use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{EnumDef, FunctionDef, ParamDef, TypeDef, TypeRef};

/// Whether `param` is a map of named values, which a bridged function takes as JSON text.
pub(super) fn is_json_map(param: &ParamDef) -> bool {
    map_holds_named(&param.ty) && !param.sanitized && param.newtype_wrapper.is_none()
}

/// Opaque types a trait bridge hands around as a handle, which extendr cannot hold in a `Vec`.
pub(super) fn arc_incompatible_opaque_types(types: &[TypeDef], bridges: &[TraitBridgeConfig]) -> AHashSet<String> {
    types
        .iter()
        .filter(|t| {
            t.is_opaque
                && crate::codegen::generators::trait_bridge::is_bridge_handle_type_ref(
                    &TypeRef::Named(t.name.clone()),
                    bridges,
                )
        })
        .map(|t| t.name.clone())
        .collect()
}

pub(crate) struct JsonBridging<'a> {
    types: &'a [TypeDef],
    enum_names: AHashSet<String>,
    opaque_types: AHashSet<String>,
    arc_incompatible_opaque: AHashSet<String>,
    incompatible_types: AHashSet<String>,
}

impl<'a> JsonBridging<'a> {
    pub(crate) fn new(types: &'a [TypeDef], enums: &[EnumDef], bridges: &[TraitBridgeConfig]) -> Self {
        let mut bridging = Self {
            types,
            enum_names: enums.iter().map(|e| e.name.clone()).collect(),
            opaque_types: types.iter().filter(|t| t.is_opaque).map(|t| t.name.clone()).collect(),
            arc_incompatible_opaque: arc_incompatible_opaque_types(types, bridges),
            incompatible_types: AHashSet::new(),
        };
        bridging.incompatible_types = types
            .iter()
            .filter(|t| !t.is_opaque && !t.is_trait)
            .filter(|t| t.fields.iter().any(|f| bridging.native_incompatible(&f.ty)))
            .map(|t| t.name.clone())
            .collect();
        bridging
    }

    /// The structs with a field extendr cannot convert.
    pub(super) fn incompatible_types(&self) -> &AHashSet<String> {
        &self.incompatible_types
    }

    /// Whether extendr has no conversion for a value of this shape: a list of structs or lists.
    pub(super) fn native_incompatible(&self, ty: &TypeRef) -> bool {
        let list = match ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            other => other,
        };
        let TypeRef::Vec(element) = list else {
            return false;
        };
        match element.as_ref() {
            TypeRef::Named(n) => {
                !self.opaque_types.contains(n.as_str()) && !self.arc_incompatible_opaque.contains(n.as_str())
            }
            TypeRef::Vec(_) => true,
            _ => false,
        }
    }

    /// Whether the binding wraps `function` so that it exchanges JSON text.
    pub(crate) fn function_needs_json(&self, function: &FunctionDef) -> bool {
        let by_ref = super::ExtendrBackend::binding_config("", &[]).named_non_opaque_params_by_ref;
        super::bridges::return_type_needs_json(
            &function.return_type,
            &self.incompatible_types,
            &self.enum_names,
            &self.opaque_types,
        ) || function.params.iter().any(|p| self.param_needs_json(&p.ty, by_ref))
    }

    fn param_needs_json(&self, ty: &TypeRef, named_non_opaque_params_by_ref: bool) -> bool {
        let is_struct = |n: &str| {
            !self.opaque_types.contains(n)
                && !self.enum_names.contains(n)
                && !self.incompatible_types.contains(n)
                && self.types.iter().any(|t| !t.is_opaque && !t.is_trait && t.name == *n)
        };
        // extendr converts no map of structs, so it arrives as JSON text. ~keep
        let map = match ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            other => other,
        };
        self.native_incompatible(ty)
            || map_holds_named(map)
            || match ty {
                TypeRef::Named(n) => {
                    self.incompatible_types.contains(n.as_str())
                        || self.enum_names.contains(n.as_str())
                        || (!named_non_opaque_params_by_ref && is_struct(n))
                }
                TypeRef::Optional(inner) => matches!(
                    inner.as_ref(),
                    TypeRef::Named(n) if self.enum_names.contains(n.as_str()) || is_struct(n)
                ),
                _ => false,
            }
    }
}
