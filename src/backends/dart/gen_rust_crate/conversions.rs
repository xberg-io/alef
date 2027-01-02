use crate::codegen::generators::binding_helpers::element_argument;
use crate::codegen::generators::core_bytes_from_owned;
use crate::core::ir::CoreWrapper;
use crate::core::ir::{ParamDef, PrimitiveType, TypeRef};

/// Maps an IR `TypeRef` to the FRB-friendly Rust type string.
/// FRB carries `u64` and `usize` as `u64`, a Dart `BigInt`; other integers widen to `i64`.
/// Floats widen to `f64` and strings use `String`.
pub(crate) fn frb_rust_type(ty: &TypeRef, optional: bool) -> String {
    let effective_ty = unwrap_nested_optional(ty, optional);
    let inner = frb_rust_type_inner(effective_ty);
    if optional { format!("Option<{inner}>") } else { inner }
}

/// Like `frb_rust_type`, but qualifies excluded named types with their source-crate
/// path (so e.g. `HiddenDocument` becomes `sample_core::hidden::HiddenDocument`
/// when it appears in a trait-bridge closure signature without an in-scope mirror).
pub(crate) fn frb_rust_type_excluded_aware(
    ty: &TypeRef,
    optional: bool,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let effective_ty = unwrap_nested_optional(ty, optional);
    let inner = frb_rust_type_inner_excluded_aware(effective_ty, excluded_type_paths);
    if optional { format!("Option<{inner}>") } else { inner }
}

/// When the field is optional AND its inner IR type is also `Optional`, return the
/// inner-of-inner; otherwise return the type unchanged. Used to flatten the mirror
/// representation of `Option<Option<T>>` core fields.
fn unwrap_nested_optional(ty: &TypeRef, optional: bool) -> &TypeRef {
    if optional && let TypeRef::Optional(inner) = ty {
        inner.as_ref()
    } else {
        ty
    }
}

pub(crate) fn frb_rust_type_inner(ty: &TypeRef) -> String {
    frb_rust_type_inner_excluded_aware(ty, &std::collections::BTreeMap::new())
}

/// Like `frb_rust_type_inner`, but emits the fully-qualified source-crate path for
/// `TypeRef::Named` entries that appear in `excluded_type_paths`. Non-excluded named
/// types stay bare (they reference the in-scope FRB mirror struct emitted by
/// `#[frb(mirror(T))]`). Used by trait-bridge callback type emission where the
/// closure signature may reference excluded internal types
/// that have no mirror struct.
pub(crate) fn frb_rust_type_inner_excluded_aware(
    ty: &TypeRef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    match ty {
        TypeRef::Primitive(p) => match p {
            PrimitiveType::Bool => "bool".to_string(),
            prim if crate::backends::dart::type_map::dart_primitive_is_bigint(prim) => "u64".to_string(),
            PrimitiveType::F32 | PrimitiveType::F64 => "f64".to_string(),
            _ => "i64".to_string(),
        },
        TypeRef::String | TypeRef::Char => "String".to_string(),
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::Optional(inner) => format!(
            "Option<{}>",
            frb_rust_type_inner_excluded_aware(inner, excluded_type_paths)
        ),
        TypeRef::Vec(inner) => format!(
            "Vec<{}>",
            frb_rust_type_inner_excluded_aware(inner, excluded_type_paths)
        ),
        TypeRef::Map(k, v) => {
            format!(
                "std::collections::HashMap<{}, {}>",
                frb_rust_type_inner_excluded_aware(k, excluded_type_paths),
                frb_rust_type_inner_excluded_aware(v, excluded_type_paths)
            )
        }
        TypeRef::Named(name) => match excluded_type_paths.get(name) {
            Some(path) if !path.is_empty() => path.replace('-', "_"),
            _ => name.clone(),
        },
        TypeRef::Path => "String".to_string(),
        TypeRef::Unit => "()".to_string(),
        TypeRef::Json => "String".to_string(),
        TypeRef::Duration => "i64".to_string(),
    }
}

/// Whether FRB carries `prim` as a different Rust type than the core uses, so a call
/// argument or return value needs an `as` cast across the boundary.
pub(crate) fn frb_widens_primitive(prim: &PrimitiveType) -> bool {
    primitive_name(prim) != frb_rust_type_inner(&TypeRef::Primitive(prim.clone()))
}

/// `value`, an integer as FRB carries it from Dart, converted for the core type `prim`.
///
/// An integer FRB widens to `i64` is range-checked: a value `prim` cannot hold, such as `-1` for an
/// unsigned type, panics with `name`, and FRB throws that in Dart. Any other type is cast to
/// `cast`, which is `_` where the target is inferred.
pub(crate) fn from_frb_cast(value: &str, prim: &PrimitiveType, name: &str, cast: &str) -> String {
    if frb_narrows_integer(prim) {
        crate::codegen::checked_int::checked_int_expr(value, primitive_name(prim), name)
    } else {
        format!("{value} as {cast}")
    }
}

/// Whether FRB carries the integer `prim` as a wider type that can hold values `prim` cannot.
pub(crate) fn frb_narrows_integer(prim: &PrimitiveType) -> bool {
    frb_widens_primitive(prim) && !matches!(prim, PrimitiveType::F32)
}

pub(crate) fn primitive_name(prim: &PrimitiveType) -> &'static str {
    match prim {
        PrimitiveType::Bool => "bool",
        PrimitiveType::U8 => "u8",
        PrimitiveType::I8 => "i8",
        PrimitiveType::U16 => "u16",
        PrimitiveType::I16 => "i16",
        PrimitiveType::U32 => "u32",
        PrimitiveType::I32 => "i32",
        PrimitiveType::U64 => "u64",
        PrimitiveType::I64 => "i64",
        PrimitiveType::Usize => "usize",
        PrimitiveType::Isize => "isize",
        PrimitiveType::F32 => "f32",
        PrimitiveType::F64 => "f64",
    }
}

/// Like `frb_rust_type`, but Named types resolve to their source-crate path
/// so the bridge fn signature uses the original Rust type (the mirror struct
/// is layout-identical via `#[frb(mirror(T))]`).
#[allow(dead_code)]
pub(crate) fn frb_rust_type_with_source(
    ty: &TypeRef,
    optional: bool,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    let effective_ty = unwrap_nested_optional(ty, optional);
    let inner = frb_rust_type_inner_with_source(effective_ty, source_crate, type_paths);
    if optional { format!("Option<{inner}>") } else { inner }
}

pub(crate) fn frb_rust_type_inner_with_source(
    ty: &TypeRef,
    source_crate: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    match ty {
        TypeRef::Named(name) => match type_paths.get(name) {
            Some(path) => path.clone(),
            None => format!("{source_crate}::{name}"),
        },
        TypeRef::Optional(inner) => {
            format!(
                "Option<{}>",
                frb_rust_type_inner_with_source(inner, source_crate, type_paths)
            )
        }
        TypeRef::Vec(inner) => {
            format!(
                "Vec<{}>",
                frb_rust_type_inner_with_source(inner, source_crate, type_paths)
            )
        }
        TypeRef::Map(k, v) => format!(
            "std::collections::HashMap<{}, {}>",
            frb_rust_type_inner_with_source(k, source_crate, type_paths),
            frb_rust_type_inner_with_source(v, source_crate, type_paths)
        ),
        _ => frb_rust_type_inner(ty),
    }
}

/// A `Duration` parameter, or a vector of them, arrives as signed milliseconds. `None` for any
/// other parameter.
pub(super) fn duration_call_arg(p: &ParamDef) -> Option<String> {
    let name = &p.name;
    let (ty, optional) = match &p.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, p.optional),
    };
    let convert = |value: &str| crate::codegen::checked_int::checked_millis_expr(value, name);
    match ty {
        TypeRef::Duration => Some(match (optional, p.is_ref) {
            (false, false) => convert(name),
            (false, true) => format!("&{}", convert(name)),
            (true, false) => format!("{name}.map(|v| {})", convert("v")),
            // The borrow ends with the call, which the temporary outlives. ~keep
            (true, true) => format!("{name}.map(|v| {}).as_ref()", convert("v")),
        }),
        TypeRef::Vec(element) if matches!(element.as_ref(), TypeRef::Duration) => {
            let owned = format!("into_iter().map(|x| {}).collect::<Vec<_>>()", convert("x"));
            Some(match (optional, p.is_ref) {
                (false, false) => format!("{name}.{owned}"),
                (false, true) => format!("&{name}.{owned}"),
                (true, false) => format!("{name}.map(|v| v.{owned})"),
                (true, true) => format!("{name}.map(|v| v.{owned}).as_deref()"),
            })
        }
        _ => None,
    }
}

/// A character, or a list of characters, paths or JSON values, which FRB carries as strings. `None`
/// for any other parameter.
pub(super) fn text_call_arg(p: &ParamDef) -> Option<String> {
    fn converts(ty: &TypeRef, in_list: bool) -> bool {
        match ty {
            TypeRef::Char => true,
            TypeRef::Path | TypeRef::Json => in_list,
            TypeRef::Optional(inner) => converts(inner, in_list),
            TypeRef::Vec(inner) => converts(inner, true),
            _ => false,
        }
    }
    converts(&p.ty, false)
        .then(|| element_argument(p, false, Default::default()))
        .flatten()
}

/// Whether FRB carries any part of `ty` as a different Rust type than the core uses.
pub(super) fn needs_widening(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(prim) => frb_widens_primitive(prim),
        TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => needs_widening(inner),
        TypeRef::Map(key, value) => needs_widening(key) || needs_widening(value),
        _ => false,
    }
}

/// A parameter holding widened numbers inside a map, or inside a vector of containers, converted
/// element by element. `None` for every shape the callers convert directly.
pub(super) fn nested_call_arg(p: &ParamDef) -> Option<String> {
    let (ty, optional) = match &p.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, p.optional),
    };
    let nested = match ty {
        TypeRef::Map(_, _) => true,
        TypeRef::Vec(element) => matches!(
            element.as_ref(),
            TypeRef::Optional(_) | TypeRef::Vec(_) | TypeRef::Map(_, _)
        ),
        _ => false,
    };
    if !nested || !needs_widening(ty) {
        return None;
    }
    let name = &p.name;
    Some(match (optional, p.is_ref) {
        (false, false) => to_core(ty, name, name),
        (false, true) => format!("&{}", to_core(ty, name, name)),
        (true, is_ref) => {
            let borrow = match (is_ref, ty) {
                (false, _) => "",
                (true, TypeRef::Vec(_)) => ".as_deref()",
                (true, _) => ".as_ref()",
            };
            format!("{name}.map(|v| {}){borrow}", to_core(ty, "v", name))
        }
    })
}

/// `value`, owned and as FRB carries it, converted to the core type of `ty`.
pub(super) fn to_core(ty: &TypeRef, value: &str, name: &str) -> String {
    if !needs_widening(ty) {
        return value.to_string();
    }
    match ty {
        TypeRef::Primitive(prim) => from_frb_cast(value, prim, name, primitive_name(prim)),
        TypeRef::Duration => crate::codegen::checked_int::checked_millis_expr(value, name),
        TypeRef::Optional(inner) => format!("{value}.map(|x| {})", to_core(inner, "x", name)),
        TypeRef::Vec(element) => format!(
            "{value}.into_iter().map(|x| {}).collect::<Vec<_>>()",
            to_core(element, "x", name)
        ),
        TypeRef::Map(key, item) => format!(
            "{value}.into_iter().map(|(k, v)| ({}, {})).collect()",
            to_core(key, "k", name),
            to_core(item, "v", name)
        ),
        _ => value.to_string(),
    }
}

/// How a core value is held while it is converted for FRB.
#[derive(Clone, Copy)]
pub(super) enum Held {
    Owned,
    /// A `&T`.
    Borrowed,
    /// What a function returning by reference hands back: `Option<&T>`, `&[T]` or `&HashMap`.
    BorrowedReturn,
}

/// The suffix collecting a returned map, which the core may hold as a `BTreeMap`, into the
/// `HashMap` FRB carries.
fn map_return_suffix(ty: &TypeRef, returns_ref: bool) -> Option<String> {
    let (map, optional) = match ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    let TypeRef::Map(_, value) = map else {
        return None;
    };
    let owned = if returns_ref { ".to_owned()" } else { "" };
    let convert = if matches!(value.as_ref(), TypeRef::Json) {
        ".map(|(k, v)| (k, v.to_string()))".to_string()
    } else if holds_named(value) {
        format!(".map(|(k, v)| (k, {}))", to_frb(value, "v", Held::Owned))
    } else {
        String::new()
    };
    let collect = format!("{owned}.into_iter(){convert}.collect::<std::collections::HashMap<_, _>>()");
    Some(if optional {
        format!(".map(|map| map{collect})")
    } else {
        collect
    })
}

/// The suffix converting a returned container of widened numbers or a returned map, or `None` for
/// every shape the callers convert directly.
pub(super) fn nested_return_suffix(ty: &TypeRef, returns_ref: bool) -> Option<String> {
    if !needs_widening(ty)
        && let Some(suffix) = map_return_suffix(ty, returns_ref)
    {
        return Some(suffix);
    }
    let nested = match ty {
        TypeRef::Map(_, _) => true,
        TypeRef::Vec(element) => match element.as_ref() {
            TypeRef::Duration => false,
            TypeRef::Primitive(_) => returns_ref,
            TypeRef::Vec(row) => returns_ref || !matches!(row.as_ref(), TypeRef::Primitive(_)),
            _ => true,
        },
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Duration => false,
            TypeRef::Vec(element) => !matches!(element.as_ref(), TypeRef::Duration),
            _ => true,
        },
        _ => false,
    };
    let held = if returns_ref { Held::BorrowedReturn } else { Held::Owned };
    (nested && needs_widening(ty)).then(|| to_frb(ty, "", held))
}

/// The suffix converting any returned value holding widened numbers or a map, or `None` when FRB
/// carries the core type unchanged.
pub(super) fn widened_return_suffix(ty: &TypeRef, returns_ref: bool) -> Option<String> {
    if !needs_widening(ty) {
        return map_return_suffix(ty, returns_ref);
    }
    Some(match ty {
        TypeRef::Primitive(_) if returns_ref => format!(".to_owned() as {}", frb_rust_type_inner(ty)),
        _ if returns_ref => to_frb(ty, "", Held::BorrowedReturn),
        _ => to_frb(ty, "", Held::Owned),
    })
}

/// Whether `ty` is, or holds, a type the bridge mirrors.
pub(super) fn holds_named(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(_) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_named(inner),
        TypeRef::Map(key, value) => holds_named(key) || holds_named(value),
        _ => false,
    }
}

/// `value`, a core value of type `ty`, converted to the type FRB carries.
pub(super) fn to_frb(ty: &TypeRef, value: &str, held: Held) -> String {
    let owned = matches!(held, Held::Owned);
    if !needs_widening(ty) && !holds_named(ty) {
        return if owned {
            value.to_string()
        } else {
            format!("{value}.to_owned()")
        };
    }
    let inner_held = if owned { Held::Owned } else { Held::Borrowed };
    let iterate = if owned { "into_iter" } else { "iter" };
    match ty {
        TypeRef::Named(name) if owned => format!("{name}::from({value})"),
        TypeRef::Named(name) => format!("{name}::from({value}.clone())"),
        TypeRef::Primitive(_) => {
            let deref = if owned { "" } else { "*" };
            format!("{deref}{value} as {}", frb_rust_type_inner(ty))
        }
        TypeRef::Duration => format!("{value}.as_millis().try_into().unwrap_or(i64::MAX)"),
        TypeRef::Optional(inner) => {
            let borrow = if matches!(held, Held::Borrowed) {
                ".as_ref()"
            } else {
                ""
            };
            format!("{value}{borrow}.map(|x| {})", to_frb(inner, "x", inner_held))
        }
        TypeRef::Vec(element) => format!(
            "{value}.{iterate}().map(|x| {}).collect::<Vec<_>>()",
            to_frb(element, "x", inner_held)
        ),
        TypeRef::Map(key, item) => format!(
            "{value}.{iterate}().map(|(k, v)| ({}, {})).collect::<std::collections::HashMap<_, _>>()",
            to_frb(key, "k", inner_held),
            to_frb(item, "v", inner_held)
        ),
        _ => value.to_string(),
    }
}

/// The expression turning the core map key `k` into the one FRB carries.
pub(super) fn map_key_to_frb(key: &TypeRef) -> &'static str {
    match key {
        TypeRef::Primitive(prim) if frb_widens_primitive(prim) => "k as _",
        _ => "k.into()",
    }
}

/// The expression turning the FRB map key `k` into the core one, range-checked for `name`.
pub(super) fn map_key_to_core(key: &TypeRef, name: &str) -> String {
    match key {
        TypeRef::Primitive(prim) if frb_widens_primitive(prim) => from_frb_cast("k", prim, name, "_"),
        _ => "k.into()".to_string(),
    }
}

/// Whether `ty` is a vector of integers or floats that FRB carries as a wider type.
pub(super) fn is_widened_primitive_vec(ty: &TypeRef) -> bool {
    matches!(ty, TypeRef::Vec(element)
        if matches!(element.as_ref(), TypeRef::Primitive(prim) if frb_widens_primitive(prim)))
}

/// Build the call-site expression for a single parameter. The IR's
/// `original_type` field carries the Rust type the source function expects;
/// when present, we cast/convert the FRB-widened parameter to match.
pub(crate) fn dart_call_arg(p: &ParamDef) -> String {
    dart_call_arg_checked(p, false)
}

pub(crate) fn dart_call_arg_checked(p: &ParamDef, checked: bool) -> String {
    let name = &p.name;
    let original = p.original_type.as_deref().unwrap_or("");
    let stripped_orig = original
        .trim()
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim();

    if !stripped_orig.is_empty() && stripped_orig.starts_with("Vec(") && stripped_orig.contains("Named(\"(") {
        let tuple_inner = stripped_orig
            .find("Named(\"(")
            .and_then(|start| {
                let rest = &stripped_orig[start + 8..];
                rest.find(")\")")
                    .map(|end| rest[..end].trim_end_matches(')').to_string())
            })
            .unwrap_or_default();
        if tuple_inner.starts_with("PathBuf,") || tuple_inner.starts_with("PathBuf ,") {
            return format!("{name}.into_iter().map(|p| (std::path::PathBuf::from(p), None)).collect::<Vec<_>>()");
        }
        if tuple_inner.starts_with("Vec<u8>,") || tuple_inner.starts_with("Vec<u8> ,") {
            return format!(
                "{{ let _ = {name}; compile_error!(\"alef cannot bridge Vec<(Vec<u8>, ...)> through Dart FRB; configure dart.exclude_functions for this item\") }}"
            );
        }
    }

    if matches!(p.ty, TypeRef::Path) {
        if p.optional {
            if p.is_ref {
                return format!("{name}.as_ref().map(std::path::Path::new)");
            }
            return format!("{name}.map(std::path::PathBuf::from)");
        }
        if p.is_ref {
            return format!("std::path::Path::new(&{name})");
        }
        return format!("std::path::PathBuf::from({name})");
    }

    if let Some(converted) = duration_call_arg(p)
        .or_else(|| nested_call_arg(p))
        .or_else(|| text_call_arg(p))
    {
        return converted;
    }

    if let TypeRef::Primitive(prim) = &p.ty {
        let target = primitive_name(prim);
        if frb_widens_primitive(prim) {
            if checked
                && matches!(
                    prim,
                    PrimitiveType::U8
                        | PrimitiveType::U16
                        | PrimitiveType::U32
                        | PrimitiveType::U64
                        | PrimitiveType::Usize
                )
            {
                let conversion = format!(
                    "{target}::try_from(v).map_err(|_| \"parameter '{}' must be between 0 and {target}::MAX\".to_string())",
                    p.name
                );
                if p.optional {
                    return format!("{name}.map(|v| {conversion}).transpose()?");
                }
                return format!(
                    "{target}::try_from({name}).map_err(|_| \"parameter '{name}' must be between 0 and {target}::MAX\".to_string())?"
                );
            }
            if p.optional {
                return format!("{name}.map(|v| {})", from_frb_cast("v", prim, name, target));
            }
            let cast = from_frb_cast(name, prim, name, target);
            return match (p.is_ref, frb_narrows_integer(prim)) {
                (true, true) => format!("&{cast}"),
                (true, false) => format!("&({cast})"),
                (false, _) => cast,
            };
        }
    }

    if let TypeRef::Vec(inner) = &p.ty
        && let TypeRef::Primitive(prim) = inner.as_ref()
    {
        let target = primitive_name(prim);
        if frb_widens_primitive(prim) {
            let owned = from_frb_cast("x", prim, name, target);
            let borrowed = from_frb_cast("*x", prim, name, target);
            if p.optional {
                if p.is_ref {
                    return format!(
                        "{name}.as_ref().map(|v| v.iter().map(|x| {borrowed}).collect::<Vec<_>>()).as_deref()"
                    );
                }
                return format!("{name}.map(|v| v.into_iter().map(|x| {owned}).collect::<Vec<_>>())");
            }
            if p.is_ref {
                return format!("{name}.iter().map(|x| {borrowed}).collect::<Vec<_>>().as_slice()");
            }
            return format!("{name}.into_iter().map(|x| {owned}).collect::<Vec<_>>()");
        }
    }

    if p.is_ref
        && p.vec_inner_is_ref
        && matches!(p.ty, TypeRef::Vec(ref inner) if matches!(inner.as_ref(), TypeRef::String))
    {
        return format!("&{name}.iter().map(|s| s.as_str()).collect::<Vec<_>>()");
    }

    if matches!(p.ty, TypeRef::Bytes) && p.core_wrapper == CoreWrapper::Bytes {
        return core_bytes_from_owned(name, p.optional, p.is_ref);
    }

    if !p.is_ref {
        return name.clone();
    }

    match (&p.ty, p.optional) {
        (TypeRef::Bytes, false) => format!("&{name}"),
        (TypeRef::Bytes, true) => format!("{name}.as_deref()"),
        (TypeRef::String | TypeRef::Char, false) => format!("&{name}"),
        (TypeRef::String | TypeRef::Char, true) => format!("{name}.as_deref()"),
        (TypeRef::Vec(_), true) => format!("{name}.as_deref()"),
        _ => format!("&{name}"),
    }
}
