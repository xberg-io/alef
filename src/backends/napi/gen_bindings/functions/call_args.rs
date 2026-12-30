use crate::codegen::conversions::cast_f32_leaves;
use crate::codegen::handle_locks::{HeldHandle, borrow_handles};
use crate::core::ir::{CoreWrapper, ParamDef, TypeRef};
use ahash::AHashSet;

fn borrowed_json_call_arg(param: &ParamDef) -> Option<String> {
    if !matches!(&param.ty, TypeRef::Json) || !param.is_ref || param.is_mut {
        return None;
    }
    Some(if param.optional {
        format!("{}.as_ref()", param.name)
    } else {
        format!("&{}", param.name)
    })
}

fn newtype_call_arg(param: &ParamDef) -> Option<String> {
    let wrapper = param.newtype_wrapper.as_deref()?;
    if param.is_ref {
        return Some(if param.optional {
            let accessor = if param.is_mut { "as_mut" } else { "as_ref" };
            format!("{}_newtype.{accessor}()", param.name)
        } else if param.is_mut {
            format!("&mut {}_newtype", param.name)
        } else {
            format!("&{}_newtype", param.name)
        });
    }
    Some(
        crate::backends::napi::gen_bindings::transparent_newtypes::apply_to_core(
            &param.name,
            &param.ty,
            param.optional,
            wrapper,
        ),
    )
}

pub(in crate::backends::napi::gen_bindings) fn napi_newtype_param_bindings(params: &[ParamDef]) -> String {
    params
        .iter()
        .filter(|param| param.is_ref && param.newtype_wrapper.is_some())
        .map(|param| {
            let wrapper = param.newtype_wrapper.as_deref().expect("filtered transparent wrapper");
            let converted = crate::backends::napi::gen_bindings::transparent_newtypes::apply_to_core(
                &param.name,
                &param.ty,
                param.optional,
                wrapper,
            );
            let mut_kw = if param.is_mut { "mut " } else { "" };
            format!("let {mut_kw}{}_newtype = {converted};\n    ", param.name)
        })
        .collect()
}

/// Split a comma-joined call-argument list on top-level commas only, ignoring commas nested inside
/// angle brackets (`<...>`), parentheses or square brackets. A naive `split(',')` would break an
/// argument such as `x.into_iter().collect::<BTreeMap<_, _>>()` into pieces at the inner comma.
fn split_top_level_commas(args: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth: i32 = 0;
    let mut start = 0usize;
    for (idx, ch) in args.char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' | ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(args[start..idx].trim());
                start = idx + 1;
            }
            _ => {}
        }
    }
    let tail = args[start..].trim();
    if !tail.is_empty() || !out.is_empty() {
        out.push(tail);
    }
    out
}

pub(in crate::backends::napi::gen_bindings) fn napi_apply_primitive_casts_to_call_args(
    generic_args: &str,
    params: &[ParamDef],
) -> String {
    let args_list: Vec<&str> = split_top_level_commas(generic_args);
    args_list
        .iter()
        .zip(params.iter())
        .map(|(arg, p)| {
            if let Some(converted) = newtype_call_arg(p) {
                return converted;
            }
            if let Some(borrowed) = crate::codegen::str_slices::str_slice_argument(p, &p.name) {
                return borrowed;
            }
            if let Some(borrowed) = borrowed_json_call_arg(p) {
                return borrowed;
            }
            if let Some(converted) = f32_vec_call_arg(p) {
                return converted;
            }
            if let Some(converted) = f32_map_call_arg(p) {
                return converted;
            }
            let arg_is_bare_name = *arg == p.name;
            match &p.ty {
                TypeRef::Primitive(prim) if needs_napi_cast(prim) => {
                    let core_ty = core_prim_str(prim);
                    if p.optional {
                        if arg.contains(".map(") || arg.contains(".as_") {
                            arg.to_string()
                        } else {
                            format!("{}.map(|v| v as {})", arg, core_ty)
                        }
                    } else {
                        format!("{} as {}", arg, core_ty)
                    }
                }
                TypeRef::String | TypeRef::Char
                    if arg_is_bare_name && !p.is_ref && p.core_wrapper == CoreWrapper::Cow =>
                {
                    if p.optional {
                        format!("{}.map(std::borrow::Cow::Owned)", arg)
                    } else {
                        format!("{}.into()", arg)
                    }
                }
                _ => arg.to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Generate let bindings for Vec<f32> parameters that need f64→f32 conversion.
pub(in crate::backends::napi::gen_bindings) fn napi_gen_call_args(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
) -> String {
    params
        .iter()
        .map(|p| {
            if let Some(converted) = newtype_call_arg(p) {
                return converted;
            }
            if let Some(borrowed) = crate::codegen::str_slices::str_slice_argument(p, &p.name) {
                return borrowed;
            }
            if let Some(borrowed) = borrowed_json_call_arg(p) {
                return borrowed;
            }
            if let Some(borrowed) = crate::codegen::str_slices::borrowed_dto_argument(p, &p.name, opaque_types) {
                return crate::codegen::borrow_shapes::rewrap(p, opaque_types, borrowed);
            }
            if let Some(converted) = f32_vec_call_arg(p) {
                return converted;
            }
            if let Some(converted) = f32_map_call_arg(p) {
                return converted;
            }
            crate::codegen::borrow_shapes::rewrap(p, opaque_types, typed_call_arg(p, opaque_types))
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn typed_call_arg(p: &ParamDef, opaque_types: &AHashSet<String>) -> String {
    match &p.ty {
        TypeRef::Primitive(prim) if needs_napi_cast(prim) => {
            let core_ty = core_prim_str(prim);
            if p.optional {
                format!("{}.map(|v| v as {})", p.name, core_ty)
            } else {
                format!("{} as {}", p.name, core_ty)
            }
        }
        TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => {
            crate::codegen::generators::core_bytes_from_owned(&p.name, p.optional, p.is_ref)
        }
        TypeRef::Duration => {
            if p.optional {
                format!("{}.map(|v| std::time::Duration::from_millis(v.max(0) as u64))", p.name)
            } else {
                format!("std::time::Duration::from_millis({}.max(0) as u64)", p.name)
            }
        }
        TypeRef::Named(name) if opaque_types.contains(name.as_str()) => opaque_call_arg(p),
        TypeRef::Named(_) => {
            if p.optional {
                if p.is_ref {
                    format!("{}.as_ref()", p.name)
                } else {
                    format!("{}.map(Into::into)", p.name)
                }
            } else {
                format!("{}.into()", p.name)
            }
        }
        TypeRef::String | TypeRef::Char => string_call_arg(p),
        TypeRef::Path => path_call_arg(p),
        TypeRef::Bytes => {
            if p.optional {
                if p.is_ref {
                    format!("{}.as_deref()", p.name)
                } else {
                    p.name.clone()
                }
            } else if p.is_ref {
                format!("&{}", p.name)
            } else {
                p.name.clone()
            }
        }
        TypeRef::Vec(_) => vec_call_arg(p),
        TypeRef::Map(_, _) => map_call_arg(p),
        _ => p.name.clone(),
    }
}

fn opaque_call_arg(p: &ParamDef) -> String {
    if p.is_ref {
        if p.optional {
            format!("{}.as_ref().map(|v| v.inner.as_ref())", p.name)
        } else {
            format!("{}.inner.as_ref()", p.name)
        }
    } else if p.optional {
        format!("{}.as_ref().map(|v| (*v.inner).clone())", p.name)
    } else {
        format!("(*{}.inner).clone()", p.name)
    }
}

fn string_call_arg(p: &ParamDef) -> String {
    if p.optional {
        if p.is_ref {
            format!("{}.as_deref()", p.name)
        } else if p.core_wrapper == CoreWrapper::Cow {
            format!("{}.map(std::borrow::Cow::Owned)", p.name)
        } else {
            p.name.clone()
        }
    } else if p.is_ref {
        format!("&{}", p.name)
    } else if p.core_wrapper == CoreWrapper::Cow {
        format!("{}.into()", p.name)
    } else {
        p.name.clone()
    }
}

fn path_call_arg(p: &ParamDef) -> String {
    if p.optional {
        if p.is_ref {
            format!("{}.as_deref().map(std::path::Path::new)", p.name)
        } else {
            format!("{}.map(std::path::PathBuf::from)", p.name)
        }
    } else if p.is_ref {
        format!("std::path::Path::new(&{})", p.name)
    } else {
        format!("std::path::PathBuf::from({})", p.name)
    }
}

fn vec_call_arg(p: &ParamDef) -> String {
    if p.optional {
        if p.is_ref {
            format!("{}.as_deref()", p.name)
        } else {
            p.name.clone()
        }
    } else if p.is_ref {
        format!("&{}", p.name)
    } else {
        p.name.clone()
    }
}

fn map_call_arg(p: &ParamDef) -> String {
    if p.optional {
        if p.is_ref {
            format!("{}.as_ref()", p.name)
        } else if p.map_is_btree {
            format!(
                "{}.map(|m| m.into_iter().collect::<std::collections::BTreeMap<_, _>>())",
                p.name
            )
        } else {
            p.name.clone()
        }
    } else if p.is_ref && p.map_is_btree {
        format!("&{}.into_iter().collect::<std::collections::BTreeMap<_, _>>()", p.name)
    } else if p.is_ref {
        format!("&{}", p.name)
    } else if p.map_is_btree {
        format!("{}.into_iter().collect::<std::collections::BTreeMap<_, _>>()", p.name)
    } else {
        p.name.clone()
    }
}

/// Convert a `Float32Array` parameter into the core `Vec<f32>` / `&[f32]` shape.
/// `Float32Array` derefs to `[f32]`, so a borrowed core parameter needs no copy.
fn f32_vec_call_arg(p: &ParamDef) -> Option<String> {
    if !crate::backends::napi::type_map::is_f32_vec(&p.ty) {
        return None;
    }
    Some(match (p.optional, p.is_ref) {
        (true, true) => format!("{}.as_deref()", p.name),
        (true, false) => format!("{}.map(|v| v.to_vec())", p.name),
        (false, true) => format!("&{}", p.name),
        (false, false) => format!("{}.to_vec()", p.name),
    })
}

/// Narrow a map parameter's `f64` values, which JavaScript numbers arrive as, to the core's `f32`.
fn f32_map_call_arg(p: &ParamDef) -> Option<String> {
    let (map, optional) = match &p.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, p.optional),
    };
    let TypeRef::Map(_, value) = map else {
        return None;
    };
    if !value.contains_f32() {
        return None;
    }
    let collect = if p.map_is_btree {
        "collect::<std::collections::BTreeMap<_, _>>()"
    } else {
        "collect()"
    };
    let source = if optional { "m" } else { p.name.as_str() };
    let narrowed = format!(
        "{source}.into_iter().map(|(k, v)| (k.into(), {})).{collect}",
        cast_f32_leaves(value, "v", "f32")
    );
    let name = &p.name;
    Some(match (optional, p.is_ref) {
        (true, true) => format!("{name}.map(|m| {narrowed}).as_ref()"),
        (true, false) => format!("{name}.map(|m| {narrowed})"),
        (false, true) => format!("&{narrowed}"),
        (false, false) => narrowed,
    })
}

pub(in crate::backends::napi::gen_bindings) fn needs_napi_cast(p: &crate::core::ir::PrimitiveType) -> bool {
    matches!(
        p,
        crate::core::ir::PrimitiveType::U64
            | crate::core::ir::PrimitiveType::Usize
            | crate::core::ir::PrimitiveType::Isize
            | crate::core::ir::PrimitiveType::F32
    )
}

pub(in crate::backends::napi::gen_bindings) fn core_prim_str(p: &crate::core::ir::PrimitiveType) -> &'static str {
    match p {
        crate::core::ir::PrimitiveType::U64 => "u64",
        crate::core::ir::PrimitiveType::Usize => "usize",
        crate::core::ir::PrimitiveType::Isize => "isize",
        crate::core::ir::PrimitiveType::F32 => "f32",
        _ => unreachable!(),
    }
}

/// Check if a type is Vec<u8> or Bytes (which becomes napi::Buffer).
pub(super) fn is_bytes_param(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Bytes)
        || matches!(ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Primitive(crate::core::ir::PrimitiveType::U8)))
}

/// The future of `core_call`, which locks the handles it borrows while holding their turns. The
/// future is `'static`, so it owns a clone of each handle. `None` when no argument is mutex-held.
pub(in crate::backends::napi::gen_bindings) fn locked_in_future(
    core_call: &str,
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    receiver: Option<(&str, bool)>,
    let_bindings: &mut String,
) -> Option<String> {
    let locked = crate::codegen::handle_locks::locked_await(core_call, params, mutex_types, receiver)?;
    for p in params.iter().filter(|p| p.is_ref) {
        if matches!(&p.ty, TypeRef::Named(type_name) if opaque_types.contains(type_name.as_str())) {
            let (name, owned) = (&p.name, if p.optional { "cloned()" } else { "clone()" });
            let_bindings.push_str(&format!("let {name} = {name}.{owned};\n    "));
        }
    }
    let keys =
        crate::codegen::handle_locks::turn_keys(params, mutex_types, "alef_handle_key", receiver.map(|_| "&inner"));
    Some(format!("alef_run_local({keys}, move || async move {{ {locked} }})"))
}

/// The expression an async free function awaits. Opaque arguments are borrowed from the JS objects;
/// a `Mutex`-held one forces the call into a `'static` closure, so every handle is cloned out first.
/// ~keep
pub(super) fn async_core_call(
    core_fn_path: &str,
    call_args: &str,
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    let_bindings: &mut String,
) -> String {
    let borrowed_handle = |p: &ParamDef, types: &AHashSet<String>| {
        p.is_ref && !p.optional && matches!(&p.ty, TypeRef::Named(n) if types.contains(n.as_str()))
    };
    let core_call = format!("{core_fn_path}({call_args})");
    let needs_locked_call = |p: &ParamDef| {
        p.is_ref && (p.optional || p.is_mut) && matches!(&p.ty, TypeRef::Named(n) if mutex_types.contains(n.as_str()))
    };
    if params.iter().any(needs_locked_call)
        && let Some(locked) = locked_in_future(&core_call, params, opaque_types, mutex_types, None, let_bindings)
    {
        return locked;
    }
    if !params.iter().any(|p| borrowed_handle(p, mutex_types)) {
        return format!("Box::pin({core_call})");
    }
    let mut args = call_args.to_owned();
    let mut locked = Vec::new();
    for p in params.iter().filter(|p| borrowed_handle(p, opaque_types)) {
        let TypeRef::Named(type_name) = &p.ty else { continue };
        let name = &p.name;
        let_bindings.push_str(&format!("let {name}_inner = {name}.inner.clone();\n    "));
        if mutex_types.contains(type_name) {
            let arc = format!("{name}_inner");
            locked.push(HeldHandle { name, type_name, arc });
        } else {
            args = args.replace(&format!("{name}.inner.as_ref()"), &format!("{name}_inner.as_ref()"));
        }
    }
    let taken: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
    let (statements, borrows) = borrow_handles(&locked, &taken);
    for (handle, borrow) in locked.iter().zip(borrows) {
        args = args.replace(&format!("{}.inner.as_ref()", handle.name), &borrow);
    }
    let keys: Vec<String> = locked.iter().map(|h| format!("alef_handle_key(&{})", h.arc)).collect();
    format!(
        "alef_run_local(vec![{}], move || async move {{ {statements}{core_fn_path}({args}).await }})",
        keys.join(", ")
    )
}

#[cfg(test)]
mod tests {
    use super::split_top_level_commas;

    #[test]
    fn split_ignores_commas_nested_in_angle_brackets() {
        let args = "&preset_core, custom_schema, &context.into_iter().collect::<std::collections::BTreeMap<_, _>>()";
        assert_eq!(
            split_top_level_commas(args),
            vec![
                "&preset_core",
                "custom_schema",
                "&context.into_iter().collect::<std::collections::BTreeMap<_, _>>()",
            ],
        );
    }

    #[test]
    fn split_handles_simple_and_empty_arglists() {
        assert_eq!(split_top_level_commas("a, b, c"), vec!["a", "b", "c"]);
        assert!(split_top_level_commas("").is_empty());
    }
}
