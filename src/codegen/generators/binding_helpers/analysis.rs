use crate::core::ir::{ApiSurface, FunctionDef, ParamDef, TypeRef};
use ahash::AHashSet;

/// Free-function analogue of [`crate::codegen::shared::can_auto_delegate_with_named_let_bindings`].
///
/// [`crate::codegen::shared::can_auto_delegate_function`] additionally rejects every non-opaque
/// `&Named`, `&[Named]` and `&[&str]` param, because most backends' call-arg builders only know
/// how to `.into()` an *owned* value. That restriction does not apply to a generator whose
/// delegation body pairs [`super::gen_named_let_bindings_no_promote`] (or
/// [`super::gen_named_let_bindings_pub`]) with [`super::gen_call_args_with_let_bindings`]: those
/// two emit an owned `{name}_core` binding and pass `&{name}_core`, which is exactly the borrow
/// the core signature wants. Without this relaxation such functions fall through to the backend's
/// unimplemented body, which for a non-fallible return emits `compile_error!` into the consumer's
/// default build path. Only generators wiring up that let-binding pair may use this. ~keep
pub fn can_auto_delegate_function_with_named_let_bindings(func: &FunctionDef, opaque_types: &AHashSet<String>) -> bool {
    !func.sanitized
        && func
            .params
            .iter()
            .all(|p| !p.sanitized && crate::codegen::shared::is_delegatable_param(&p.ty, opaque_types))
        && crate::codegen::shared::is_delegatable_return(&func.return_type)
}

/// Check if params contain any non-opaque Named types that need let bindings.
/// This includes direct Named types, `Vec<Named>` types, `Vec<String>` params
/// with is_ref=true (whose call argument the let-binding builders lend),
/// and sanitized `Vec<String>` params (which are JSON-deserialized to tuples).
pub fn has_named_params(params: &[ParamDef], opaque_types: &AHashSet<String>) -> bool {
    params.iter().any(|p| match &p.ty {
        TypeRef::Named(name) if !opaque_types.contains(name.as_str()) => true,
        TypeRef::Vec(inner) => {
            matches!(inner.as_ref(), TypeRef::Named(name) if !opaque_types.contains(name.as_str()))
                || (matches!(inner.as_ref(), TypeRef::String | TypeRef::Char) && p.is_ref)
                || (matches!(inner.as_ref(), TypeRef::String) && p.sanitized && p.original_type.is_some())
        }
        _ => false,
    })
}

/// Check if a param type is safe for non-opaque delegation (no complex conversions needed).
/// Vec and Map params can cause type mismatches (e.g. `Vec<String>` vs `&[&str]`).
///
/// `Json` is delegatable: the binding takes a JSON string and `gen_call_args` emits
/// `serde_json::from_str(...)` to bridge it into the core `serde_json::Value` parameter.
/// This lets fluent-builder methods like `with_extension(self, key: String, value: Value) -> Self`
/// be auto-generated instead of being rejected as non-delegatable.
pub fn is_simple_non_opaque_param(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_)
        | TypeRef::String
        | TypeRef::Char
        | TypeRef::Bytes
        | TypeRef::Path
        | TypeRef::Unit
        | TypeRef::Duration
        | TypeRef::Json => true,
        TypeRef::Optional(inner) => is_simple_non_opaque_param(inner),
        _ => false,
    }
}

/// [`is_simple_non_opaque_param`], or a list of strings, which `gen_call_args` passes or lends as is.
pub fn is_simple_non_opaque_binding_param(param: &ParamDef) -> bool {
    let ty = match &param.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    is_simple_non_opaque_param(&param.ty)
        || (!param.is_mut && matches!(ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String)))
}

/// [`is_simple_non_opaque_binding_param`], or a list or map whose elements cross a PyO3, Magnus or
/// PHP binding as they are or through `Into`. A list of structs or enums is converted by a
/// `let` binding the caller emits; see [`is_named_list`].
pub(crate) fn is_container_binding_param(param: &ParamDef, opaque_types: &AHashSet<String>) -> bool {
    if is_simple_non_opaque_binding_param(param) {
        return true;
    }
    // A struct or enum is converted by a `let` binding, a list element by element. ~keep
    if !param.is_mut && param.newtype_wrapper.is_none() {
        match unwrapped(&param.ty) {
            TypeRef::Named(name) => return !opaque_types.contains(name.as_str()),
            TypeRef::Vec(inner)
                if matches!(
                    inner.as_ref(),
                    TypeRef::Vec(_) | TypeRef::Char | TypeRef::Path | TypeRef::Duration | TypeRef::Json
                ) =>
            {
                return true;
            }
            TypeRef::Char => return true,
            _ => {}
        }
    }
    let element = |ty: &TypeRef| match ty {
        TypeRef::Primitive(_) | TypeRef::String => true,
        TypeRef::Named(name) => !opaque_types.contains(name.as_str()),
        _ => false,
    };
    if param.is_mut || param.newtype_wrapper.is_some() {
        return false;
    }
    match unwrapped(&param.ty) {
        TypeRef::Vec(inner) => element(inner),
        TypeRef::Map(key, value) => {
            let value = match value.as_ref() {
                TypeRef::Vec(inner) => inner.as_ref(),
                other => other,
            };
            matches!(key.as_ref(), TypeRef::Primitive(_) | TypeRef::String)
                && (element(value) || matches!(value, TypeRef::Json))
        }
        _ => false,
    }
}

/// Whether the parameter is a list of structs or enums.
pub(crate) fn is_named_list(param: &ParamDef) -> bool {
    matches!(unwrapped(&param.ty), TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)))
}

fn unwrapped(ty: &TypeRef) -> &TypeRef {
    match ty {
        TypeRef::Optional(inner) => inner,
        other => other,
    }
}

/// Whether the binding of `api` can name `HashMap`: a field, parameter or return holds a map.
pub(crate) fn api_has_maps(api: &ApiSurface) -> bool {
    let is_map = |ty: &TypeRef| matches!(ty, TypeRef::Map(_, _));
    let callables = api
        .functions
        .iter()
        .map(|function| (&function.params, &function.return_type))
        .chain(
            api.types
                .iter()
                .flat_map(|ty| &ty.methods)
                .map(|method| (&method.params, &method.return_type)),
        );
    api.types
        .iter()
        .any(|ty| ty.fields.iter().any(|field| is_map(&field.ty)))
        || callables
            .into_iter()
            .any(|(params, returns)| is_map(returns) || params.iter().any(|param| is_map(&param.ty)))
}
