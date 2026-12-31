use crate::core::ir::{CoreWrapper, MethodDef, ParamDef, TypeRef};

use super::conversions::{
    Held, frb_narrows_integer, frb_rust_type_inner, holds_named, needs_widening, primitive_name, to_frb,
};

/// Build the owned (non-ref) Rust type using original widths (not FRB-widened).
pub(super) fn owned_ty(ty: &TypeRef, src: &str, tp: &std::collections::HashMap<String, String>) -> String {
    match ty {
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::String | TypeRef::Char => "String".to_string(),
        TypeRef::Path => "std::path::PathBuf".to_string(),
        TypeRef::Primitive(prim) => primitive_name(prim).to_string(),
        TypeRef::Named(name) => match tp.get(name) {
            Some(path) => path.clone(),
            None => format!("{src}::{name}"),
        },
        TypeRef::Vec(inner) => format!("Vec<{}>", owned_ty(inner, src, tp)),
        TypeRef::Optional(inner) => format!("Option<{}>", owned_ty(inner, src, tp)),
        TypeRef::Map(k, v) => format!(
            "std::collections::HashMap<{}, {}>",
            owned_ty(k, src, tp),
            owned_ty(v, src, tp)
        ),
        TypeRef::Unit => "()".to_string(),
        TypeRef::Json => "String".to_string(),
        TypeRef::Duration => "std::time::Duration".to_string(),
    }
}

/// Build the parameter type for the `impl Trait` method signature — must match
/// the original trait exactly (ref, mut-ref, original primitive widths).
///
pub(super) fn trait_impl_param_type(
    p: &ParamDef,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    lifetime_type_names: &std::collections::HashSet<String>,
) -> String {
    if p.is_ref {
        let base = match &p.ty {
            TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => {
                if p.is_mut {
                    "&mut bytes::Bytes".to_string()
                } else {
                    "&bytes::Bytes".to_string()
                }
            }
            TypeRef::Json => {
                if p.is_mut {
                    "&mut serde_json::Value".to_string()
                } else {
                    "&serde_json::Value".to_string()
                }
            }
            TypeRef::Bytes => {
                if p.is_mut {
                    "&mut [u8]".to_string()
                } else {
                    "&[u8]".to_string()
                }
            }
            TypeRef::Vec(inner) => {
                let inner_ty = match inner.as_ref() {
                    TypeRef::Primitive(prim) => primitive_name(prim).to_string(),
                    TypeRef::Named(name) => match type_paths.get(name) {
                        Some(path) => path.clone(),
                        None => format!("{source_crate_name}::{name}"),
                    },
                    _ => frb_rust_type_inner(inner),
                };
                if p.is_mut {
                    format!("&mut [{inner_ty}]")
                } else {
                    format!("&[{inner_ty}]")
                }
            }
            TypeRef::String | TypeRef::Char => {
                if p.is_mut {
                    "&mut String".to_string()
                } else {
                    "&str".to_string()
                }
            }
            TypeRef::Path => {
                if p.is_mut {
                    "&mut std::path::Path".to_string()
                } else {
                    "&std::path::Path".to_string()
                }
            }
            TypeRef::Named(name) => {
                let base_path = match type_paths.get(name) {
                    Some(p) => p.clone(),
                    None => format!("{source_crate_name}::{name}"),
                };
                let ty_str = if lifetime_type_names.contains(name) {
                    format!("{base_path}<'_>")
                } else {
                    base_path
                };
                if p.is_mut {
                    format!("&mut {ty_str}")
                } else {
                    format!("&{ty_str}")
                }
            }
            _ => {
                let owned = owned_ty(&p.ty, source_crate_name, type_paths);
                if p.is_mut {
                    format!("&mut {owned}")
                } else {
                    format!("&{owned}")
                }
            }
        };
        if p.optional { format!("Option<{base}>") } else { base }
    } else {
        let owned = match &p.ty {
            TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => "bytes::Bytes".to_string(),
            TypeRef::Json => "serde_json::Value".to_string(),
            ty => owned_ty(ty, source_crate_name, type_paths),
        };
        if p.optional { format!("Option<{owned}>") } else { owned }
    }
}

/// Build the conversion expression that converts the parameter from its original
/// trait type to the FRB-friendly mirror type expected by the DartFnFuture closure.
/// Returns an empty string if no conversion is needed.
pub(super) fn trait_impl_param_conversion(
    p: &ParamDef,
    excluded_type_paths: &std::collections::BTreeMap<String, String>,
) -> String {
    let name = &p.name;
    if matches!(&p.ty, TypeRef::Json) || (matches!(&p.ty, TypeRef::Bytes) && p.core_wrapper == CoreWrapper::Bytes) {
        let convert = if matches!(&p.ty, TypeRef::Json) {
            "to_string"
        } else {
            "to_vec"
        };
        return if p.optional {
            format!("let {name} = {name}.map(|x| x.{convert}());")
        } else {
            format!("let {name} = {name}.{convert}();")
        };
    }
    if needs_widening(&p.ty) || holds_wrapped_mirror(p, excluded_type_paths) {
        return element_wise_param_conversion(p);
    }
    if p.is_ref {
        if p.optional {
            return match &p.ty {
                TypeRef::Bytes | TypeRef::Vec(_) => format!("let {name} = {name}.map(|x| x.to_vec());"),
                TypeRef::String | TypeRef::Char => format!("let {name} = {name}.map(|x| x.to_string());"),
                TypeRef::Path => format!("let {name} = {name}.map(|x| x.to_string_lossy().into_owned());"),
                TypeRef::Named(type_name) if excluded_type_paths.contains_key(type_name) => {
                    format!("let {name} = {name}.map(|x| x.clone());")
                }
                TypeRef::Named(type_name) => {
                    format!("let {name} = {name}.map(|x| {type_name}::from(x.clone()));")
                }
                _ => String::new(),
            };
        }
        match &p.ty {
            TypeRef::Bytes | TypeRef::Vec(_) => format!("let {name} = {name}.to_vec();"),
            TypeRef::String | TypeRef::Char => format!("let {name} = {name}.to_string();"),
            TypeRef::Path => format!("let {name} = {name}.to_string_lossy().into_owned();"),
            TypeRef::Named(type_name) if excluded_type_paths.contains_key(type_name) => {
                format!("let {name} = {name}.clone();")
            }
            TypeRef::Named(type_name) => {
                format!("let {name} = {type_name}::from({name}.clone());")
            }
            _ => String::new(),
        }
    } else {
        match &p.ty {
            TypeRef::Named(type_name) if excluded_type_paths.contains_key(type_name) => String::new(),
            TypeRef::Named(type_name) => {
                format!("let {name} = {type_name}::from({name});")
            }
            _ => String::new(),
        }
    }
}

/// Whether a parameter holds a mirrored type inside an option or a container. An excluded type has
/// no mirror, and crosses as its carrier.
fn holds_wrapped_mirror(p: &ParamDef, excluded_type_paths: &std::collections::BTreeMap<String, String>) -> bool {
    fn mirrored(ty: &TypeRef, excluded: &std::collections::BTreeMap<String, String>) -> bool {
        match ty {
            TypeRef::Named(name) => !excluded.contains_key(name),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => mirrored(inner, excluded),
            TypeRef::Map(key, value) => mirrored(key, excluded) || mirrored(value, excluded),
            _ => false,
        }
    }
    let bare = matches!(p.ty, TypeRef::Named(_)) && !p.optional;
    !bare && mirrored(&p.ty, excluded_type_paths)
}

/// Convert a trait parameter, however it is held, element by element to the types FRB carries.
fn element_wise_param_conversion(p: &ParamDef) -> String {
    let name = &p.name;
    let converted = match (p.optional, p.is_ref) {
        (false, false) => to_frb(&p.ty, name, Held::Owned),
        (false, true) => to_frb(&p.ty, name, Held::Borrowed),
        (true, is_ref) => {
            // An `Option<&T>` holds its reference already, as a by-reference return does.
            let held = if is_ref { Held::BorrowedReturn } else { Held::Owned };
            let ty = match &p.ty {
                TypeRef::Optional(inner) => inner.as_ref(),
                ty => ty,
            };
            format!("{name}.map(|v| {})", to_frb(ty, "v", held))
        }
    };
    format!("let {name} = {converted};")
}

/// Build a return-value conversion suffix to transform the FRB-friendly mirror return
/// value from the DartFnFuture closure back to the original trait return type.
/// Returns an empty string when no conversion is needed.
///
/// An integer the trait's type cannot hold must not panic in a callback: a fallible method returns
/// the error `error_constructor` builds, an infallible one the default.
pub(super) fn trait_impl_return_conversion(method: &MethodDef, error_constructor: &str) -> String {
    let ty = &method.return_type;
    if let Some(conversion) = core_value_return_conversion(ty, returns_core_bytes(method)) {
        return conversion;
    }
    if needs_nested_check(ty) {
        return nested_return_conversion(method, error_constructor);
    }
    if !matches!(ty, TypeRef::Named(_)) && holds_named(ty) {
        // No number to check: only the mirrored values change.
        return from_mirror(ty, "");
    }
    match ty {
        TypeRef::Primitive(prim) => {
            let orig = primitive_name(prim);
            let widened = frb_rust_type_inner(ty);
            if frb_narrows_integer(prim) {
                let conversion = ".try_into()";
                recover_range_error(method, orig, conversion, "std::num::TryFromIntError", error_constructor)
            } else if orig != widened {
                format!(" as {orig}")
            } else {
                String::new()
            }
        }
        TypeRef::Named(_) => ".into()".to_string(),
        TypeRef::Vec(inner) => {
            if let TypeRef::Vec(inner2) = inner.as_ref() {
                if let TypeRef::Primitive(prim) = inner2.as_ref() {
                    let orig = primitive_name(prim);
                    let widened = frb_rust_type_inner(inner2);
                    if frb_narrows_integer(prim) {
                        let conversion = format!(
                            ".into_iter().map(|v| v.into_iter().map({orig}::try_from)\
                             .collect::<Result<Vec<_>, _>>()).collect::<Result<Vec<_>, _>>()"
                        );
                        return recover_range_error(
                            method,
                            orig,
                            &conversion,
                            "std::num::TryFromIntError",
                            error_constructor,
                        );
                    }
                    if orig != widened {
                        return format!(
                            ".into_iter().map(|v| v.into_iter().map(|x| x as {orig}).collect()).collect::<Vec<_>>()"
                        );
                    }
                }
                return String::new();
            }
            if let TypeRef::Primitive(prim) = inner.as_ref() {
                let orig = primitive_name(prim);
                let widened = frb_rust_type_inner(inner);
                if frb_narrows_integer(prim) {
                    let conversion = format!(".into_iter().map({orig}::try_from).collect::<Result<Vec<_>, _>>()");
                    return recover_range_error(
                        method,
                        orig,
                        &conversion,
                        "std::num::TryFromIntError",
                        error_constructor,
                    );
                }
                if orig != widened {
                    return format!(".into_iter().map(|x| x as {orig}).collect::<Vec<_>>()");
                }
            }
            String::new()
        }
        _ => String::new(),
    }
}

/// `value`, mirrored values in options or containers, as the trait's types.
fn from_mirror(ty: &TypeRef, value: &str) -> String {
    if !holds_named(ty) {
        return value.to_string();
    }
    match ty {
        TypeRef::Named(_) => format!("{value}.into()"),
        TypeRef::Optional(inner) => format!("{value}.map(|x| {})", from_mirror(inner, "x")),
        TypeRef::Vec(element) => format!(
            "{value}.into_iter().map(|x| {}).collect::<Vec<_>>()",
            from_mirror(element, "x")
        ),
        TypeRef::Map(key, item) => format!(
            "{value}.into_iter().map(|(k, v)| ({}, {})).collect::<std::collections::HashMap<_, _>>()",
            from_mirror(key, "k"),
            from_mirror(item, "v")
        ),
        _ => value.to_string(),
    }
}

/// The range-checked conversion of a return shape `needs_nested_check` accepts.
fn nested_return_conversion(method: &MethodDef, error_constructor: &str) -> String {
    // With an empty value the check reads as a suffix, like every conversion here.
    let conversion = checked_from_frb(&method.return_type, "");
    let target = narrowed_target(&method.return_type).unwrap_or("number");
    let error = "std::num::TryFromIntError";
    recover_range_error(method, target, &conversion, error, error_constructor)
}

/// Whether the return shape is one the direct conversions do not reach: any widened shape but a
/// number, a vector of numbers or a vector of such vectors.
fn needs_nested_check(ty: &TypeRef) -> bool {
    let direct = match ty {
        TypeRef::Primitive(_) => true,
        TypeRef::Vec(element) => match element.as_ref() {
            TypeRef::Primitive(_) => true,
            TypeRef::Vec(row) => matches!(row.as_ref(), TypeRef::Primitive(_)),
            _ => false,
        },
        _ => false,
    };
    !direct && needs_widening(ty)
}

/// `value`, a callback result as FRB carries it, as a `Result` of the trait's type.
pub(super) fn checked_from_frb(ty: &TypeRef, value: &str) -> String {
    const OK: &str = "Ok::<_, std::num::TryFromIntError>";
    if let TypeRef::Named(_) = ty {
        return format!("{OK}({value}.into())");
    }
    if !needs_widening(ty) && !holds_named(ty) {
        return format!("{OK}({value})");
    }
    match ty {
        TypeRef::Primitive(prim) if frb_narrows_integer(prim) => {
            format!("{}::try_from({value})", primitive_name(prim))
        }
        TypeRef::Primitive(prim) => format!("{OK}({value} as {})", primitive_name(prim)),
        // A method call rather than `u64::try_from`, so it also reads as a suffix.
        TypeRef::Duration => format!("{value}.try_into().map(std::time::Duration::from_millis)"),
        TypeRef::Optional(inner) => format!("{value}.map(|x| {}).transpose()", checked_from_frb(inner, "x")),
        TypeRef::Vec(element) => format!(
            "{value}.into_iter().map(|x| {}).collect::<Result<Vec<_>, _>>()",
            checked_from_frb(element, "x")
        ),
        TypeRef::Map(key, item) => format!(
            "{value}.into_iter().map(|(k, v)| {OK}(({}?, {}?)))\
             .collect::<Result<std::collections::HashMap<_, _>, _>>()",
            checked_from_frb(key, "k"),
            checked_from_frb(item, "v")
        ),
        _ => format!("{OK}({value})"),
    }
}

/// What a range error names: the first integer type in `ty` that can be out of range.
fn narrowed_target(ty: &TypeRef) -> Option<&'static str> {
    match ty {
        TypeRef::Primitive(prim) if frb_narrows_integer(prim) => Some(primitive_name(prim)),
        TypeRef::Duration => Some("duration"),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => narrowed_target(inner),
        TypeRef::Map(key, item) => narrowed_target(key).or_else(|| narrowed_target(item)),
        _ => None,
    }
}

/// Finish the `Result`-valued `conversion` suffix of a range-checked return.
fn recover_range_error(
    method: &MethodDef,
    target: &str,
    conversion: &str,
    error: &str,
    error_constructor: &str,
) -> String {
    let message = format!("`{}` returned a value outside the valid {target} range", method.name);
    if method.error_type.is_some() {
        let constructed = error_constructor.replace("{msg}", &format!("String::from(\"{message}\")"));
        format!("{conversion}.map_err(|_: {error}| {constructed})?")
    } else {
        format!(
            "{conversion}.unwrap_or_else(|_: {error}| {{ tracing::warn!(\"{message}; returning default\"); \
             Default::default() }})"
        )
    }
}

/// Return the original Rust type for use in the `impl Trait` return position.
/// Uses the original primitive widths (not FRB-widened).
pub(super) fn trait_impl_return_type(
    method: &MethodDef,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    return_type_text(
        &method.return_type,
        returns_core_bytes(method),
        source_crate_name,
        type_paths,
    )
}

/// Whether the trait method's declared return type spells `bytes::Bytes`, which the IR lowers to the
/// same `TypeRef::Bytes` as `Vec<u8>`.
fn returns_core_bytes(method: &MethodDef) -> bool {
    method.original_return_type.as_deref().is_some_and(|original| {
        original
            .split(|c: char| !(c.is_alphanumeric() || c == '_'))
            .any(|token| token == "Bytes")
    })
}

/// Suffix converting a Dart callback's FRB-friendly value (`Vec<u8>`, JSON text) back to the
/// trait's `bytes::Bytes` or `serde_json::Value`, or `None` when the type carries neither.
fn core_value_return_conversion(ty: &TypeRef, core_bytes: bool) -> Option<String> {
    match ty {
        TypeRef::Bytes if core_bytes => Some(".into()".to_string()),
        TypeRef::Json => Some(
            ".parse::<serde_json::Value>().unwrap_or_else(|e| { \
             tracing::warn!(error = %e, \"host callback returned invalid JSON; substituting null\"); \
             serde_json::Value::Null })"
                .to_string(),
        ),
        TypeRef::Optional(inner) => core_value_return_conversion(inner, core_bytes)
            .map(|inner_conversion| format!(".map(|__v| __v{inner_conversion})")),
        TypeRef::Vec(inner) => core_value_return_conversion(inner, core_bytes)
            .map(|inner_conversion| format!(".into_iter().map(|__v| __v{inner_conversion}).collect::<Vec<_>>()")),
        _ => None,
    }
}

fn return_type_text(
    ty: &TypeRef,
    core_bytes: bool,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    match ty {
        TypeRef::Bytes if core_bytes => "bytes::Bytes".to_string(),
        TypeRef::Json => "serde_json::Value".to_string(),
        TypeRef::Primitive(prim) => primitive_name(prim).to_string(),
        TypeRef::Unit => "()".to_string(),
        TypeRef::String | TypeRef::Char => "String".to_string(),
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::Named(name) => match type_paths.get(name) {
            Some(path) => path.clone(),
            None => format!("{source_crate_name}::{name}"),
        },
        TypeRef::Vec(inner) => format!(
            "Vec<{}>",
            return_type_text(inner, core_bytes, source_crate_name, type_paths)
        ),
        TypeRef::Optional(inner) => {
            format!(
                "Option<{}>",
                return_type_text(inner, core_bytes, source_crate_name, type_paths)
            )
        }
        TypeRef::Map(k, v) => format!(
            "std::collections::HashMap<{}, {}>",
            return_type_text(k, core_bytes, source_crate_name, type_paths),
            return_type_text(v, core_bytes, source_crate_name, type_paths),
        ),
        TypeRef::Path => "std::path::PathBuf".to_string(),
        TypeRef::Duration => "std::time::Duration".to_string(),
    }
}
