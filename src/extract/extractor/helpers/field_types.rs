use crate::core::ir::TypeRef;

use crate::extract::type_resolver;

/// Build the fully qualified rust_path for an item, taking into account
/// the accumulated module path.
pub(crate) fn build_rust_path(crate_name: &str, module_path: &str, name: &str) -> String {
    if module_path.is_empty() {
        format!("{crate_name}::{name}")
    } else {
        format!("{crate_name}::{module_path}::{name}")
    }
}

/// Check if a syn::Type is `Box<T>` or `Option<Box<T>>`.
pub(crate) fn syn_type_is_boxed(ty: &syn::Type) -> bool {
    if let syn::Type::Path(type_path) = ty
        && let Some(segment) = type_path.path.segments.last()
    {
        let ident = segment.ident.to_string();
        if ident == "Box"
            && let syn::PathArguments::AngleBracketed(args) = &segment.arguments
        {
            for arg in &args.args {
                if let syn::GenericArgument::Type(inner) = arg {
                    return !matches!(inner, syn::Type::TraitObject(_));
                }
            }
        } else if ident == "Option"
            && let syn::PathArguments::AngleBracketed(args) = &segment.arguments
        {
            for arg in &args.args {
                if let syn::GenericArgument::Type(inner) = arg {
                    return syn_type_is_boxed(inner);
                }
            }
        }
    }
    false
}

/// Extract the fully qualified Rust path for a field's type when it uses a multi-segment
/// neutral fixture crate names.
/// path (e.g., `crate::types::OutputFormat` → `sample_core::types::OutputFormat`).
/// Returns `None` for simple single-segment types like `OutputFormat` or primitives.
///
/// When `crate_name` is provided, `crate::` prefixes are resolved to the crate name
/// (e.g., `crate::types::OutputFormat` → `sample_core::types::OutputFormat`).
/// `super::` paths are still skipped since they require full module context.
pub(crate) fn extract_field_type_rust_path(ty: &syn::Type, crate_name: Option<&str>) -> Option<String> {
    let inner_ty = if let syn::Type::Path(type_path) = ty {
        if let Some(segment) = type_path.path.segments.last() {
            if segment.ident == "Option" {
                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                    args.args.iter().find_map(|arg| {
                        if let syn::GenericArgument::Type(inner) = arg {
                            Some(inner)
                        } else {
                            None
                        }
                    })
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };

    let check_ty = inner_ty.unwrap_or(ty);
    let arc_payload = arc_field_path_payload(check_ty);
    let check_ty = arc_payload.as_deref().unwrap_or(check_ty);

    let check_ty = if let syn::Type::Path(type_path) = check_ty {
        if let Some(segment) = type_path.path.segments.last() {
            if segment.ident == "Box" {
                if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
                    args.args
                        .iter()
                        .find_map(|arg| {
                            if let syn::GenericArgument::Type(inner) = arg {
                                Some(inner)
                            } else {
                                None
                            }
                        })
                        .unwrap_or(check_ty)
                } else {
                    check_ty
                }
            } else {
                check_ty
            }
        } else {
            check_ty
        }
    } else {
        check_ty
    };

    if let syn::Type::Path(type_path) = check_ty
        && type_path.path.segments.len() >= 2
    {
        let first_segment = type_path.path.segments[0].ident.to_string();
        if first_segment == "super" {
            return None;
        }
        if first_segment == "crate" {
            if let Some(name) = crate_name {
                let mut segments: Vec<String> = type_path.path.segments.iter().map(|s| s.ident.to_string()).collect();
                segments[0] = name.replace('-', "_").to_string();
                return Some(segments.join("::"));
            }
            return None;
        }
        let segments: Vec<String> = type_path.path.segments.iter().map(|s| s.ident.to_string()).collect();
        return Some(segments.join("::"));
    }
    None
}

fn arc_field_path_payload(ty: &syn::Type) -> Option<Box<syn::Type>> {
    let syn::Type::Path(path) = ty else {
        return None;
    };
    if path.qself.is_some() {
        return None;
    }
    let segment = path.path.segments.last().filter(|segment| segment.ident == "Arc")?;
    let inner = type_resolver::extract_single_generic_arg_syn(segment)?;
    let payload = if detect_core_wrapper(ty) == crate::core::ir::CoreWrapper::ArcMutex {
        let syn::Type::Path(lock) = inner.as_ref() else {
            return None;
        };
        if lock.qself.is_some() {
            return None;
        }
        lock.path
            .segments
            .last()
            .and_then(type_resolver::extract_single_generic_arg_syn)?
    } else {
        inner
    };
    let syn::Type::Path(leaf) = payload.as_ref() else {
        return None;
    };
    // A plain leaf cannot hide another ownership layer that CoreWrapper fails to record.
    if leaf.qself.is_some()
        || leaf
            .path
            .segments
            .iter()
            .any(|segment| !matches!(&segment.arguments, syn::PathArguments::None))
    {
        return None;
    }
    Some(payload)
}

/// Get the last segment ident of a type, unwrapping Option if present.
fn outermost_ident(ty: &syn::Type) -> Option<String> {
    if let syn::Type::Path(p) = ty
        && let Some(seg) = p.path.segments.last()
    {
        let ident = seg.ident.to_string();
        if ident == "Option"
            && let Some(inner) = type_resolver::extract_single_generic_arg_syn(seg)
        {
            return outermost_ident(&inner);
        }
        return Some(ident);
    }
    None
}

/// Detect a `&'static str` field, or an `Option` of one (before resolution).
///
/// The resolved type is a plain `String` either way, so this is the only place the IR learns that
/// the core field borrows its text. A conversion back to the core type needs a `'static` borrow,
/// not an owned `String`. ~keep
pub(crate) fn is_static_str_ref(ty: &syn::Type) -> bool {
    let inner = match ty {
        syn::Type::Path(p) => p
            .path
            .segments
            .last()
            .filter(|seg| seg.ident == "Option")
            .and_then(type_resolver::extract_single_generic_arg_syn),
        _ => None,
    };
    let probe: &syn::Type = inner.as_deref().unwrap_or(ty);
    matches!(
        probe,
        syn::Type::Reference(r)
            if r.lifetime.as_ref().is_some_and(|l| l.ident == "static")
                && matches!(&*r.elem, syn::Type::Path(e) if e.path.is_ident("str"))
    )
}

/// Detect if a syn::Type is wrapped in Cow, Arc, Arc<Mutex<T>>, Arc<RwLock<T>>, or Bytes
/// (before resolution).
///
/// Peeks through `Option<...>` so `Option<Arc<Mutex<T>>>` resolves the same as the
/// bare `Arc<Mutex<T>>` form. `Arc<dyn Trait>` is deliberately left as plain `Arc` —
/// trait objects have different ownership semantics and must not be collapsed into
/// `ArcMutex`. The `Mutex`/`RwLock` check uses last-segment matching, so both
/// `std::sync::Mutex` and `tokio::sync::Mutex` map to `CoreWrapper::ArcMutex`
/// (intentional — both share the same lock/unlock binding shape). ~keep
pub(crate) fn detect_core_wrapper(ty: &syn::Type) -> crate::core::ir::CoreWrapper {
    use crate::core::ir::CoreWrapper;

    let inner_ty: Option<Box<syn::Type>> = if let syn::Type::Path(p) = ty {
        p.path.segments.last().and_then(|seg| {
            if seg.ident == "Option" {
                type_resolver::extract_single_generic_arg_syn(seg)
            } else {
                None
            }
        })
    } else {
        None
    };
    let probe: &syn::Type = inner_ty.as_deref().unwrap_or(ty);

    if let syn::Type::Path(p) = probe
        && let Some(seg) = p.path.segments.last()
    {
        let ident = seg.ident.to_string();
        match ident.as_str() {
            "Cow" => return CoreWrapper::Cow,
            "Bytes" => return CoreWrapper::Bytes,
            "Box" => {
                if let Some(box_inner) = type_resolver::extract_single_generic_arg_syn(seg)
                    && let syn::Type::Path(inner_path) = &*box_inner
                    && let Some(inner_seg) = inner_path.path.segments.last()
                {
                    let inner_ident = inner_seg.ident.to_string();
                    if inner_ident == "str" {
                        return CoreWrapper::Box;
                    }
                }
            }
            "Arc" => {
                if let Some(arc_inner) = type_resolver::extract_single_generic_arg_syn(seg)
                    && let syn::Type::Path(inner_path) = &*arc_inner
                    && let Some(inner_seg) = inner_path.path.segments.last()
                {
                    let inner_ident = inner_seg.ident.to_string();
                    if inner_ident == "Mutex" || inner_ident == "RwLock" {
                        return CoreWrapper::ArcMutex;
                    }
                }
                return CoreWrapper::Arc;
            }
            _ => {}
        }
    }
    CoreWrapper::None
}

/// Detect if a Vec's inner type is wrapped in Arc (e.g., `Vec<Arc<T>>`).
pub(crate) fn detect_vec_inner_core_wrapper(ty: &syn::Type) -> crate::core::ir::CoreWrapper {
    use crate::core::ir::CoreWrapper;
    let check_ty = if let syn::Type::Path(p) = ty {
        if let Some(seg) = p.path.segments.last() {
            if seg.ident == "Option" {
                type_resolver::extract_single_generic_arg_syn(seg)
            } else {
                None
            }
        } else {
            None
        }
    } else {
        None
    };
    let ty_ref = check_ty.as_deref().unwrap_or(ty);

    if let syn::Type::Path(p) = ty_ref
        && let Some(seg) = p.path.segments.last()
        && seg.ident == "Vec"
        && let Some(vec_inner) = type_resolver::extract_single_generic_arg_syn(seg)
        && let Some(ident) = outermost_ident(&vec_inner)
        && ident == "Arc"
    {
        return CoreWrapper::Arc;
    }
    CoreWrapper::None
}

/// Detect if the field's resolved container is a set (`HashSet`, `BTreeSet`, `AHashSet`,
/// `IndexSet`, `FxHashSet`), peeking through `Option<...>`.
///
/// The resolver lowers a set to `TypeRef::Vec`, so only this pre-resolution probe can record
/// that the container is unordered and has no index accessor.
pub(crate) fn detect_is_set(ty: &syn::Type) -> bool {
    matches!(
        outermost_ident(ty).as_deref(),
        Some("HashSet" | "BTreeSet" | "AHashSet" | "IndexSet" | "FxHashSet")
    )
}

/// If the resolved type is `TypeRef::Optional(inner)`, unwrap it and mark as optional.
pub(crate) fn unwrap_optional(ty: TypeRef) -> (TypeRef, bool) {
    match ty {
        TypeRef::Optional(inner) => (*inner, true),
        other => (other, false),
    }
}

/// Whether a declared field's Rust type fits the field shapes the IR models exactly.
///
/// The binding-skipped field carry stores the core field value in its original Rust type, so a
/// type the parser only lowers to an inner leaf (e.g. `Mutex<T>`, `Rc<T>`, `&'a T`, arrays,
/// generic user types) would be reconstructed as the wrong type. Only primitives, the known
/// scalar leaves, `Option` (recursively), `Vec` of built-in leaves, and plain named paths qualify.
pub(crate) fn core_field_type_is_modeled(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Group(group) => core_field_type_is_modeled(&group.elem),
        syn::Type::Paren(paren) => core_field_type_is_modeled(&paren.elem),
        syn::Type::Path(type_path) if type_path.qself.is_none() => {
            let Some(segment) = type_path.path.segments.last() else {
                return false;
            };
            let ident = segment.ident.to_string();
            match ident.as_str() {
                "Option" => match &segment.arguments {
                    syn::PathArguments::AngleBracketed(args) if args.args.len() == 1 => {
                        matches!(
                            args.args.first(),
                            Some(syn::GenericArgument::Type(inner)) if core_field_type_is_modeled(inner)
                        )
                    }
                    _ => false,
                },
                // Legacy tuple newtypes nested inside `Vec<T>` lose their wrapper metadata during
                // `resolve_newtypes`, so a named element inside a vector cannot be reconstructed
                // from the IR. Only built-in scalar/vocabulary elements are safe here.
                "Vec" => match &segment.arguments {
                    syn::PathArguments::AngleBracketed(args) if args.args.len() == 1 => {
                        matches!(
                            args.args.first(),
                            Some(syn::GenericArgument::Type(inner))
                                if core_field_type_is_modeled(inner) && raw_type_has_no_named_path(inner)
                        )
                    }
                    _ => false,
                },
                "String" | "str" | "char" | "PathBuf" | "Path" | "Duration" | "bool" | "u8" | "u16" | "u32" | "u64"
                | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" | "f32" | "f64" => {
                    matches!(segment.arguments, syn::PathArguments::None)
                }
                _ => matches!(segment.arguments, syn::PathArguments::None),
            }
        }
        _ => false,
    }
}

/// Whether a raw declared type mentions only built-in modeled leaves (no user-named path).
fn raw_type_has_no_named_path(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Group(group) => raw_type_has_no_named_path(&group.elem),
        syn::Type::Paren(paren) => raw_type_has_no_named_path(&paren.elem),
        syn::Type::Path(type_path) if type_path.qself.is_none() => {
            let Some(segment) = type_path.path.segments.last() else {
                return false;
            };
            let ident = segment.ident.to_string();
            match ident.as_str() {
                "Option" | "Vec" => match &segment.arguments {
                    syn::PathArguments::AngleBracketed(args) if args.args.len() == 1 => matches!(
                        args.args.first(),
                        Some(syn::GenericArgument::Type(inner)) if raw_type_has_no_named_path(inner)
                    ),
                    _ => false,
                },
                "String" | "str" | "char" | "PathBuf" | "Path" | "Duration" | "bool" | "u8" | "u16" | "u32" | "u64"
                | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" | "f32" | "f64" => {
                    matches!(segment.arguments, syn::PathArguments::None)
                }
                _ => false,
            }
        }
        _ => false,
    }
}
