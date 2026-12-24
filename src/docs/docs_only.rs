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

/// The surface of the Rust page: the binding surface plus the methods only Rust callers get, minus
/// the hidden fields whose reason `exclude.fields` replaced.
pub(super) fn rust_view(api: &ApiSurface) -> Cow<'_, ApiSurface> {
    let docs_only = &api.docs_only;
    if docs_only.rust_methods.is_empty() && docs_only.hidden_fields.is_empty() {
        return Cow::Borrowed(api);
    }
    let mut full = api.clone();
    for ty in &mut full.types {
        let path = source_path(&ty.rust_path, &ty.original_rust_path);
        for method in docs_only.rust_methods.get(path).into_iter().flatten() {
            if !ty.methods.iter().any(|known| known.name == method.name) {
                ty.methods.push(method.clone());
            }
        }
        for field in &mut ty.fields {
            if docs_only.hidden_fields.contains(&format!("{path}.{}", field.name)) {
                field.binding_exclusion_reason = Some("doc(hidden)".to_string());
            }
        }
    }
    for en in &mut full.enums {
        let path = source_path(&en.rust_path, &en.original_rust_path);
        for variant in &mut en.variants {
            for field in &mut variant.fields {
                let key = format!("{path}::{}.{}", variant.name, field.name);
                if docs_only.hidden_fields.contains(&key) {
                    field.binding_exclusion_reason = Some("doc(hidden)".to_string());
                }
            }
        }
    }
    Cow::Owned(full)
}

/// The path extraction gave an item, which `docs_only` is keyed by.
fn source_path<'a>(rust_path: &'a str, original_rust_path: &'a str) -> &'a str {
    if original_rust_path.is_empty() {
        rust_path
    } else {
        original_rust_path
    }
}
