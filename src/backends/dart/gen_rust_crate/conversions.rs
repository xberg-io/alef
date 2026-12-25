use crate::codegen::generators::core_bytes_from_owned;
use crate::core::ir::CoreWrapper;
use crate::core::ir::{ParamDef, PrimitiveType, TypeRef};

/// Maps an IR `TypeRef` to the FRB-friendly Rust type string.
/// FRB keeps `u64` lossless as Dart BigInt; other integers widen to `i64`.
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

    if let Some(converted) = duration_call_arg(p) {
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
