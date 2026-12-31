//! Which `&mut` DTO parameters fail NAPI generation: only those on items the backend emits.

use crate::adapters::AdapterBodies;
use crate::codegen::mut_writeback::{
    is_mut_dto_param, is_unwritable_mut_dto_param, reject_mut_dto_methods, reject_mut_dto_params,
};
use crate::core::ir::{FunctionDef, TypeDef};
use ahash::AHashSet;

pub(super) fn reject_methods(
    typ: &TypeDef,
    opaque_types: &AHashSet<String>,
    adapter_bodies: &AdapterBodies,
    capsule_type_names: &AHashSet<String>,
) -> anyhow::Result<()> {
    let mut bound = typ.clone();
    bound.methods.retain(|method| {
        method.is_static
            || !super::types::opaque_instance_method_is_dropped(
                method,
                &typ.name,
                adapter_bodies,
                capsule_type_names,
                opaque_types,
            )
    });
    reject_mut_dto_methods(&bound, opaque_types, adapter_bodies, is_mut_dto_param)
}

pub(super) fn reject_function(func: &FunctionDef, opaque_types: &AHashSet<String>) -> anyhow::Result<()> {
    reject_mut_dto_params(
        &func.name,
        &func.params,
        opaque_types,
        is_unwritable_mut_dto_param,
        "list it in the backend's `exclude_functions`",
    )
}
