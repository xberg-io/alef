//! Which dataclasses the library hands back, and which of their fields may declare that.
//!
//! One `@dataclass` serves both directions. A required Rust field with no literal default (a
//! struct, a data enum, an unreadable `impl Default`) used to be written `T | None = None`, so
//! that a caller could leave it out. On a value the library returns the field always holds a `T`,
//! so there the default stays `None` at run time but the annotation says `T`. A dataclass that is
//! only ever an argument keeps `T | None`, and callers may go on passing `None` to it.

use crate::codegen::shared::binding_fields;
use crate::core::config::AdapterConfig;
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

use super::collect_named_types;

/// Names of the types that can reach host code from the library: results of functions, methods
/// and streams, arguments of host callbacks, and everything their fields hold.
pub(super) fn returned_type_names(api: &ApiSurface, adapters: &[AdapterConfig]) -> AHashSet<String> {
    let mut names = AHashSet::new();
    for function in &api.functions {
        collect_named_types(&function.return_type, &mut names);
    }
    for typ in &api.types {
        if typ.is_return_type {
            names.insert(typ.name.clone());
        }
        for method in &typ.methods {
            collect_named_types(&method.return_type, &mut names);
            if typ.is_trait {
                for param in &method.params {
                    collect_named_types(&param.ty, &mut names);
                }
            }
        }
    }
    for adapter in adapters {
        names.extend(adapter.item_type.iter().chain(&adapter.returns).cloned());
    }

    let mut pending: Vec<String> = names.iter().cloned().collect();
    while let Some(name) = pending.pop() {
        for typ in api.types.iter().filter(|typ| typ.name == name) {
            let mut nested = AHashSet::new();
            for field in binding_fields(&typ.fields) {
                collect_named_types(&field.ty, &mut nested);
            }
            for inner in nested {
                if names.insert(inner.clone()) {
                    pending.push(inner);
                }
            }
        }
    }
    names
}

/// True when the native attribute behind `field` never reads as `None`.
///
/// A `Duration` of a `Default` type is the exception: the binding struct stores it as an
/// `Option`, and the `.pyi` stub declares the getter `int | None`.
pub(super) fn native_value_is_required(typ: &TypeDef, field: &FieldDef) -> bool {
    let optional_duration = typ.has_default && matches!(field.ty, TypeRef::Duration);
    !field.optional && !matches!(field.ty, TypeRef::Optional(_)) && !optional_duration
}
