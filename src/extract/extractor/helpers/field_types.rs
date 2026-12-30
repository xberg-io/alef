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

/// Whether `ty` holds a `&'static` borrow anywhere, containers included (before resolution).
///
/// Resolution drops the reference, so an owned value of the resolved type cannot fill such a field.
pub(crate) fn holds_static_borrow(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(reference) => {
            reference.lifetime.as_ref().is_some_and(|l| l.ident == "static") || holds_static_borrow(&reference.elem)
        }
        syn::Type::Group(group) => holds_static_borrow(&group.elem),
        syn::Type::Paren(paren) => holds_static_borrow(&paren.elem),
        syn::Type::Array(array) => holds_static_borrow(&array.elem),
        syn::Type::Slice(slice) => holds_static_borrow(&slice.elem),
        syn::Type::Tuple(tuple) => tuple.elems.iter().any(holds_static_borrow),
        syn::Type::Path(path) => path.path.segments.iter().any(|segment| match &segment.arguments {
            syn::PathArguments::AngleBracketed(arguments) => arguments.args.iter().any(|argument| match argument {
                syn::GenericArgument::Type(inner) => holds_static_borrow(inner),
                _ => false,
            }),
            _ => false,
        }),
        _ => false,
    }
}

/// Whether the declared type (before resolution) is one an argument of the resolved type can be
/// converted into: a plain type, a list or set of plain types, or one `Box`, `Arc` or `Cow`
/// around those, each optionally inside an `Option`. `Arc` elements are accepted only in a bare
/// `Vec`, the one place [`detect_vec_inner_core_wrapper`] records them.
///
/// Resolution erases every other wrapper, so this is the only place to tell them apart. ~keep
pub(crate) fn is_assignable_shape(ty: &syn::Type) -> bool {
    let ty = single_type_argument(ty, &["Option"]).unwrap_or(ty);
    if let Some(pointee) = single_type_argument(ty, &["Box", "Arc"]) {
        return is_unsized_text_or_bytes(pointee) || is_plain_type(pointee) || is_list_of_owned(pointee);
    }
    if let Some(borrowed) = single_type_argument(ty, &["Cow"]) {
        return is_unsized_text_or_bytes(borrowed);
    }
    is_plain_type(ty) || is_list_of_owned(ty) || is_vec_of_shared(ty)
}

fn is_list_of_owned(ty: &syn::Type) -> bool {
    const LISTS: [&str; 6] = ["Vec", "HashSet", "BTreeSet", "AHashSet", "IndexSet", "FxHashSet"];
    single_type_argument(ty, &LISTS).is_some_and(|element| {
        // These cross the bridge as JSON, which decodes into any owned shape.
        is_plain_type(element) || single_type_argument(element, &["Option", "Vec"]).is_some()
    })
}

fn is_vec_of_shared(ty: &syn::Type) -> bool {
    single_type_argument(ty, &["Vec"])
        .and_then(|element| single_type_argument(element, &["Arc"]))
        .is_some_and(|shared| is_unsized_text_or_bytes(shared) || is_plain_type(shared))
}

const MAPS: [&str; 5] = ["HashMap", "BTreeMap", "AHashMap", "IndexMap", "FxHashMap"];

/// A path without type arguments, or a map, which crosses the bridge as JSON.
fn is_plain_type(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Group(group) => is_plain_type(&group.elem),
        syn::Type::Paren(paren) => is_plain_type(&paren.elem),
        syn::Type::Path(path) if path.qself.is_none() => path.path.segments.last().is_some_and(|segment| {
            MAPS.iter().any(|map| segment.ident == map)
                || match &segment.arguments {
                    syn::PathArguments::None => true,
                    syn::PathArguments::AngleBracketed(arguments) => arguments
                        .args
                        .iter()
                        .all(|argument| matches!(argument, syn::GenericArgument::Lifetime(_))),
                    syn::PathArguments::Parenthesized(_) => false,
                }
        }),
        _ => false,
    }
}

fn is_unsized_text_or_bytes(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Path(path) => path.path.is_ident("str"),
        syn::Type::Slice(slice) => matches!(&*slice.elem, syn::Type::Path(element) if element.path.is_ident("u8")),
        _ => false,
    }
}

/// `T` of `Name<T>`, for a `Name` in `names` with exactly one type argument.
fn single_type_argument<'a>(ty: &'a syn::Type, names: &[&str]) -> Option<&'a syn::Type> {
    let path = match ty {
        syn::Type::Group(group) => return single_type_argument(&group.elem, names),
        syn::Type::Paren(paren) => return single_type_argument(&paren.elem, names),
        syn::Type::Path(path) => path,
        _ => return None,
    };
    let segment = path.path.segments.last()?;
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    let mut types = arguments.args.iter().filter_map(|argument| match argument {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    });
    let first = types.next()?;
    (types.next().is_none() && names.iter().any(|name| segment.ident == name)).then_some(first)
}

/// Whether a value inside `ty` sits behind anything: the type is more than `Option`, lists, sets
/// and maps around plain types (before resolution).
pub(crate) fn holds_wrapped_value(ty: &syn::Type) -> bool {
    const CONTAINERS: [&str; 7] = [
        "Option",
        "Vec",
        "HashSet",
        "BTreeSet",
        "AHashSet",
        "IndexSet",
        "FxHashSet",
    ];
    if let Some(inner) = single_type_argument(ty, &CONTAINERS) {
        return holds_wrapped_value(inner);
    }
    if let syn::Type::Path(path) = ty
        && let Some(segment) = path.path.segments.last()
        && MAPS.iter().any(|map| segment.ident == map)
        && let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments
    {
        return arguments.args.iter().any(|argument| match argument {
            syn::GenericArgument::Type(inner) => holds_wrapped_value(inner),
            _ => false,
        });
    }
    !is_plain_type(ty)
}

/// Whether `ty` holds a `Mutex`, `RwLock` or `Result` anywhere (before resolution).
pub(crate) fn holds_opaque_wrapper(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(reference) => holds_opaque_wrapper(&reference.elem),
        syn::Type::Group(group) => holds_opaque_wrapper(&group.elem),
        syn::Type::Paren(paren) => holds_opaque_wrapper(&paren.elem),
        syn::Type::Path(path) => path.path.segments.iter().any(|segment| {
            ["Mutex", "RwLock", "Result"]
                .iter()
                .any(|opaque| segment.ident == opaque)
                || matches!(&segment.arguments, syn::PathArguments::AngleBracketed(arguments)
                    if arguments.args.iter().any(|argument| matches!(argument,
                        syn::GenericArgument::Type(inner) if holds_opaque_wrapper(inner))))
        }),
        _ => false,
    }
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
                "Vec" => match &segment.arguments {
                    syn::PathArguments::AngleBracketed(args) if args.args.len() == 1 => {
                        matches!(
                            args.args.first(),
                            Some(syn::GenericArgument::Type(inner))
                                if core_field_type_is_modeled(inner)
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
