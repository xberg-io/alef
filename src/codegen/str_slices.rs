//! A binding receives `Vec<String>` for a core `&[String]` or `&[&str]` parameter. Every call-argument
//! builder lends it through [`str_slice_argument`], so no builder depends on a separate binding.

use crate::core::ir::{ParamDef, TypeRef};

/// Whether `param` is a core `&[String]` or `&[&str]`, optionally wrapped in `Option`.
pub(crate) fn is_str_slice(param: &ParamDef) -> bool {
    param.is_ref
        && !param.is_mut
        && !param.sanitized
        && param.newtype_wrapper.is_none()
        && matches!(&param.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String))
}

/// The core argument lent from the owned vector (or `Option` of one) named by `name`, or `None` when
/// `param` is not a string slice. The expression holds its own temporaries, so it must sit inside the
/// statement or `async` block that makes the call.
pub(crate) fn str_slice_argument(param: &ParamDef, name: &str) -> Option<String> {
    if !is_str_slice(param) {
        return None;
    }
    let refs = "iter().map(String::as_str).collect::<Vec<_>>()";
    Some(match (param.optional, param.vec_inner_is_ref) {
        (false, false) => format!("&{name}"),
        (false, true) => format!("&{name}.{refs}"),
        (true, false) => format!("{name}.as_deref()"),
        (true, true) => format!("{name}.as_ref().map(|v| v.{refs}).as_deref()"),
    })
}
