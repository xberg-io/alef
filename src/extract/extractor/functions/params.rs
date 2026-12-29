use crate::core::ir::{ParamDef, ReceiverKind, TypeRef};

use crate::extract::type_resolver;

use super::super::helpers::unwrap_optional;

/// Detect the receiver kind from method inputs.
pub(crate) fn detect_receiver(
    inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>,
) -> (Option<ReceiverKind>, bool) {
    for input in inputs {
        if let syn::FnArg::Receiver(recv) = input {
            let kind = match &recv.kind {
                syn::ReceiverKind::Reference(_, _, mutability) => {
                    if mutability.is_some() {
                        ReceiverKind::RefMut
                    } else {
                        ReceiverKind::Ref
                    }
                }
                _ => ReceiverKind::Owned,
            };
            return (Some(kind), false);
        }
    }
    (None, true)
}

/// Returns `(map_is_ahash, map_key_is_cow, map_is_btree)` for a parameter type.
///
/// Inspects the raw `syn::Type` to detect:
/// - `map_is_ahash`: the outermost (possibly Option-wrapped, possibly &-wrapped) map container
///   is `AHashMap` rather than `HashMap`/`BTreeMap`/etc.
/// - `map_key_is_cow`: the map's first generic argument is `Cow<'_, str>` (or `Cow<'static, str>`).
/// - `map_is_btree`: the outermost map container is `BTreeMap`.
///
/// All flags default to `false` for non-map types.
fn detect_map_metadata(ty: &syn::Type) -> (bool, bool, bool) {
    let map_seg = find_map_segment(ty);
    let Some(seg) = map_seg else {
        return (false, false, false);
    };
    let ident = seg.ident.to_string();
    let map_is_ahash = ident == "AHashMap";
    let map_is_btree = ident == "BTreeMap";

    let map_key_is_cow = if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
        args.args
            .iter()
            .find_map(|a| {
                if let syn::GenericArgument::Type(syn::Type::Path(tp)) = a {
                    tp.path.segments.last().map(|s| s.ident == "Cow")
                } else {
                    None
                }
            })
            .unwrap_or(false)
    } else {
        false
    };

    (map_is_ahash, map_key_is_cow, map_is_btree)
}

/// Returns `true` when the parameter type (after peeling Option/& wrappers) is `Cow<'_, str>`.
///
/// Used to set `ParamDef::core_wrapper = CoreWrapper::Cow` so call-site codegen can insert
/// `.into()` / `.map(std::borrow::Cow::Owned)` when passing `String` to a `Cow<str>` parameter.
fn param_is_cow_str(ty: &syn::Type) -> bool {
    let inner = peel_option_and_ref(ty);
    if let syn::Type::Path(tp) = inner
        && let Some(seg) = tp.path.segments.last()
    {
        if seg.ident != "Cow" {
            return false;
        }
        if let syn::PathArguments::AngleBracketed(args) = &seg.arguments {
            return args.args.iter().any(|a| {
                if let syn::GenericArgument::Type(syn::Type::Path(p)) = a {
                    p.path.segments.last().map(|s| s.ident == "str").unwrap_or(false)
                } else {
                    false
                }
            });
        }
    }
    false
}

/// Peel one level of `Option<...>` or `&...` from a `syn::Type`.
fn peel_option_and_ref(ty: &syn::Type) -> &syn::Type {
    match ty {
        syn::Type::Reference(r) => r.elem.as_ref(),
        syn::Type::Path(tp) => {
            if let Some(seg) = tp.path.segments.last()
                && seg.ident == "Option"
                && let syn::PathArguments::AngleBracketed(ab) = &seg.arguments
            {
                for arg in &ab.args {
                    if let syn::GenericArgument::Type(inner) = arg {
                        return inner;
                    }
                }
            }
            ty
        }
        _ => ty,
    }
}

/// Recursively peel `Option<...>`, `&...`, and `Box<...>` wrappers until we reach a
/// `HashMap`/`AHashMap`/`BTreeMap`/etc. segment, or return `None`.
fn find_map_segment(ty: &syn::Type) -> Option<&syn::PathSegment> {
    match ty {
        syn::Type::Reference(r) => find_map_segment(&r.elem),
        syn::Type::Path(tp) => {
            let seg = tp.path.segments.last()?;
            let name = seg.ident.to_string();
            match name.as_str() {
                "HashMap" | "BTreeMap" | "AHashMap" | "IndexMap" | "FxHashMap" => Some(seg),
                "Option" | "Box" | "Arc" | "Rc" => find_map_segment_in_generic(seg),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Peel one generic argument from `seg` (e.g. the `T` in `Option<T>`) and recurse into it
/// looking for a map segment.
fn find_map_segment_in_generic(seg: &syn::PathSegment) -> Option<&syn::PathSegment> {
    let syn::PathArguments::AngleBracketed(ab) = &seg.arguments else {
        return None;
    };
    for arg in &ab.args {
        if let syn::GenericArgument::Type(inner) = arg {
            return find_map_segment(inner);
        }
    }
    None
}

/// Returns true when `ty` is `Option<&T>` — i.e., the outer type is `Option` and its
/// single generic argument is a reference (`&str`, `&[u8]`, `&Path`, etc.).
/// Used to set `is_ref = true` on optional params even though `&*pat_type.ty` is not a
/// reference (the outer type is `Option`, not `&`).
fn option_inner_is_ref(ty: &syn::Type) -> bool {
    if let syn::Type::Path(type_path) = ty
        && let Some(seg) = type_path.path.segments.last()
        && seg.ident == "Option"
        && let Some(inner) = type_resolver::extract_single_generic_arg_syn(seg)
    {
        return matches!(*inner, syn::Type::Reference(_));
    }
    false
}

/// Detect `&mut T` or `Option<&mut T>` parameters.
fn is_mut_ref(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(r) => r.mutability.is_some(),
        syn::Type::Path(type_path) => {
            if let Some(seg) = type_path.path.segments.last()
                && seg.ident == "Option"
                && let Some(inner) = type_resolver::extract_single_generic_arg_syn(seg)
                && let syn::Type::Reference(r) = &*inner
            {
                return r.mutability.is_some();
            }
            false
        }
        _ => false,
    }
}

/// Check if a TypeRef is a tuple type.
fn is_tuple_type(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(n) => n.starts_with('('),
        TypeRef::Vec(inner) => is_tuple_type(inner),
        TypeRef::Optional(inner) => is_tuple_type(inner),
        _ => false,
    }
}

/// True if `ty` is `&[&T]`, `Vec<&T>`, `Option<&[&T]>`, `Option<Vec<&T>>`, or `&Vec<&T>`.
/// FFI codegen uses this to emit a `Vec<&T>` intermediate when calling the core function
/// (since `&Vec<T>` coerces to `&[T]`, not `&[&T]`). ~keep
fn vec_inner_is_ref(ty: &syn::Type) -> bool {
    let deref_ty = if let syn::Type::Reference(r) = ty {
        r.elem.as_ref()
    } else {
        ty
    };

    let mut to_check = if let syn::Type::Path(type_path) = deref_ty {
        if let Some(seg) = type_path.path.segments.last() {
            if seg.ident == "Option" {
                if let Some(inner) = type_resolver::extract_single_generic_arg_syn(seg) {
                    inner
                } else {
                    return false;
                }
            } else {
                Box::new(deref_ty.clone())
            }
        } else {
            return false;
        }
    } else {
        Box::new(deref_ty.clone())
    };

    // `Option<&[&str]>` borrows the slice inside the `Option`. ~keep
    if let syn::Type::Reference(r) = to_check.as_ref() {
        to_check = r.elem.clone();
    }

    match to_check.as_ref() {
        syn::Type::Slice(slice) => matches!(*slice.elem, syn::Type::Reference(_)),
        syn::Type::Path(type_path) => {
            if let Some(seg) = type_path.path.segments.last() {
                if seg.ident == "Vec" {
                    if let Some(elem_type) = type_resolver::extract_single_generic_arg_syn(seg) {
                        matches!(*elem_type, syn::Type::Reference(_))
                    } else {
                        false
                    }
                } else {
                    false
                }
            } else {
                false
            }
        }
        _ => false,
    }
}

fn contains_impl_trait(ty: &syn::Type) -> bool {
    use syn::visit::Visit;
    struct ImplTraits(bool);
    impl<'ast> Visit<'ast> for ImplTraits {
        fn visit_type_impl_trait(&mut self, _: &'ast syn::TypeImplTrait) {
            self.0 = true;
        }
    }
    let mut visitor = ImplTraits(false);
    visitor.visit_type(ty);
    visitor.0
}

fn compact_type_text(text: &str) -> String {
    text.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Whether `ty` is a plain `Path`/`PathBuf` spelling (possibly behind references) rather than a
/// wrapper such as `Arc<PathBuf>` or `Box<PathBuf>` that resolves to the same `TypeRef::Path`.
fn is_plain_path_form(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(reference) => is_plain_path_form(&reference.elem),
        syn::Type::Paren(paren) => is_plain_path_form(&paren.elem),
        syn::Type::Group(group) => is_plain_path_form(&group.elem),
        syn::Type::Path(type_path) => type_path.path.segments.last().is_some_and(|segment| {
            matches!(segment.ident.to_string().as_str(), "Path" | "PathBuf") && segment.arguments.is_empty()
        }),
        _ => false,
    }
}

/// Whether resolving `source` to `resolved` dropped source spelling the Rust reference page needs.
///
/// `impl Trait` loses its bounds and generic arguments, while wrappers such as `bytes::Bytes`
/// and `Arc<Vec<u8>>` lower to the same IR `TypeRef` as `Vec<u8>`. Comparing the source spelling
/// against the resolved IR display catches every such lowering without needing a source-to-IR
/// round trip. Plain `Path`/`PathBuf` spellings are excluded because their qualified form predates
/// this provenance and is covered by the existing standard-type test; pointer wrappers around
/// them (`Arc<PathBuf>`, `Box<PathBuf>`) must still record what lowering dropped. ~keep
fn resolution_is_lossy(source: &syn::Type, resolved: &TypeRef) -> bool {
    if contains_impl_trait(source) {
        return true;
    }
    if matches!(resolved, TypeRef::Path) && is_plain_path_form(source) {
        return false;
    }
    compact_type_text(&type_resolver::type_to_string(source)) != compact_type_text(&resolved.rust_source_display())
}

/// Whether the parameter is `&bytes::Bytes` or `Option<&bytes::Bytes>`, which the wrapper detection
/// does not see through the reference. ~keep
fn borrows_bytes(ty: &syn::Type) -> bool {
    let inner = match ty {
        syn::Type::Path(type_path) => type_path
            .path
            .segments
            .last()
            .filter(|segment| segment.ident == "Option")
            .and_then(type_resolver::extract_single_generic_arg_syn),
        _ => None,
    };
    matches!(inner.as_deref().unwrap_or(ty), syn::Type::Reference(reference)
        if super::super::helpers::detect_core_wrapper(&reference.elem) == crate::core::ir::CoreWrapper::Bytes)
}

/// Extract function/method parameters, skipping `self` receivers.
pub(crate) fn extract_params(inputs: &syn::punctuated::Punctuated<syn::FnArg, syn::token::Comma>) -> Vec<ParamDef> {
    inputs
        .iter()
        .filter_map(|arg| {
            if let syn::FnArg::Typed(pat_type) = arg {
                let name = match &*pat_type.pat {
                    syn::Pat::Ident(ident) => ident.ident.to_string(),
                    _ => "_".to_string(),
                };
                let is_ref = matches!(&*pat_type.ty, syn::Type::Reference(_)) || option_inner_is_ref(&pat_type.ty);
                let is_mut = is_mut_ref(&pat_type.ty);
                let resolved = type_resolver::resolve_type(&pat_type.ty);

                let (map_is_ahash, map_key_is_cow, map_is_btree) = detect_map_metadata(&pat_type.ty);

                let core_wrapper = if param_is_cow_str(&pat_type.ty) {
                    crate::core::ir::CoreWrapper::Cow
                } else if borrows_bytes(&pat_type.ty) {
                    crate::core::ir::CoreWrapper::Bytes
                } else {
                    super::super::helpers::detect_core_wrapper(&pat_type.ty)
                };

                let sanitized = is_tuple_type(&resolved);

                let original_type = if sanitized || resolution_is_lossy(&pat_type.ty, &resolved) {
                    Some(type_resolver::type_to_string(&pat_type.ty))
                } else {
                    None
                };

                let (ty, optional) = unwrap_optional(resolved);
                Some(ParamDef {
                    name,
                    ty,
                    optional,
                    default: None,
                    sanitized,
                    typed_default: None,
                    is_ref,
                    is_mut,
                    newtype_wrapper: None,
                    original_type,
                    map_is_ahash,
                    map_key_is_cow,
                    vec_inner_is_ref: vec_inner_is_ref(&pat_type.ty),
                    map_is_btree,
                    core_wrapper,
                })
            } else {
                None
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::extract_params;
    use crate::core::ir::{CoreWrapper, TypeRef};

    #[test]
    fn preserves_qualified_paths_for_required_optional_and_borrowed_named_parameters() {
        let item: syn::ItemFn = syn::parse_quote! {
            fn choose(
                required: two::Policy,
                optional: Option<two::Policy>,
                borrowed: &two::Policy,
            ) {}
        };

        let params = extract_params(&item.sig.inputs);
        assert_eq!(params[0].original_type.as_deref(), Some("two::Policy"));
        assert_eq!(params[1].original_type.as_deref(), Some("Option<two::Policy>"));
        assert!(params[1].optional);
        assert_eq!(params[2].original_type.as_deref(), Some("&two::Policy"));
        assert!(params[2].is_ref);
    }

    #[test]
    fn preserves_qualified_paths_inside_vectors_and_maps() {
        let item: syn::ItemFn = syn::parse_quote! {
            fn choose(
                policies: Vec<two::Policy>,
                by_name: std::collections::HashMap<String, two::Policy>,
            ) {}
        };

        let params = extract_params(&item.sig.inputs);
        assert_eq!(params[0].original_type.as_deref(), Some("Vec<two::Policy>"));
        assert_eq!(
            params[1].original_type.as_deref(),
            Some("std::collections::HashMap<String,two::Policy>")
        );
    }

    #[test]
    fn qualified_standard_types_do_not_enter_named_type_provenance() {
        let item: syn::ItemFn = syn::parse_quote! {
            fn read(path: &std::path::Path, value: serde_json::Value) {}
        };

        let params = extract_params(&item.sig.inputs);
        assert_eq!(params[0].original_type, None);
        assert_eq!(params[1].original_type, None);
    }

    #[test]
    fn preserves_named_reference_placement_before_lossy_type_resolution() {
        let item: syn::ItemFn = syn::parse_quote! {
            fn borrow(outer: &Option<Wide>, inner: Option<&Wide>, nested: Vec<Option<&Wide>>) {}
        };
        let params = extract_params(&item.sig.inputs);
        assert_eq!(params[0].original_type.as_deref(), Some("&Option<Wide>"));
        assert_eq!(params[1].original_type.as_deref(), Some("Option<&Wide>"));
        assert_eq!(params[2].original_type.as_deref(), Some("Vec<Option<&Wide>>"));
        assert!(params[0].is_ref && params[0].optional);
        assert!(params[1].is_ref && params[1].optional);
    }

    #[test]
    fn preserves_source_types_for_lossy_impl_trait_and_bytes_parameter_resolution() {
        let item: syn::ItemFn = syn::parse_quote! {
            fn process(
                on_item: impl FnMut(ExtractionResult) + Send + 'static,
                image_bytes: bytes::Bytes,
                shared: Arc<Vec<u8>>,
                raw: Vec<u8>,
            ) {}
        };

        let params = extract_params(&item.sig.inputs);
        assert_eq!(params[0].ty, TypeRef::Named("FnMut".into()));
        assert_eq!(
            params[0].original_type.as_deref(),
            Some("impl FnMut(ExtractionResult) + Send + 'static"),
            "impl Trait lowers to its first bound, so the source spelling must be recorded"
        );
        assert_eq!(params[1].ty, TypeRef::Bytes);
        assert_eq!(
            params[1].original_type.as_deref(),
            Some("bytes::Bytes"),
            "bytes::Bytes lowers to TypeRef::Bytes just like Vec<u8>"
        );
        assert_eq!(params[2].ty, TypeRef::Bytes);
        assert_eq!(
            params[2].original_type.as_deref(),
            Some("Arc<Vec<u8>>"),
            "a pointer wrapper around Vec<u8> lowers to TypeRef::Bytes and loses Arc"
        );
        assert_eq!(params[3].ty, TypeRef::Bytes);
        assert_eq!(
            params[3].original_type, None,
            "canonical Vec<u8> already renders faithfully and carries no lossy provenance"
        );
    }

    #[test]
    fn preserves_arc_and_arc_mutex_parameter_wrappers() {
        let item: syn::ItemFn = syn::parse_quote! {
            fn register(
                provider: std::sync::Arc<dyn WorkflowHost>,
                visitor: std::sync::Arc<std::sync::Mutex<dyn Visitor>>,
            ) {}
        };

        let params = extract_params(&item.sig.inputs);
        assert_eq!(params[0].core_wrapper, CoreWrapper::Arc);
        assert_eq!(params[1].core_wrapper, CoreWrapper::ArcMutex);
    }

    #[test]
    fn preserves_pointer_wrappers_around_paths_but_not_plain_paths() {
        let item: syn::ItemFn = syn::parse_quote! {
            fn paths(
                plain: &Path,
                owned: PathBuf,
                qualified: &std::path::Path,
                shared: Arc<PathBuf>,
                boxed: Box<PathBuf>,
                boxed_path: Box<Path>,
            ) {}
        };

        let params = extract_params(&item.sig.inputs);
        assert_eq!(params[0].ty, TypeRef::Path);
        assert_eq!(params[0].original_type, None);
        assert_eq!(params[1].original_type, None);
        assert_eq!(params[2].original_type, None);
        assert_eq!(params[3].ty, TypeRef::Path);
        assert_eq!(params[3].original_type.as_deref(), Some("Arc<PathBuf>"));
        assert_eq!(params[4].ty, TypeRef::Path);
        assert_eq!(params[4].original_type.as_deref(), Some("Box<PathBuf>"));
        assert_eq!(params[5].ty, TypeRef::Path);
        assert_eq!(params[5].original_type.as_deref(), Some("Box<Path>"));
    }
}
