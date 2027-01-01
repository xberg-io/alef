//! Which `&mut` DTO parameters fail PyO3 generation. An item whose generated body does not call the
//! core function with them built before, so it is left alone.

use crate::adapters::AdapterBodies;
use crate::codegen::generators::{opaque_method_can_delegate, takes_serde_path};
use crate::codegen::mut_writeback::{
    loses_function_writes, loses_method_writes, reject_mut_dto_methods, reject_mut_dto_params,
};
use crate::core::ir::{FunctionDef, TypeDef, TypeRef};
use ahash::AHashSet;

pub(super) fn reject_methods(
    typ: &TypeDef,
    opaque_types: &AHashSet<String>,
    adapter_bodies: &AdapterBodies,
    mutex_types: &AHashSet<String>,
    returns_capsule: impl Fn(&str) -> bool,
) -> anyhow::Result<()> {
    let mut bound = typ.clone();
    bound.methods.retain(|method| {
        // An async instance method that cannot delegate raises `PyNotImplementedError` instead.
        let stubbed = !method.is_static && method.is_async && !opaque_method_can_delegate(method, typ, mutex_types);
        // A capsule return replaces the whole body.
        let replaced = match &method.return_type {
            TypeRef::Named(name) => returns_capsule(name),
            TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Named(name) if returns_capsule(name)),
            _ => false,
        };
        !stubbed && !replaced
    });
    reject_mut_dto_methods(&bound, opaque_types, adapter_bodies, loses_method_writes)
}

pub(super) fn reject_function(
    func: &FunctionDef,
    opaque_types: &AHashSet<String>,
    adapter_bodies: &AdapterBodies,
    has_serde: bool,
) -> anyhow::Result<()> {
    // A function that cannot delegate emits its adapter body, or raises `PyNotImplementedError` when
    // it is async and has no serde path.
    let delegates = crate::codegen::generators::can_auto_delegate_function_with_named_let_bindings(func, opaque_types);
    let replaced =
        adapter_bodies.contains_key(&func.name) || (func.is_async && !takes_serde_path(func, opaque_types, has_serde));
    if !delegates && replaced {
        return Ok(());
    }
    reject_mut_dto_params(
        &func.name,
        &func.params,
        opaque_types,
        loses_function_writes,
        "list it in the backend's `exclude_functions`",
    )
}
