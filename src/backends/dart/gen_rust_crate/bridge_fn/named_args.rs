//! Call arguments for parameters that arrive as a mirror type, or a list of one.
//!
//! The mirrors derive no `Clone`, so an argument is built from the owned parameter and then
//! borrowed as the core function asks. A `converted` type goes through its `From` impl; any other
//! has the layout of its core type and is transmuted.

use crate::core::ir::ParamDef;

/// The argument for a single mirror value.
pub(in super::super) fn named_argument(
    name: &str,
    mirror_name: &str,
    core_ty: &str,
    converted: bool,
    p: &ParamDef,
) -> String {
    if p.optional {
        let element = element(mirror_name, core_ty, converted);
        let view = if p.is_mut {
            ".as_mut()"
        } else if p.is_ref {
            ".as_ref()"
        } else {
            ""
        };
        return format!("{name}.map({element}){view}");
    }
    if !converted && p.is_ref && !p.is_mut {
        return format!("unsafe {{ std::mem::transmute::<&{mirror_name}, &{core_ty}>(&{name}) }}");
    }
    let value = if converted {
        format!("{core_ty}::from({name})")
    } else {
        format!("unsafe {{ std::mem::transmute::<{mirror_name}, {core_ty}>({name}) }}")
    };
    format!("{}{value}", borrow(p))
}

/// The argument for a list of mirror values.
pub(in super::super) fn vec_argument(
    name: &str,
    mirror_name: &str,
    core_ty: &str,
    converted: bool,
    p: &ParamDef,
) -> String {
    let element = element(mirror_name, core_ty, converted);
    let collect = |list: &str| format!("{list}.into_iter().map({element}).collect::<Vec<_>>()");
    if p.optional {
        let view = if p.is_mut {
            ".as_deref_mut()"
        } else if p.is_ref {
            ".as_deref()"
        } else {
            ""
        };
        return format!("{name}.map(|v| {}){view}", collect("v"));
    }
    if !converted && p.is_ref && !p.is_mut {
        return format!(
            "unsafe {{ std::slice::from_raw_parts(\
                std::mem::transmute::<*const {mirror_name}, *const {core_ty}>({name}.as_ptr()), \
                {name}.len()) }}"
        );
    }
    format!("{}{}", borrow(p), collect(name))
}

fn element(mirror_name: &str, core_ty: &str, converted: bool) -> String {
    if converted {
        format!("{core_ty}::from")
    } else {
        format!("|x| unsafe {{ std::mem::transmute::<{mirror_name}, {core_ty}>(x) }}")
    }
}

fn borrow(p: &ParamDef) -> &'static str {
    if p.is_mut {
        "&mut "
    } else if p.is_ref {
        "&"
    } else {
        ""
    }
}
