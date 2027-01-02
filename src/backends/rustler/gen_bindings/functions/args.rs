use crate::codegen::generators::binding_helpers::{element_argument, map_argument};
use crate::codegen::generators::core_bytes_from_owned;
use crate::core::ir::{CoreWrapper, ParamDef, TypeRef};
use ahash::AHashSet;

/// Build call argument expressions for Rustler opaque method (receiver is `resource`).
pub(super) fn gen_rustler_method_call_args(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
) -> String {
    params
        .iter()
        .map(|p| {
            let argument = method_call_arg(p, opaque_types, default_types);
            crate::codegen::borrow_shapes::rewrap(p, opaque_types, argument)
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn method_call_arg(p: &ParamDef, opaque_types: &AHashSet<String>, default_types: &AHashSet<String>) -> String {
    if p.newtype_wrapper.is_some()
        && let Some(argument) =
            crate::codegen::generators::binding_helpers::apply_param_newtype_argument(&p.name, p, false)
    {
        return argument;
    }
    if let Some(argument) = element_conversion(p) {
        return argument;
    }
    if let Some(argument) = string_slice_argument(p) {
        return argument;
    }
    if let Some(argument) = map_argument(p, &p.name, true) {
        return argument;
    }
    match &p.ty {
        TypeRef::Named(name) if opaque_types.contains(name.as_str()) => opaque_argument(p),
        TypeRef::Named(name) if default_types.contains(name.as_str()) => default_named_arg(p),
        TypeRef::Named(_) => plain_named_arg(p),
        TypeRef::String | TypeRef::Char => string_arg(p),
        TypeRef::Path => {
            if p.is_ref && p.is_mut {
                format!("&mut std::path::PathBuf::from({})", p.name)
            } else if p.is_ref {
                format!("&std::path::PathBuf::from({})", p.name)
            } else {
                format!("std::path::PathBuf::from({})", p.name)
            }
        }
        TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => core_bytes_argument(p),
        TypeRef::Bytes => bytes_arg(p),
        TypeRef::Duration => format!("std::time::Duration::from_millis({})", p.name),
        TypeRef::Json => json_arg(p),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(name) if !opaque_types.contains(name.as_str())) => {
            named_vec_arg(p)
        }
        TypeRef::Vec(_) => {
            if p.is_ref && p.is_mut {
                format!("&mut {}_mut", p.name)
            } else if p.is_ref {
                format!("&{}", p.name)
            } else {
                p.name.to_string()
            }
        }
        TypeRef::Map(_, _) if p.map_is_btree => {
            format!("{}.into_iter().collect::<std::collections::BTreeMap<_, _>>()", p.name)
        }
        _ => p.name.clone(),
    }
}

/// The argument for a character, or a list of characters, paths, durations or JSON values, which the
/// NIF holds as strings and integers.
pub(super) fn element_conversion(p: &ParamDef) -> Option<String> {
    fn converts(ty: &TypeRef, in_list: bool) -> bool {
        match ty {
            TypeRef::Char => true,
            TypeRef::Path | TypeRef::Duration | TypeRef::Json => in_list,
            TypeRef::Optional(inner) => converts(inner, in_list),
            TypeRef::Vec(inner) => converts(inner, true),
            _ => false,
        }
    }
    (converts(&p.ty, false) && string_slice_argument(p).is_none())
        .then(|| element_argument(p, false, Default::default()))
        .flatten()
}

/// [`crate::codegen::str_slices::str_slice_argument`] for the NIF parameter of the same name.
pub(super) fn string_slice_argument(p: &ParamDef) -> Option<String> {
    crate::codegen::str_slices::str_slice_argument(p, &p.name)
}

/// The NIF parameter type of the opaque handle `p` of type `name`.
pub(in crate::backends::rustler) fn handle_type(p: &ParamDef, name: &str) -> String {
    if p.optional || matches!(p.ty, TypeRef::Optional(_)) {
        format!("Option<rustler::ResourceArc<{name}>>")
    } else {
        format!("rustler::ResourceArc<{name}>")
    }
}

/// The core argument borrowing the opaque handle `p`. A handle has no `&mut self` writers, so its
/// read guard can be held for the call. ~keep
pub(in crate::backends::rustler) fn opaque_argument(p: &ParamDef) -> String {
    let name = &p.name;
    if p.optional || matches!(p.ty, TypeRef::Optional(_)) {
        format!("{name}.as_ref().map(|v| v.inner.read().unwrap_or_else(|e| e.into_inner())).as_deref()")
    } else {
        format!("&{name}.inner.read().unwrap_or_else(|e| e.into_inner()).clone()")
    }
}

fn default_named_arg(p: &ParamDef) -> String {
    if p.optional && p.is_ref {
        format!("{}_core.as_ref()", p.name)
    } else if p.optional {
        format!("{}_core", p.name)
    } else if p.is_ref && p.is_mut {
        format!("&mut {}_mut", p.name)
    } else if p.is_ref {
        format!("{}_core.as_ref().unwrap_or(&Default::default())", p.name)
    } else {
        format!("{}_core.unwrap_or_default()", p.name)
    }
}

fn plain_named_arg(p: &ParamDef) -> String {
    if p.optional {
        if p.is_ref {
            format!("{}.clone().map(Into::into).as_ref()", p.name)
        } else {
            format!("{}.map(Into::into)", p.name)
        }
    } else if p.is_ref {
        format!("&{}.clone().into()", p.name)
    } else {
        format!("{}.into()", p.name)
    }
}

fn string_arg(p: &ParamDef) -> String {
    if p.optional && p.is_ref {
        format!("{}.as_deref()", p.name)
    } else if p.optional && p.core_wrapper == CoreWrapper::Cow {
        format!("{}.map(std::borrow::Cow::Owned)", p.name)
    } else if p.optional {
        p.name.to_string()
    } else if p.is_ref && p.is_mut {
        format!("&mut {}", p.name)
    } else if p.is_ref {
        format!("&{}", p.name)
    } else if p.core_wrapper == CoreWrapper::Cow {
        format!("{}.into()", p.name)
    } else {
        p.name.clone()
    }
}

fn bytes_arg(p: &ParamDef) -> String {
    if p.optional {
        if p.is_ref {
            format!("{}.as_ref().map(|v| v.as_slice())", p.name)
        } else {
            format!("{}.map(|v| v.as_slice().to_vec())", p.name)
        }
    } else if p.is_ref {
        format!("{}.as_slice()", p.name)
    } else {
        format!("{}.as_slice().to_vec()", p.name)
    }
}

pub(super) fn json_arg(p: &ParamDef) -> String {
    if p.optional && p.is_ref {
        format!("{}_json.as_ref()", p.name)
    } else if p.optional {
        format!("{}_json", p.name)
    } else if p.is_ref && p.is_mut {
        format!("&mut {}_json", p.name)
    } else if p.is_ref {
        format!("&{}_json", p.name)
    } else {
        format!("{}_json", p.name)
    }
}

fn named_vec_arg(p: &ParamDef) -> String {
    if p.optional && p.is_ref {
        format!("{}_core.as_deref()", p.name)
    } else if p.optional {
        format!("{}_core", p.name)
    } else if p.is_ref && p.is_mut {
        format!("&mut {}_core", p.name)
    } else if p.is_ref {
        format!("&{}_core", p.name)
    } else {
        format!("{}_core", p.name)
    }
}

/// Argument for a core `bytes::Bytes` parameter received as a NIF binary. ~keep
pub(super) fn core_bytes_argument(p: &ParamDef) -> String {
    let owned = if p.optional {
        format!("{}.map(|b| b.as_slice().to_vec())", p.name)
    } else {
        format!("{}.as_slice().to_vec()", p.name)
    };
    core_bytes_from_owned(&owned, p.optional, p.is_ref)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_slice_method_arguments_match_the_core_element_ownership() {
        for (optional, inner_is_ref, expected) in [
            (false, false, "&texts"),
            (false, true, "&texts.iter().map(String::as_str).collect::<Vec<_>>()"),
            (true, false, "texts.as_deref()"),
            (
                true,
                true,
                "texts.as_ref().map(|v| v.iter().map(String::as_str).collect::<Vec<_>>()).as_deref()",
            ),
        ] {
            let params = [ParamDef {
                name: "texts".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::String)),
                is_ref: true,
                optional,
                vec_inner_is_ref: inner_is_ref,
                ..ParamDef::default()
            }];
            let rendered = gen_rustler_method_call_args(&params, &AHashSet::new(), &AHashSet::new());
            assert_eq!(rendered, expected, "optional={optional} inner_is_ref={inner_is_ref}");
        }
    }
}
