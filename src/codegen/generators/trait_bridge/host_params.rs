//! How an `Option<primitive>` or `Duration` trait-method parameter reaches a host behind the C
//! vtable (#1277).

use std::borrow::Cow;

use crate::core::ir::{ApiSurface, TypeDef, TypeRef};

/// Extraction records `Option<u32>` as `ty = u32, optional = true`. The C vtable and the hosts that
/// implement it read `ty` alone, so spell the optional scalars as `TypeRef::Optional`: the value
/// then crosses the ABI as nullable JSON, like every other optional parameter.
pub(crate) fn optional_scalar_trait_type(typ: &TypeDef) -> Cow<'_, TypeDef> {
    if !typ.is_trait || !has_optional_scalar(typ) {
        return Cow::Borrowed(typ);
    }
    let mut typ = typ.clone();
    let params = typ.methods.iter_mut().flat_map(|method| method.params.iter_mut());
    for param in params.filter(|param| param.optional && is_scalar(&param.ty)) {
        param.ty = TypeRef::Optional(Box::new(param.ty.clone()));
        param.optional = false;
    }
    Cow::Owned(typ)
}

/// [`optional_scalar_trait_type`] over every trait of a surface.
pub(crate) fn optional_scalar_trait_params(api: &ApiSurface) -> Cow<'_, ApiSurface> {
    if !api.types.iter().any(|typ| typ.is_trait && has_optional_scalar(typ)) {
        return Cow::Borrowed(api);
    }
    let mut api = api.clone();
    for typ in &mut api.types {
        if let Cow::Owned(normalized) = optional_scalar_trait_type(typ) {
            *typ = normalized;
        }
    }
    Cow::Owned(api)
}

fn has_optional_scalar(typ: &TypeDef) -> bool {
    typ.methods
        .iter()
        .flat_map(|method| &method.params)
        .any(|param| param.optional && is_scalar(&param.ty))
}

fn is_scalar(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Primitive(_) | TypeRef::Duration)
}
