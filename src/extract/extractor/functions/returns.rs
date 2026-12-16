use crate::core::ir::TypeRef;

use crate::extract::type_resolver;

/// Check if a return type is a future type (BoxFuture, Pin<Box<dyn Future>>, etc.)
/// and extract the inner output type plus optional error type.
///
/// Returns `Some((inner_type, error_type, original_type))` where `error_type` is `Some` when
/// the future's output is `Result<T, E>` (i.e. the future wraps a Result), and `original_type`
/// is the Rust source spelling of the payload after unwrapping `Result`.
///
/// `result_wrapping_aliases` contains names of type aliases (e.g. `"BoxFuture"`) whose
/// definition wraps the inner type in `Result<T>`. When the alias is used as
/// `BoxFuture<'_, T>` (T is NOT `Result`), we still mark `is_result=true` because the
/// typedef internally wraps `Result<T>`. ~keep
pub(crate) fn unwrap_future_return(
    output: &syn::ReturnType,
    result_wrapping_aliases: &ahash::AHashSet<String>,
) -> Option<(TypeRef, Option<String>, Option<String>)> {
    let ty = match output {
        syn::ReturnType::Type(_, ty) => ty,
        syn::ReturnType::Default => return None,
    };

    if let syn::Type::Path(type_path) = ty.as_ref()
        && let Some(seg) = type_path.path.segments.last()
    {
        let ident = seg.ident.to_string();
        match ident.as_str() {
            "BoxFuture" | "BoxStream" => {
                let (inner_type, error_type, original_type) = extract_future_inner_type(seg)?;
                if error_type.is_none() && result_wrapping_aliases.contains(&ident) {
                    return Some((inner_type, Some("Error".to_string()), original_type));
                }
                return Some((inner_type, error_type, original_type));
            }
            "Pin" => {
                return extract_pin_future_inner(seg);
            }
            _ => {}
        }
    }
    None
}

/// Resolve a syn type that may be `Result<T, E>`, returning `(inner_type, error_type, source)`.
///
/// If `ty` is `Result<T, E>`, returns `(resolved(T), Some(error_string), source(T))`.
/// Otherwise returns `(resolved(ty), None, source(ty))`.
fn resolve_possibly_result_type(ty: &syn::Type) -> (TypeRef, Option<String>, Option<String>) {
    let error_type = type_resolver::extract_result_error_type(ty);
    let inner = if let Some(unwrapped) = type_resolver::unwrap_result_type(ty) {
        unwrapped
    } else {
        ty
    };
    (
        type_resolver::resolve_type(inner),
        error_type,
        Some(type_resolver::type_to_string(inner)),
    )
}

/// Extract inner type from BoxFuture<'_, T> or BoxFuture<'_, Result<T, E>>.
///
/// Returns `(inner_type, error_type, source)` — `error_type` is `Some` when `T` is
/// `Result<T, E>`.
fn extract_future_inner_type(segment: &syn::PathSegment) -> Option<(TypeRef, Option<String>, Option<String>)> {
    if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
        for arg in &args.args {
            if let syn::GenericArgument::Type(ty) = arg {
                return Some(resolve_possibly_result_type(ty));
            }
        }
    }
    None
}

/// Extract inner type from Pin<Box<dyn Future<Output = T>>>.
///
/// Returns `(inner_type, error_type, source)` — `error_type` is `Some` when
/// `Output = Result<T, E>`.
fn extract_pin_future_inner(segment: &syn::PathSegment) -> Option<(TypeRef, Option<String>, Option<String>)> {
    if let syn::PathArguments::AngleBracketed(args) = &segment.arguments {
        for arg in &args.args {
            if let syn::GenericArgument::Type(syn::Type::Path(inner_path)) = arg
                && let Some(inner_seg) = inner_path.path.segments.last()
                && inner_seg.ident == "Box"
                && let syn::PathArguments::AngleBracketed(box_args) = &inner_seg.arguments
                && let Some(trait_obj) = find_box_trait_object(&box_args.args)
            {
                return extract_future_output_from_trait_obj(trait_obj);
            }
        }
    }
    None
}

/// Find the first `dyn Trait` argument among a `Box<...>`'s generic arguments.
fn find_box_trait_object(
    box_args: &syn::punctuated::Punctuated<syn::GenericArgument, syn::token::Comma>,
) -> Option<&syn::TypeTraitObject> {
    for box_arg in box_args {
        if let syn::GenericArgument::Type(syn::Type::TraitObject(trait_obj)) = box_arg {
            return Some(trait_obj);
        }
    }
    None
}

/// Extract Output type from `dyn Future<Output = T>`.
///
/// Returns `(inner_type, error_type, source)` — `error_type` is `Some` when
/// `Output = Result<T, E>`.
fn extract_future_output_from_trait_obj(
    trait_obj: &syn::TypeTraitObject,
) -> Option<(TypeRef, Option<String>, Option<String>)> {
    for bound in &trait_obj.bounds {
        if let syn::TypeParamBound::Trait(trait_bound) = bound
            && let Some(seg) = trait_bound.path.segments.last()
            && seg.ident == "Future"
            && let syn::PathArguments::AngleBracketed(args) = &seg.arguments
        {
            for arg in &args.args {
                if let syn::GenericArgument::AssocType(assoc) = arg
                    && assoc.ident == "Output"
                {
                    return Some(resolve_possibly_result_type(&assoc.ty));
                }
            }
        }
    }
    None
}

/// Resolve the return type, extract error type, and detect reference returns.
///
/// Returns `(resolved_type, error_type, returns_ref, original_return_type)`.
/// `returns_ref` is true when the core return type (after Result unwrapping) is a
/// reference — e.g. `&T`, `Option<&str>`, `&[u8]`. Code generators use this flag
/// to insert `.clone()` before type conversion in delegation code.
/// `original_return_type` is the Rust source spelling of the payload type after `Result`
/// unwrapping, kept so the Rust reference page can restore generics and wrappers that
/// `resolve_type` lowers away without affecting any binding language.
pub(crate) fn resolve_return_type(output: &syn::ReturnType) -> (TypeRef, Option<String>, bool, Option<String>) {
    match output {
        syn::ReturnType::Default => (TypeRef::Unit, None, false, None),
        syn::ReturnType::Type(_, ty) => {
            let error_type = type_resolver::extract_result_error_type(ty);
            let inner_ty = if let Some(inner) = type_resolver::unwrap_result_type(ty) {
                inner
            } else {
                ty.as_ref()
            };
            let unwrapped = unwrap_smart_pointer(inner_ty);
            let returns_ref = syn_type_contains_ref(unwrapped) || is_cow_named_return(inner_ty);
            let resolved = type_resolver::resolve_type(inner_ty);
            let original_return_type = type_resolver::type_to_string(inner_ty);
            (resolved, error_type, returns_ref, Some(original_return_type))
        }
    }
}

/// Unwrap Box<T>, Arc<T>, Rc<T> wrappers to get the inner syn::Type.
fn unwrap_smart_pointer(ty: &syn::Type) -> &syn::Type {
    if let syn::Type::Path(type_path) = ty
        && let Some(segment) = type_path.path.segments.last()
    {
        let ident = segment.ident.to_string();
        if matches!(ident.as_str(), "Box" | "Arc" | "Rc")
            && let syn::PathArguments::AngleBracketed(args) = &segment.arguments
        {
            for arg in &args.args {
                if let syn::GenericArgument::Type(inner) = arg {
                    return inner;
                }
            }
        }
    }
    ty
}

/// Check if a syn::Type is or contains a reference.
///
/// Detects: `&T`, `Option<&T>`, `Vec<&T>`, etc.
fn syn_type_contains_ref(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(_) => true,
        syn::Type::Path(type_path) => {
            if let Some(segment) = type_path.path.segments.last()
                && let syn::PathArguments::AngleBracketed(args) = &segment.arguments
            {
                return args.args.iter().any(|arg| {
                    if let syn::GenericArgument::Type(inner) = arg {
                        syn_type_contains_ref(inner)
                    } else {
                        false
                    }
                });
            }
            false
        }
        _ => false,
    }
}

/// Check if a method's return type is `Cow<'_, T>`.
///
/// `Result` and `Option` wrappers are peeled first, so `Option<Cow<'_, str>>` and
/// `Result<Option<Cow<'_, str>>, E>` are detected exactly like a bare `Cow`.
pub(super) fn detect_cow_return(output: &syn::ReturnType) -> bool {
    if let syn::ReturnType::Type(_, ty) = output {
        is_cow_return(unwrap_result_and_option(ty))
    } else {
        false
    }
}

/// Peel any `Result<T, E>` and `Option<T>` layers until the payload type is reached.
fn unwrap_result_and_option(mut ty: &syn::Type) -> &syn::Type {
    loop {
        if let Some(inner) = type_resolver::unwrap_result_type(ty) {
            ty = inner;
        } else if let Some(inner) = unwrap_option_type(ty) {
            ty = inner;
        } else {
            return ty;
        }
    }
}

/// Return the payload type of `Option<T>`, or `None` for any other type.
fn unwrap_option_type(ty: &syn::Type) -> Option<&syn::Type> {
    let syn::Type::Path(type_path) = ty else {
        return None;
    };
    let segment = type_path.path.segments.last()?;
    if segment.ident != "Option" {
        return None;
    }
    let syn::PathArguments::AngleBracketed(args) = &segment.arguments else {
        return None;
    };
    args.args.iter().find_map(|arg| match arg {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    })
}

fn is_cow_return(ty: &syn::Type) -> bool {
    matches!(ty, syn::Type::Path(type_path) if type_path.path.segments.last().is_some_and(|segment| segment.ident == "Cow"))
}

/// Check if a type is `Cow<'_, T>` where T is a named (struct/enum) type.
///
/// Returns true for `Cow<'_, MyStruct>` but false for `Cow<'_, str>` (→ String)
/// or `Cow<'_, [u8]>` (→ Bytes). Used so codegen can emit `.into_owned()`.
fn is_cow_named_return(ty: &syn::Type) -> bool {
    if let syn::Type::Path(type_path) = ty
        && let Some(segment) = type_path.path.segments.last()
        && segment.ident == "Cow"
        && let syn::PathArguments::AngleBracketed(args) = &segment.arguments
    {
        for arg in &args.args {
            if let syn::GenericArgument::Type(inner) = arg
                && let Some(verdict) = cow_named_inner_verdict(inner)
            {
                return verdict;
            }
        }
    }
    false
}

/// Verdict for a `Cow<'_, T>`'s inner type `T`: `true` when `T` is a named type,
/// `false` for `str`/slice types, or `None` when `T` is an empty path (no verdict).
fn cow_named_inner_verdict(inner: &syn::Type) -> Option<bool> {
    match inner {
        syn::Type::Path(p) => p.path.segments.last().map(|seg| seg.ident != "str"),
        syn::Type::Slice(_) => Some(false),
        _ => Some(true),
    }
}

#[cfg(test)]
mod tests {
    use super::detect_cow_return;

    fn output(ty: &str) -> syn::ReturnType {
        syn::ReturnType::Type(Default::default(), Box::new(syn::parse_str(ty).unwrap()))
    }

    #[test]
    fn detects_bare_and_nested_cow_returns() {
        for ty in [
            "Cow<'_, str>",
            "Option<Cow<'_, str>>",
            "Result<Cow<'_, str>, Error>",
            "Result<Option<Cow<'_, str>>, Error>",
            "Option<Result<Cow<'_, str>, Error>>",
            "Option<Cow<'_, [u8]>>",
            "Option<Cow<'_, Widget>>",
        ] {
            assert!(detect_cow_return(&output(ty)), "`{ty}` returns a Cow");
        }
    }

    #[test]
    fn ignores_owned_and_borrowed_non_cow_returns() {
        for ty in [
            "String",
            "Option<String>",
            "Result<Option<String>, Error>",
            "Option<&str>",
            "&str",
            "Option<Widget>",
        ] {
            assert!(!detect_cow_return(&output(ty)), "`{ty}` does not return a Cow");
        }
    }

    #[test]
    fn default_return_type_is_not_a_cow() {
        assert!(!detect_cow_return(&syn::ReturnType::Default));
    }
}
