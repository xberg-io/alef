//! Policy for `&mut T` parameters that a generated binding must hand back to its caller.
//!
//! A core function shaped like `fn tag_record(record: &mut Record)` cannot be bound as an
//! owned by-value parameter returning void: every backend converts the host DTO into an owned
//! `_core` intermediate, mutates that, and drops it. The caller's value is untouched and there
//! is no diagnostic — the call silently does nothing.
//!
//! Every backend that lowers such a parameter must consult this module so the eight host
//! languages agree on one answer instead of each inventing its own.
//!
//! The supported shape is **exactly one required `&mut T` DTO parameter on a unit-returning free
//! function** in the Python, Node, PHP, Dart, Swift, Go, Java and Kotlin bindings. The binding then
//! returns the updated `T`. The C ABI takes a handle, so its caller sees writes to a single value
//! directly. Every other `&mut` DTO shape, including every method, fails generation
//! ([`reject::Binding::reject_dropped_writes`]) rather than being emitted lossily, as does every
//! `&mut` list, map, string, path or JSON value ([`is_mut_copied_param`]).

use crate::adapters::AdapterBodies;
use crate::core::ir::{ParamDef, TypeDef, TypeRef};
use ahash::AHashSet;

/// Whether `param` is a `&mut T` parameter whose `T` is a non-opaque (serde DTO) named type.
///
/// Opaque named types are excluded: the host holds a live handle for those, so a backend that
/// mutates through the handle is already correct and must not be rewritten. ~keep
pub fn is_writeback_param(param: &ParamDef, opaque_types: &AHashSet<String>) -> bool {
    if !param.is_ref || !param.is_mut || param.optional {
        return false;
    }
    match &param.ty {
        TypeRef::Named(name) => !opaque_types.contains(name.as_str()),
        _ => false,
    }
}

/// Every `&mut T` DTO parameter in `params`, in declaration order.
pub fn writeback_params<'a>(params: &'a [ParamDef], opaque_types: &AHashSet<String>) -> Vec<&'a ParamDef> {
    params.iter().filter(|p| is_writeback_param(p, opaque_types)).collect()
}

/// The single `&mut T` DTO parameter a binding must write back, when the signature is supported.
///
/// Returns `None` both when there is no such parameter and when the shape is one
/// [`reject_unsupported_writeback`] rejects, so callers that forget to call the rejection
/// helper degrade to "no rewrite" rather than to a half-applied rewrite.
pub fn writeback_param<'a>(
    params: &'a [ParamDef],
    return_type: &TypeRef,
    opaque_types: &AHashSet<String>,
) -> Option<&'a ParamDef> {
    if !matches!(return_type, TypeRef::Unit) {
        return None;
    }
    let found = writeback_params(params, opaque_types);
    match found.as_slice() {
        [only] => Some(only),
        _ => None,
    }
}

/// The named DTO type a binding must return for `param`, e.g. `Record` for `record: &mut Record`.
pub fn writeback_type_name(param: &ParamDef) -> Option<&str> {
    match &param.ty {
        TypeRef::Named(name) => Some(name.as_str()),
        _ => None,
    }
}

/// The return type a binding must declare in place of `return_type`, when a write-back applies.
pub fn effective_return_type(
    params: &[ParamDef],
    return_type: &TypeRef,
    opaque_types: &AHashSet<String>,
) -> Option<TypeRef> {
    writeback_param(params, return_type, opaque_types).map(|p| p.ty.clone())
}

/// Reject `&mut T` DTO shapes no host language in the matrix can express.
///
/// Three shapes are rejected, all of which would otherwise emit a binding that accepts the
/// argument and silently discards the mutation:
///
/// - an optional `&mut T` DTO parameter — no backend returns it;
/// - more than one `&mut T` DTO parameter — the binding has only one return slot;
/// - a `&mut T` DTO parameter on a function that already returns a value — same reason.
///
/// `function_name` is the core Rust function or method name, so the diagnostic points the
/// consumer at the signature to change.
pub fn reject_unsupported_writeback(
    function_name: &str,
    params: &[ParamDef],
    return_type: &TypeRef,
    opaque_types: &AHashSet<String>,
) -> anyhow::Result<()> {
    let optional = params.iter().find(|p| {
        p.optional
            && p.is_ref
            && p.is_mut
            && matches!(&p.ty, TypeRef::Named(name) if !opaque_types.contains(name.as_str()))
    });
    if let Some(param) = optional {
        anyhow::bail!(
            "`{function_name}` takes an optional `&mut` parameter (`{}`), whose changes no binding hands back. \
             Change the core signature to take it by value and return it, or to require the `&mut` parameter.",
            param.name,
        );
    }
    let found = writeback_params(params, opaque_types);
    if found.is_empty() {
        return Ok(());
    }
    let names: Vec<&str> = found.iter().map(|p| p.name.as_str()).collect();
    if found.len() > 1 {
        anyhow::bail!(
            "`{function_name}` takes {} `&mut` parameters ({}); a binding has one return slot, so at \
             most one is supported. Change the core signature to take one `&mut` parameter, or to take \
             the values by move and return them.",
            found.len(),
            names.join(", "),
        );
    }
    if !matches!(return_type, TypeRef::Unit) {
        anyhow::bail!(
            "`{function_name}` takes a `&mut` parameter (`{}`) and also returns a value; the single \
             return slot already carries the updated `&mut` value. Change the core signature to return \
             the updated value itself, or to fold both results into one returned type.",
            names[0],
        );
    }
    Ok(())
}

/// Whether `param` borrows a DTO, or a list of DTOs, mutably.
pub fn is_mut_dto_param(param: &ParamDef, opaque_types: &AHashSet<String>) -> bool {
    let element = match &param.ty {
        TypeRef::Vec(inner) => inner.as_ref(),
        other => other,
    };
    param.is_ref && param.is_mut && matches!(element, TypeRef::Named(name) if !opaque_types.contains(name.as_str()))
}

/// Whether `param` is a `&mut` DTO shape that cannot be written back: a list, or an optional.
pub fn is_unwritable_mut_dto_param(param: &ParamDef, opaque_types: &AHashSet<String>) -> bool {
    is_mut_dto_param(param, opaque_types) && !is_writeback_param(param, opaque_types)
}

/// Whether `param` borrows mutably a value every binding copies in from the host (a list, map, string,
/// path or JSON value), so the core's writes stay in the copy.
pub fn is_mut_copied_param(param: &ParamDef) -> bool {
    let value = match &param.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    param.is_ref
        && param.is_mut
        && matches!(
            value,
            TypeRef::Vec(_) | TypeRef::Map(_, _) | TypeRef::String | TypeRef::Path | TypeRef::Json
        )
}

/// Whether a method loses the core's writes to `param`: no method writes anything back.
pub fn loses_method_writes(param: &ParamDef, opaque_types: &AHashSet<String>) -> bool {
    is_mut_dto_param(param, opaque_types) || is_mut_copied_param(param)
}

/// Whether a function loses the core's writes to `param` in a binding that returns one `&mut` DTO.
pub fn loses_function_writes(param: &ParamDef, opaque_types: &AHashSet<String>) -> bool {
    is_unwritable_mut_dto_param(param, opaque_types) || is_mut_copied_param(param)
}

/// Fail for the first of `params` that `rejects` matches, naming it and `item`.
pub fn reject_mut_dto_params(
    item: &str,
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    rejects: fn(&ParamDef, &AHashSet<String>) -> bool,
    alternative: &str,
) -> anyhow::Result<()> {
    if let Some(param) = params.iter().find(|p| rejects(p, opaque_types)) {
        anyhow::bail!(
            "`{item}` takes a `&mut` parameter (`{}`) that this binding cannot write back. Change the core \
             signature to take the value by move and return it, or {alternative}.",
            param.name,
        );
    }
    Ok(())
}

/// [`reject_mut_dto_params`] for every method of `typ` that the backend generates a call for.
pub fn reject_mut_dto_methods(
    typ: &TypeDef,
    opaque_types: &AHashSet<String>,
    adapter_bodies: &AdapterBodies,
    rejects: fn(&ParamDef, &AHashSet<String>) -> bool,
) -> anyhow::Result<()> {
    for method in typ.methods.iter().filter(|m| !m.binding_excluded && !m.sanitized) {
        let item = format!("{}.{}", typ.name, method.name);
        if !adapter_bodies.contains_key(&item) {
            reject_mut_dto_params(
                &item,
                &method.params,
                opaque_types,
                rejects,
                "give the method an adapter",
            )?;
        }
    }
    Ok(())
}

pub mod reject;

#[cfg(test)]
mod backend_tests;
#[cfg(test)]
mod tests;
