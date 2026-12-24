//! Applies [`crate::core::ir::DocsOnly`] to a copy of the surface the reference pages render.

use crate::core::ir::ApiSurface;
use std::borrow::Cow;

/// Gives the items of `#[doc(hidden)]` modules the reason every page already filters on.
pub(super) fn mark_hidden_modules(api: &ApiSurface) -> Cow<'_, ApiSurface> {
    let hidden = &api.docs_only.hidden_names;
    if hidden.is_empty() {
        return Cow::Borrowed(api);
    }
    let mut marked = api.clone();
    let reason = || Some("doc(hidden)".to_string());
    for ty in marked.types.iter_mut().filter(|ty| hidden.contains(&ty.name)) {
        ty.binding_exclusion_reason = reason();
    }
    for en in marked.enums.iter_mut().filter(|en| hidden.contains(&en.name)) {
        en.binding_exclusion_reason = reason();
    }
    for error in marked.errors.iter_mut().filter(|error| hidden.contains(&error.name)) {
        error.binding_exclusion_reason = reason();
    }
    for func in marked.functions.iter_mut().filter(|func| hidden.contains(&func.name)) {
        func.binding_exclusion_reason = reason();
    }
    Cow::Owned(marked)
}

/// The surface of the Rust page: the binding surface plus the methods only Rust callers get.
pub(super) fn with_rust_methods(api: &ApiSurface) -> Cow<'_, ApiSurface> {
    if api.docs_only.rust_methods.is_empty() {
        return Cow::Borrowed(api);
    }
    let mut full = api.clone();
    for ty in &mut full.types {
        for method in api.docs_only.rust_methods.get(&ty.name).into_iter().flatten() {
            if !ty.methods.iter().any(|known| known.name == method.name) {
                ty.methods.push(method.clone());
            }
        }
    }
    Cow::Owned(full)
}
