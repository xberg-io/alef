//! A binding receives `Vec<String>` for a core `&[String]` or `&[&str]` parameter. Every call-argument
//! builder lends it through [`str_slice_argument`], so no builder depends on a separate binding.

use crate::core::ir::{ParamDef, TypeRef};

/// Whether `param` is a core `&[String]`, `&[&str]` or `&[char]`, optionally wrapped in `Option`.
pub(crate) fn is_str_slice(param: &ParamDef) -> bool {
    param.is_ref
        && !param.is_mut
        && !param.sanitized
        && param.newtype_wrapper.is_none()
        && matches!(&param.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String | TypeRef::Char))
}

/// Whether `param` is a `&Struct` or `&[Struct]` (optionally in `Option`) that a binding can lend from
/// an owned conversion of its own value. A `'static` borrow cannot be lent.
pub(crate) fn is_borrowed_dto(param: &ParamDef, opaque_types: &ahash::AHashSet<String>) -> bool {
    let named = match &param.ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name),
            _ => None,
        },
        _ => None,
    };
    let is_static = param
        .original_type
        .as_deref()
        .is_some_and(|source| source.contains("'static"));
    param.is_ref
        && !param.is_mut
        && !param.sanitized
        && param.newtype_wrapper.is_none()
        && !is_static
        && named.is_some_and(|name| !opaque_types.contains(name.as_str()))
}

/// Whether every parameter converts to its core argument for a builder that lends with
/// [`str_slice_argument`] and [`borrowed_dto_argument`], which the shared predicates reject.
pub(crate) fn params_lend_by_borrow(params: &[ParamDef], opaque_types: &ahash::AHashSet<String>) -> bool {
    params.iter().all(|param| {
        !param.sanitized
            && crate::codegen::shared::is_delegatable_param(&param.ty, opaque_types)
            && (!crate::codegen::shared::is_named_ref_param_pub(param, opaque_types)
                || is_borrowed_dto(param, opaque_types)
                || is_str_slice(param))
    })
}

/// [`crate::codegen::shared::can_auto_delegate`] for a builder that lends by borrow.
pub(crate) fn can_delegate_lending(
    method: &crate::core::ir::MethodDef,
    opaque_types: &ahash::AHashSet<String>,
) -> bool {
    let needs_mut =
        matches!(method.receiver, Some(crate::core::ir::ReceiverKind::RefMut)) && method.trait_source.is_none();
    crate::codegen::shared::can_auto_delegate(method, opaque_types)
        || (!needs_mut
            && !method.sanitized
            && params_lend_by_borrow(&method.params, opaque_types)
            && crate::codegen::shared::is_delegatable_return(&method.return_type))
}

/// `call_args` with each `{name}_core` of an optional `&Struct` borrowed from an owned `Option`. For a
/// generator that binds the value owned, so that an async closure or future still owns it.
pub(crate) fn lend_optional_bindings(
    call_args: String,
    params: &[ParamDef],
    opaque_types: &ahash::AHashSet<String>,
) -> String {
    params
        .iter()
        .filter(|p| p.optional && matches!(p.ty, TypeRef::Named(_)) && is_borrowed_dto(p, opaque_types))
        .fold(call_args, |args, p| {
            let bound = format!("{}_core", p.name);
            args.split(", ")
                .map(|arg| {
                    if arg == bound {
                        format!("{bound}.as_ref()")
                    } else {
                        arg.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
}

/// [`lend_optional_bindings`] for an async method: the let bindings are generated from the returned
/// parameters, which bind each optional `&Struct` owned so that the future can take it.
pub(crate) fn owned_optional_bindings(params: &[ParamDef], opaque_types: &ahash::AHashSet<String>) -> Vec<ParamDef> {
    params
        .iter()
        .map(|p| {
            let mut owned = p.clone();
            if p.optional && matches!(p.ty, TypeRef::Named(_)) && is_borrowed_dto(p, opaque_types) {
                owned.is_ref = false;
            }
            owned
        })
        .collect()
}

/// The argument for an [`is_borrowed_dto`] parameter held as the binding's own type under `name`, or
/// `None` for any other parameter. As with [`str_slice_argument`], the temporaries live in the statement
/// that makes the call.
pub(crate) fn borrowed_dto_argument(
    param: &ParamDef,
    name: &str,
    opaque_types: &ahash::AHashSet<String>,
) -> Option<String> {
    if !is_borrowed_dto(param, opaque_types) {
        return None;
    }
    let converted = "cloned().map(Into::into).collect::<Vec<_>>()";
    Some(match (&param.ty, param.optional) {
        (TypeRef::Vec(_), false) => format!("&{name}.iter().{converted}"),
        (TypeRef::Vec(_), true) => format!("{name}.as_ref().map(|v| v.iter().{converted}).as_deref()"),
        (_, false) => format!("&{name}.clone().into()"),
        (_, true) => format!("{name}.clone().map(Into::into).as_ref()"),
    })
}

/// The core argument lent from the owned vector (or `Option` of one) named by `name`, or `None` when
/// `param` is not a string slice. The expression holds its own temporaries, so it must sit inside the
/// statement or `async` block that makes the call.
pub(crate) fn str_slice_argument(param: &ParamDef, name: &str) -> Option<String> {
    if !is_str_slice(param) {
        return None;
    }
    let is_char = matches!(&param.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Char));
    // A binding passes each `char` as a string; take its first character, as the field conversions do. ~keep
    let refs = if is_char {
        "iter().map(|s| s.chars().next().unwrap_or('*')).collect::<Vec<_>>()"
    } else {
        "iter().map(String::as_str).collect::<Vec<_>>()"
    };
    Some(match (param.optional, param.vec_inner_is_ref || is_char) {
        (false, false) => format!("&{name}"),
        (false, true) => format!("&{name}.{refs}"),
        (true, false) => format!("{name}.as_deref()"),
        (true, true) => format!("{name}.as_ref().map(|v| v.{refs}).as_deref()"),
    })
}
