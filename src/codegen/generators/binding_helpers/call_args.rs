use crate::codegen::checked_int::checked_r_number_expr;
use crate::codegen::conversions::helpers::{
    apply_param_newtype_to_core, map_holds_named, needs_f64_cast, needs_i32_cast,
};
use crate::core::ir::{CoreWrapper, ParamDef, TypeRef};
use ahash::AHashSet;

/// Build call argument expressions from parameters.
/// - Opaque Named types: unwrap Arc wrapper via `(*param.inner).clone()`
/// - Non-opaque Named types: `.into()` for From conversion
/// - String/Path/Bytes: `&param` since core functions typically take `&str`/`&Path`/`&[u8]`
/// - Params with `newtype_wrapper` set: apply the recorded binding-to-core operation after
///   resolving the wrapper to its binding-native inner type. ~keep
///
/// NOTE: This function does not perform serde-based conversion. For Named params that lack
/// From impls (e.g., due to sanitized fields), use `gen_serde_let_bindings` instead when
/// `cfg.has_serde` is true, or fall back to `gen_unimplemented_body`.
pub fn gen_call_args(params: &[ParamDef], opaque_types: &AHashSet<String>) -> String {
    gen_call_args_vec(params, opaque_types).join(", ")
}

/// Build call arguments without optional-parameter promotion for backends whose ABI permits
/// required parameters after optional ones. ~keep
pub fn gen_call_args_no_promote(params: &[ParamDef], opaque_types: &AHashSet<String>) -> String {
    gen_call_args_vec_inner(params, opaque_types, false).join(", ")
}

/// Argument for a core `bytes::Bytes` / `&bytes::Bytes` parameter, from a complete expression that
/// yields an owned `Vec<u8>` (`Option<Vec<u8>>` when `optional`). The core type is left to inference
/// so binding crates need no `bytes` dependency. ~keep
pub fn core_bytes_from_owned(expr: &str, optional: bool, is_ref: bool) -> String {
    match (optional, is_ref) {
        (false, false) => format!("{expr}.into()"),
        (false, true) => format!("&{expr}.into()"),
        (true, false) => format!("{expr}.map(Into::into)"),
        (true, true) => format!("{expr}.map(Into::into).as_ref()"),
    }
}

/// [`core_bytes_from_owned`] for a binding variable that may hold any type dereferencing to `[u8]`,
/// such as a host byte wrapper, so a borrowed parameter copies out of it first. ~keep
fn core_bytes_argument(param: &ParamDef, promoted: bool) -> String {
    let name = &param.name;
    let value = if promoted {
        format!("{name}.expect(\"'{name}' is required\")")
    } else {
        name.clone()
    };
    let optional = param.optional && !promoted;
    match (optional, param.is_ref) {
        (false, true) => format!("&{value}.to_vec().into()"),
        (true, true) => format!("{value}.as_ref().map(|v| v.to_vec().into()).as_ref()"),
        _ => core_bytes_from_owned(&value, optional, param.is_ref),
    }
}

pub(crate) fn apply_param_newtype_argument(expr: &str, param: &ParamDef, promoted: bool) -> Option<String> {
    let mut effective = param.clone();
    if promoted {
        effective.optional = false;
    }
    let converted = apply_param_newtype_to_core(expr, &effective)?;
    if !effective.is_ref {
        return Some(converted);
    }
    if effective.optional {
        Some(format!("({converted}).{}()", effective.optional_borrow()))
    } else {
        Some(format!("&({converted})"))
    }
}

/// The argument for a map whose values are binding structs or enums, or lists of them, which the
/// core function takes as their core types. Each value is converted on the way, and the map is
/// collected into the type the core function declares. It is left to inference: naming it would
/// make the binding crate depend on the map's crate, such as `ahash`.
pub(crate) fn named_map_argument(p: &ParamDef, opaque_types: &AHashSet<String>, promoted: bool) -> Option<String> {
    let TypeRef::Map(_, value) = &p.ty else {
        return None;
    };
    let (element, in_list) = match value.as_ref() {
        TypeRef::Vec(element) => (element.as_ref(), true),
        other => (other, false),
    };
    let converts =
        map_holds_named(&p.ty) && !matches!(element, TypeRef::Named(name) if opaque_types.contains(name.as_str()));
    if !converts || p.sanitized || p.newtype_wrapper.is_some() {
        return None;
    }
    let value = if in_list {
        "v.into_iter().map(Into::into).collect()"
    } else {
        "v.into()"
    };
    Some(map_values_argument(p, value, promoted))
}

/// The map argument for `p` whose values are each converted by `value`, an expression over `v`.
pub(crate) fn map_values_argument(p: &ParamDef, value: &str, promoted: bool) -> String {
    let collect = |map: &str| {
        let key = if p.map_key_is_cow { "k.into()" } else { "k" };
        format!("{map}.into_iter().map(|(k, v)| ({key}, {value})).collect()")
    };
    let borrow = match (p.is_ref, p.is_mut) {
        (true, true) => "&mut ",
        (true, false) => "&",
        _ => "",
    };
    if p.optional && !promoted {
        let mapped = format!("{}.map(|m| {})", p.name, collect("m"));
        match (p.is_ref, p.is_mut) {
            (true, true) => format!("{mapped}.as_mut()"),
            (true, false) => format!("{mapped}.as_ref()"),
            _ => mapped,
        }
    } else if promoted {
        format!(
            "{borrow}{}",
            collect(&format!("{0}.expect(\"'{0}' is required\")", p.name))
        )
    } else {
        format!("{borrow}{}", collect(&p.name))
    }
}

/// The argument a map parameter bound as `name` passes to the core, where the binding parameter holds
/// binding values: values the core declares differently are converted, and so is the map itself.
/// `None` for a parameter that is not a map. Writes through `&mut` stay in the temporary.
pub(crate) fn map_argument(p: &ParamDef, name: &str, json_as_text: bool) -> Option<String> {
    if map_holds_named(&p.ty) {
        let mut named = p.clone();
        named.name = name.to_string();
        return named_map_argument(&named, &AHashSet::new(), false);
    }
    decoded_map_argument(p, name, json_as_text)
}

/// [`map_argument`] for a map whose values are already the core's own, as after decoding the whole
/// map with serde: only the container and its keys change.
pub(crate) fn decoded_map_argument(p: &ParamDef, name: &str, json_as_text: bool) -> Option<String> {
    if !matches!(p.ty, TypeRef::Map(_, _)) || p.sanitized || p.newtype_wrapper.is_some() {
        return None;
    }
    let mut named = p.clone();
    named.name = name.to_string();
    Some(plain_map_argument(&named, false, json_as_text))
}

fn holds_json_values(p: &ParamDef) -> bool {
    matches!(&p.ty, TypeRef::Map(_, value) if matches!(value.as_ref(), TypeRef::Json))
}

/// Whether the core's map differs from the binding's `HashMap`, so it is collected from it.
fn rebuilds_map(p: &ParamDef, json_as_text: bool) -> bool {
    p.map_is_btree || p.map_is_ahash || p.map_key_is_cow || (json_as_text && holds_json_values(p) && !p.is_mut)
}

/// The argument for a map whose values are not binding types: collected where the core declares
/// another kind of map, key or value (by inference, as above), borrowed as it declares, and
/// required where the signature promoted it. The collected key and map types are left to
/// inference, so the binding crate names no `ahash` type.
fn plain_map_argument(p: &ParamDef, promoted: bool, json_as_text: bool) -> String {
    let collects = rebuilds_map(p, json_as_text);
    let to_core = |map: String| {
        if !collects {
            return map;
        }
        let keys = match (p.map_key_is_cow, json_as_text && holds_json_values(p)) {
            (true, true) => ".map(|(k, v)| (k.into(), v.into()))",
            (true, false) => ".map(|(k, v)| (k.into(), v))",
            (false, true) => ".map(|(k, v)| (k, v.into()))",
            (false, false) => "",
        };
        format!("{map}.into_iter(){keys}.collect()")
    };
    if p.optional && !promoted {
        let mapped = if collects {
            format!("{}.map(|m| {})", p.name, to_core("m".to_string()))
        } else {
            p.name.clone()
        };
        match (p.is_ref, p.is_mut) {
            (_, true) if !collects => format!("{{ {mapped} }}.as_mut()"),
            (_, true) => format!("{mapped}.as_mut()"),
            (true, false) => format!("{mapped}.as_ref()"),
            _ => mapped,
        }
    } else {
        let owned = if promoted {
            format!("{0}.expect(\"'{0}' is required\")", p.name)
        } else {
            p.name.clone()
        };
        let argument = to_core(owned);
        match (p.is_ref, p.is_mut) {
            (_, true) if !collects && !promoted => format!("&mut {{ {argument} }}"),
            (_, true) => format!("&mut {argument}"),
            (true, false) => format!("&{argument}"),
            _ => argument,
        }
    }
}

/// The argument for the optional opaque handle `name`, which the binding holds as `inner: Arc<T>`.
///
/// A callee borrowing the value takes `Option<&T>`, and no deref coercion reaches inside an
/// `Option`, so the `Arc` is reborrowed. A callee borrowing the `Arc` itself, which `original_type`
/// records, takes `inner` as it is.
pub(crate) fn opaque_optional_arg(name: &str, p: &ParamDef) -> String {
    let borrows_value = p.is_ref && !p.original_type.as_deref().is_some_and(|ty| ty.contains("Arc<"));
    let inner = if borrows_value { "&*v.inner" } else { "&v.inner" };
    format!("{name}.as_ref().map(|v| {inner})")
}

/// Per-parameter call-argument expressions, before joining. Use this when callers must pair each
/// expression with its source param (e.g. building `field: <expr>` struct literals) so there is no
/// need to re-split a comma-joined string. [`gen_call_args`] is `gen_call_args_vec(..).join(", ")`.
pub fn gen_call_args_vec(params: &[ParamDef], opaque_types: &AHashSet<String>) -> Vec<String> {
    gen_call_args_vec_inner(params, opaque_types, true)
}

fn gen_call_args_vec_inner(params: &[ParamDef], opaque_types: &AHashSet<String>, promote: bool) -> Vec<String> {
    params
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let argument = (|| {
                let promoted = promote && crate::codegen::shared::is_promoted_optional(params, idx);
                let unwrap_suffix = if promoted {
                    format!(".expect(\"'{}' is required\")", p.name)
                } else {
                    String::new()
                };
                if let Some(argument) =
                    crate::codegen::str_slices::str_slice_argument(p, &format!("{}{unwrap_suffix}", p.name))
                {
                    return argument;
                }
                if let Some(argument) = named_map_argument(p, opaque_types, promoted) {
                    return argument;
                }
                if p.newtype_wrapper.is_some() {
                    let expr = if promoted {
                        format!("{}{}", p.name, unwrap_suffix)
                    } else {
                        p.name.clone()
                    };
                    if let Some(converted) = apply_param_newtype_argument(&expr, p, promoted) {
                        return converted;
                    }
                }
                match &p.ty {
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        if p.optional {
                            opaque_optional_arg(&p.name, p)
                        } else if promoted {
                            format!("{}{}.inner.as_ref()", p.name, unwrap_suffix)
                        } else {
                            format!("&{}.inner", p.name)
                        }
                    }
                    TypeRef::Named(_) => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.as_ref()", p.name)
                            } else {
                                format!("{}.map(Into::into)", p.name)
                            }
                        } else if promoted {
                            format!("{}{}.into()", p.name, unwrap_suffix)
                        } else if p.is_mut {
                            format!("&mut {}", p.name)
                        } else {
                            format!("{}.into()", p.name)
                        }
                    }
                    TypeRef::String | TypeRef::Char => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.as_deref()", p.name)
                            } else {
                                p.name.clone()
                            }
                        } else if promoted {
                            if p.is_ref {
                                format!("&{}{}", p.name, unwrap_suffix)
                            } else {
                                format!("{}{}", p.name, unwrap_suffix)
                            }
                        } else if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                    TypeRef::Path => {
                        if p.optional && p.is_ref {
                            format!("{}.as_deref().map(std::path::Path::new)", p.name)
                        } else if p.optional {
                            format!("{}.map(std::path::PathBuf::from)", p.name)
                        } else if promoted {
                            format!("std::path::PathBuf::from({}{})", p.name, unwrap_suffix)
                        } else if p.is_ref {
                            format!("std::path::Path::new(&{})", p.name)
                        } else {
                            format!("std::path::PathBuf::from({})", p.name)
                        }
                    }
                    TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => core_bytes_argument(p, promoted),
                    TypeRef::Bytes => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.as_deref()", p.name)
                            } else {
                                p.name.clone()
                            }
                        } else if promoted {
                            if p.is_ref {
                                format!("&{}{}", p.name, unwrap_suffix)
                            } else {
                                format!("{}{}", p.name, unwrap_suffix)
                            }
                        } else {
                            if p.is_ref {
                                format!("&{}", p.name)
                            } else {
                                p.name.clone()
                            }
                        }
                    }
                    TypeRef::Duration => {
                        if p.optional {
                            format!("{}.map(std::time::Duration::from_millis)", p.name)
                        } else if promoted {
                            format!("std::time::Duration::from_millis({}{})", p.name, unwrap_suffix)
                        } else {
                            format!("std::time::Duration::from_millis({})", p.name)
                        }
                    }
                    TypeRef::Json => {
                        if p.optional {
                            format!("{}.as_ref().and_then(|s| serde_json::from_str(s).ok())", p.name)
                        } else if promoted {
                            format!("serde_json::from_str(&{}{}).unwrap_or_default()", p.name, unwrap_suffix)
                        } else {
                            format!("serde_json::from_str(&{}).unwrap_or_default()", p.name)
                        }
                    }
                    TypeRef::Vec(inner) => {
                        if matches!(inner.as_ref(), TypeRef::Named(_)) {
                            if p.optional {
                                if p.is_ref {
                                    format!("{}.as_deref()", p.name)
                                } else {
                                    p.name.clone()
                                }
                            } else if promoted {
                                if p.is_ref {
                                    format!("&{}{}", p.name, unwrap_suffix)
                                } else {
                                    format!("{}{}", p.name, unwrap_suffix)
                                }
                            } else if p.is_ref {
                                format!("&{}", p.name)
                            } else {
                                p.name.clone()
                            }
                        } else if matches!(inner.as_ref(), TypeRef::String | TypeRef::Char)
                            && p.is_ref
                            && p.vec_inner_is_ref
                        {
                            if p.optional {
                                format!(
                                    "{}.as_ref().map(|v| v.iter().map(String::as_str).collect::<Vec<_>>()).as_deref()",
                                    p.name
                                )
                            } else {
                                format!("&{}.iter().map(String::as_str).collect::<Vec<_>>()", p.name)
                            }
                        } else if promoted {
                            format!("{}{}", p.name, unwrap_suffix)
                        } else if p.is_mut && p.optional {
                            format!("{}.as_deref_mut()", p.name)
                        } else if p.is_mut {
                            format!("&mut {}", p.name)
                        } else if p.is_ref && p.optional {
                            format!("{}.as_deref()", p.name)
                        } else if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                    TypeRef::Map(_, _) => plain_map_argument(p, promoted, true),
                    _ => {
                        if promoted {
                            format!("{}{}", p.name, unwrap_suffix)
                        } else if p.is_mut && p.optional {
                            format!("{}.as_deref_mut()", p.name)
                        } else if p.is_mut {
                            format!("&mut {}", p.name)
                        } else if p.is_ref && p.optional {
                            format!("{}.as_deref()", p.name)
                        } else if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                }
            })();
            crate::codegen::borrow_shapes::rewrap(p, opaque_types, argument)
        })
        .collect()
}

/// Build call argument expressions with primitive type casting for backends that remap
/// numeric types (e.g. extendr maps `f32`/`usize`/`u64` to `f64` and `u32` to `i32`).
///
/// For `TypeRef::Primitive` params whose binding type differs from the core type, emits
/// `name as core_ty` (or `.map(|v| v as core_ty)` for optional params). All other params
/// fall back to the same logic as `gen_call_args`.
/// Non-promoted required borrowed primitives borrow the converted value, preserving mutability.
pub fn gen_call_args_cfg(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
) -> String {
    let base_args = gen_call_args_vec(params, opaque_types);
    params
        .iter()
        .enumerate()
        .zip(base_args)
        .map(|((idx, p), base)| {
            let promoted = crate::codegen::shared::is_promoted_optional(params, idx);
            if let TypeRef::Primitive(prim) = &p.ty {
                let needs_cast =
                    (cast_uints_to_i32 && needs_i32_cast(prim)) || (cast_large_ints_to_f64 && needs_f64_cast(prim));
                if needs_cast {
                    return if p.optional {
                        format!("{}.map(|v| {})", p.name, checked_r_number_expr("v", prim, &p.name))
                    } else if promoted {
                        checked_r_number_expr(&format!("({base})"), prim, &p.name)
                    } else {
                        let converted = checked_r_number_expr(&p.name, prim, &p.name);
                        if p.is_mut {
                            format!("&mut ({converted})")
                        } else if p.is_ref {
                            format!("&({converted})")
                        } else {
                            converted
                        }
                    };
                }
            }
            base
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Build call argument expressions using pre-bound let bindings for non-opaque Named params.
/// Non-opaque Named params use `&{name}_core` references instead of `.into()`.
///
/// Json params are passed through unchanged — appropriate for backends whose binding Json type
/// is already `serde_json::Value`/`JsValue` (NAPI, WASM). Backends whose binding Json type is a
/// `String` (PyO3, extendr, Magnus) must use [`gen_call_args_with_let_bindings_json_str`] so the
/// String is parsed into `serde_json::Value` at the call site.
pub fn gen_call_args_with_let_bindings(params: &[ParamDef], opaque_types: &AHashSet<String>) -> String {
    gen_call_args_with_let_bindings_inner(params, opaque_types, false, false, false, true).join(", ")
}

/// Build let-bound call arguments without optional-parameter promotion. ~keep
pub fn gen_call_args_with_let_bindings_no_promote(params: &[ParamDef], opaque_types: &AHashSet<String>) -> String {
    gen_call_args_with_let_bindings_inner(params, opaque_types, false, false, false, false).join(", ")
}

/// Like [`gen_call_args_with_let_bindings`] but converts `String`-typed Json params into
/// `serde_json::Value` via `serde_json::from_str(...)` at the call site. Use this for backends
/// that map Json to `String` in binding signatures (PyO3, extendr, Magnus).
pub fn gen_call_args_with_let_bindings_json_str(params: &[ParamDef], opaque_types: &AHashSet<String>) -> String {
    gen_call_args_with_let_bindings_json_str_vec(params, opaque_types).join(", ")
}

/// [`gen_call_args_with_let_bindings_json_str`] without optional-parameter promotion, for a caller
/// that has already unwrapped the promoted parameters.
pub fn gen_call_args_with_let_bindings_json_str_no_promote(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
) -> String {
    gen_call_args_with_let_bindings_inner(params, opaque_types, true, false, false, false).join(", ")
}

/// Per-parameter form of [`gen_call_args_with_let_bindings_json_str`]. Use this when each
/// expression must be paired with its source param (e.g. struct-literal field inits) so there is no
/// need to re-split a comma-joined string.
pub fn gen_call_args_with_let_bindings_json_str_vec(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
) -> Vec<String> {
    gen_call_args_with_let_bindings_inner(params, opaque_types, true, false, false, true)
}

/// Like [`gen_call_args_with_let_bindings_json_str_vec`] but additionally casts primitive params
/// whose binding type was remapped back to the core type (`cast_uints_to_i32`: u8/u16/u32/i8/i16 →
/// i32; `cast_large_ints_to_f64`: u64/usize/isize/f32 → f64). Use this for backends that remap
/// numerics (extendr) when each expression must be paired with its source param — e.g. building a
/// `field: <expr>` core struct-literal so there is no need to re-split a comma-joined string.
pub fn gen_call_args_with_let_bindings_json_str_cast_vec(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
) -> Vec<String> {
    gen_call_args_with_let_bindings_inner(
        params,
        opaque_types,
        true,
        cast_uints_to_i32,
        cast_large_ints_to_f64,
        true,
    )
}

fn gen_call_args_with_let_bindings_inner(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    json_from_str: bool,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
    promote: bool,
) -> Vec<String> {
    params
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            let argument = (|| {
                let promoted = promote && crate::codegen::shared::is_promoted_optional(params, idx);
                let unwrap_suffix = if promoted {
                    format!(".expect(\"'{}' is required\")", p.name)
                } else {
                    String::new()
                };
                if let Some(argument) =
                    crate::codegen::str_slices::str_slice_argument(p, &format!("{}{unwrap_suffix}", p.name))
                {
                    return argument;
                }
                if let Some(argument) = named_map_argument(p, opaque_types, promoted) {
                    return argument;
                }
                if let TypeRef::Primitive(prim) = &p.ty {
                    let needs_cast =
                        (cast_uints_to_i32 && needs_i32_cast(prim)) || (cast_large_ints_to_f64 && needs_f64_cast(prim));
                    if needs_cast {
                        return if p.optional {
                            format!("{}.map(|v| {})", p.name, checked_r_number_expr("v", prim, &p.name))
                        } else if promoted {
                            checked_r_number_expr(&format!("({}{})", p.name, unwrap_suffix), prim, &p.name)
                        } else {
                            checked_r_number_expr(&p.name, prim, &p.name)
                        };
                    }
                }
                if p.newtype_wrapper.is_some() {
                    let expr = if promoted {
                        format!("{}{}", p.name, unwrap_suffix)
                    } else {
                        p.name.clone()
                    };
                    if let Some(converted) = apply_param_newtype_argument(&expr, p, promoted) {
                        return converted;
                    }
                }
                match &p.ty {
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        if p.optional {
                            opaque_optional_arg(&p.name, p)
                        } else if promoted {
                            format!("{}{}.inner.as_ref()", p.name, unwrap_suffix)
                        } else {
                            format!("&{}.inner", p.name)
                        }
                    }
                    TypeRef::Named(_) => {
                        if p.optional && p.is_ref {
                            format!("{}_core", p.name)
                        } else if p.is_mut {
                            format!("&mut {}_core", p.name)
                        } else if p.is_ref {
                            format!("&{}_core", p.name)
                        } else {
                            format!("{}_core", p.name)
                        }
                    }
                    TypeRef::String | TypeRef::Char => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.as_deref()", p.name)
                            } else {
                                p.name.clone()
                            }
                        } else if promoted {
                            if p.is_ref {
                                format!("&{}{}", p.name, unwrap_suffix)
                            } else {
                                format!("{}{}", p.name, unwrap_suffix)
                            }
                        } else if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                    TypeRef::Path => {
                        if promoted {
                            format!("std::path::PathBuf::from({}{})", p.name, unwrap_suffix)
                        } else if p.optional && p.is_ref {
                            format!("{}.as_deref().map(std::path::Path::new)", p.name)
                        } else if p.optional {
                            format!("{}.map(std::path::PathBuf::from)", p.name)
                        } else if p.is_ref {
                            format!("std::path::Path::new(&{})", p.name)
                        } else {
                            format!("std::path::PathBuf::from({})", p.name)
                        }
                    }
                    TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => core_bytes_argument(p, promoted),
                    TypeRef::Bytes => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.as_deref()", p.name)
                            } else {
                                p.name.clone()
                            }
                        } else if promoted {
                            if p.is_ref {
                                format!("&{}{}", p.name, unwrap_suffix)
                            } else {
                                format!("{}{}", p.name, unwrap_suffix)
                            }
                        } else {
                            if p.is_ref {
                                format!("&{}", p.name)
                            } else {
                                p.name.clone()
                            }
                        }
                    }
                    TypeRef::Duration => {
                        if p.optional {
                            format!("{}.map(std::time::Duration::from_millis)", p.name)
                        } else if promoted {
                            format!("std::time::Duration::from_millis({}{})", p.name, unwrap_suffix)
                        } else {
                            format!("std::time::Duration::from_millis({})", p.name)
                        }
                    }
                    TypeRef::Json if json_from_str => {
                        if p.optional {
                            format!("{}.as_ref().and_then(|s| serde_json::from_str(s).ok())", p.name)
                        } else if promoted {
                            format!("serde_json::from_str(&{}{}).unwrap_or_default()", p.name, unwrap_suffix)
                        } else {
                            format!("serde_json::from_str(&{}).unwrap_or_default()", p.name)
                        }
                    }
                    TypeRef::Vec(inner) => {
                        if matches!(inner.as_ref(), TypeRef::String) && p.sanitized && p.original_type.is_some() {
                            if p.optional && p.is_ref {
                                format!("{}_core.as_deref()", p.name)
                            } else if p.optional {
                                format!("{}_core", p.name)
                            } else if p.is_ref {
                                format!("&{}_core", p.name)
                            } else {
                                format!("{}_core", p.name)
                            }
                        } else if matches!(inner.as_ref(), TypeRef::Named(_)) {
                            if p.optional && p.is_ref {
                                format!("{}_core.as_deref()", p.name)
                            } else if p.optional {
                                format!("{}_core", p.name)
                            } else if p.is_ref {
                                format!("&{}_core", p.name)
                            } else {
                                format!("{}_core", p.name)
                            }
                        } else if promoted {
                            format!("{}{}", p.name, unwrap_suffix)
                        } else if p.is_ref && p.optional {
                            format!("{}.as_deref()", p.name)
                        } else if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                    TypeRef::Map(_, _) => plain_map_argument(p, promoted, true),
                    _ => {
                        if promoted {
                            format!("{}{}", p.name, unwrap_suffix)
                        } else if p.is_ref && p.optional {
                            format!("{}.as_deref()", p.name)
                        } else if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                }
            })();
            crate::codegen::borrow_shapes::rewrap(p, opaque_types, argument)
        })
        .collect()
}

/// Like `gen_call_args_with_let_bindings` but additionally handles opaque Named params that are
/// mutex-wrapped and passed as `&mut` (i.e. `is_ref=true && is_mut=true`).
///
/// For such params the call argument must be `&mut *{name}.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)` rather than
/// the plain `&{name}.inner` emitted by the base function.
pub fn gen_call_args_with_let_bindings_mutex(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
) -> String {
    gen_call_args_with_let_bindings_mutex_inner(
        params,
        opaque_types,
        mutex_types,
        &LetBindingCallOpts {
            json_from_str: false,
            cast_uints_to_i32: false,
            cast_large_ints_to_f64: false,
            promote: true,
        },
    )
}

pub fn gen_call_args_with_let_bindings_mutex_no_promote(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
) -> String {
    gen_call_args_with_let_bindings_mutex_inner(
        params,
        opaque_types,
        mutex_types,
        &LetBindingCallOpts {
            json_from_str: false,
            cast_uints_to_i32: false,
            cast_large_ints_to_f64: false,
            promote: false,
        },
    )
}

/// Like [`gen_call_args_with_let_bindings_mutex`] but parses `String`-typed Json params into
/// `serde_json::Value` at the call site (for PyO3/extendr/Magnus free functions). The
/// `cast_uints_to_i32`/`cast_large_ints_to_f64` flags mirror the backend's numeric remapping so
/// primitive params are cast back to the core type even on this (let-binding) call-arg path.
pub fn gen_call_args_with_let_bindings_mutex_json_str(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
) -> String {
    gen_call_args_with_let_bindings_mutex_inner(
        params,
        opaque_types,
        mutex_types,
        &LetBindingCallOpts {
            json_from_str: true,
            cast_uints_to_i32,
            cast_large_ints_to_f64,
            promote: true,
        },
    )
}

struct LetBindingCallOpts {
    json_from_str: bool,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
    promote: bool,
}

fn gen_call_args_with_let_bindings_mutex_inner(
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    opts: &LetBindingCallOpts,
) -> String {
    let base = gen_call_args_with_let_bindings_inner(
        params,
        opaque_types,
        opts.json_from_str,
        opts.cast_uints_to_i32,
        opts.cast_large_ints_to_f64,
        opts.promote,
    )
    .join(", ");

    let mut patched = base;
    for p in params {
        if let TypeRef::Named(type_name) = &p.ty
            && opaque_types.contains(type_name.as_str())
            && mutex_types.contains(type_name.as_str())
            && p.is_ref
            && p.is_mut
            && !p.optional
        {
            let old_expr = format!("&{}.inner", p.name);
            let new_expr = format!(
                "&mut *{}.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)",
                p.name
            );
            patched = patched.replace(&old_expr, &new_expr);
        }
    }
    patched
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{NewtypeContainer, NewtypeWrapper, NewtypeWrapperMetadata};

    fn optional_then_required_wrapper() -> Vec<ParamDef> {
        vec![
            ParamDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                optional: true,
                ..ParamDef::default()
            },
            ParamDef {
                name: "secret".to_string(),
                ty: TypeRef::String,
                newtype_wrapper: Some(NewtypeWrapper::encode_explicit(&[
                    NewtypeWrapperMetadata::transparent_string("sample::SecretString", "from", "into_inner", vec![]),
                ])),
                ..ParamDef::default()
            },
        ]
    }

    fn optional_then_required_map(map_is_btree: bool) -> Vec<ParamDef> {
        vec![
            ParamDef {
                name: "limit".to_string(),
                ty: TypeRef::String,
                optional: true,
                ..ParamDef::default()
            },
            ParamDef {
                name: "counts".to_string(),
                ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                is_ref: true,
                map_is_btree,
                ..ParamDef::default()
            },
        ]
    }

    #[test]
    fn a_map_argument_takes_the_map_the_core_declares() {
        let map = |value: TypeRef, btree: bool, optional: bool, is_ref: bool| ParamDef {
            name: "extra".to_string(),
            ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(value)),
            map_is_btree: btree,
            optional,
            is_ref,
            ..ParamDef::default()
        };
        let text = TypeRef::String;
        for (param, json_as_text, expected) in [
            (map(text.clone(), false, false, true), true, "&extra"),
            (map(text.clone(), false, true, true), true, "extra.as_ref()"),
            (
                map(text.clone(), true, false, true),
                true,
                "&extra.into_iter().collect()",
            ),
            (
                map(text, true, true, true),
                true,
                "extra.map(|m| m.into_iter().collect()).as_ref()",
            ),
            (
                map(TypeRef::Json, false, false, false),
                true,
                "extra.into_iter().map(|(k, v)| (k, v.into())).collect()",
            ),
            (map(TypeRef::Json, false, false, false), false, "extra"),
        ] {
            assert_eq!(map_argument(&param, "extra", json_as_text).as_deref(), Some(expected));
        }
        let mut written = map(TypeRef::String, true, false, true);
        written.is_mut = true;
        assert_eq!(
            map_argument(&written, "extra", true).as_deref(),
            Some("&mut extra.into_iter().collect()")
        );
    }

    #[test]
    fn a_promoted_borrowed_map_is_required_on_both_paths() {
        for (map_is_btree, expected) in [
            (false, "limit, &counts.expect(\"'counts' is required\")"),
            (
                true,
                "limit, &counts.expect(\"'counts' is required\").into_iter().collect()",
            ),
        ] {
            let params = optional_then_required_map(map_is_btree);

            assert_eq!(gen_call_args(&params, &AHashSet::new()), expected);
            assert_eq!(gen_call_args_with_let_bindings(&params, &AHashSet::new()), expected);
        }
    }

    #[test]
    fn promoted_required_wrapper_is_unwrapped_before_conversion() {
        let params = optional_then_required_wrapper();

        let args = gen_call_args(&params, &AHashSet::new());

        assert_eq!(
            args,
            "label, sample::SecretString::from(secret.expect(\"'secret' is required\"))"
        );
    }

    #[test]
    fn configured_call_args_preserve_promoted_wrapper_unwrap() {
        let params = optional_then_required_wrapper();

        let args = gen_call_args_cfg(&params, &AHashSet::new(), false, false);

        assert_eq!(
            args,
            "label, sample::SecretString::from(secret.expect(\"'secret' is required\"))"
        );
    }

    fn btree_wrapper_param(is_ref: bool, optional: bool) -> ParamDef {
        ParamDef {
            name: "values".to_string(),
            ty: TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            optional,
            is_ref,
            newtype_wrapper: Some(NewtypeWrapper::encode_explicit(&[
                NewtypeWrapperMetadata::transparent_string(
                    "sample::SecretString",
                    "from",
                    "into_inner",
                    if optional {
                        vec![NewtypeContainer::Optional, NewtypeContainer::MapKey]
                    } else {
                        vec![NewtypeContainer::MapKey]
                    },
                ),
            ])),
            map_is_btree: true,
            ..ParamDef::default()
        }
    }

    #[test]
    fn wrapper_map_arguments_preserve_btree_and_borrowing_shape() {
        let owned = gen_call_args(&[btree_wrapper_param(false, false)], &AHashSet::new());
        let borrowed = gen_call_args(&[btree_wrapper_param(true, false)], &AHashSet::new());
        let optional_borrowed = gen_call_args(&[btree_wrapper_param(true, true)], &AHashSet::new());

        assert!(
            owned.ends_with("collect::<std::collections::BTreeMap<_, _>>()"),
            "{owned}"
        );
        assert!(borrowed.starts_with("&((values).into_iter()"), "{borrowed}");
        assert!(
            borrowed.ends_with("collect::<std::collections::BTreeMap<_, _>>())"),
            "{borrowed}"
        );
        assert!(
            optional_borrowed.starts_with("((values).map(|value|"),
            "{optional_borrowed}"
        );
        assert!(optional_borrowed.ends_with(").as_ref()"), "{optional_borrowed}");
        assert!(
            optional_borrowed.contains("collect::<std::collections::BTreeMap<_, _>>()"),
            "{optional_borrowed}"
        );
    }
}
