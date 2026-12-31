//! A binding receives `Vec<String>` for a core `&[String]` or `&[&str]` parameter. Every call-argument
//! builder lends it through [`str_slice_argument`], so no builder depends on a separate binding.

use crate::core::ir::{ParamDef, TypeRef};

/// How the source spells a borrowed parameter that a binding can lend.
struct Lending {
    /// The borrow is of a `Vec<T>` itself (`&Vec<T>`), not of a slice.
    borrows_vec: bool,
}

/// The [`Lending`] of a `&T`, `&[T]` or `&Vec<T>` parameter, optionally in `Option`, whose element
/// satisfies `element`. `None` for any other spelling (`&[&T]`, `&Box<T>`, `&Arc<T>`, `&Option<T>`,
/// `'static`), which lending an owned conversion cannot produce. IR without the source spelling
/// describes the plain form.
fn lending(param: &ParamDef, element: fn(&syn::Type) -> bool) -> Option<Lending> {
    if !param.is_ref || param.is_mut || param.sanitized || param.newtype_wrapper.is_some() {
        return None;
    }
    let is_vec = matches!(param.ty, TypeRef::Vec(_));
    let Some(source) = param.original_type.as_deref() else {
        return (!(is_vec
            && param.vec_inner_is_ref
            && matches!(&param.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)))))
        .then_some(Lending { borrows_vec: false });
    };
    let parsed = syn::parse_str::<syn::Type>(source).ok()?;
    let syn::Type::Reference(reference) = generic_argument(&parsed, "Option").unwrap_or(&parsed) else {
        return None;
    };
    if reference
        .lifetime
        .as_ref()
        .is_some_and(|lifetime| lifetime.ident == "static")
    {
        return None;
    }
    let (item, borrows_vec) = match reference.elem.as_ref() {
        syn::Type::Slice(slice) if is_vec => (slice.elem.as_ref(), false),
        target if is_vec => (generic_argument(target, "Vec")?, true),
        target => (target, false),
    };
    element(item).then_some(Lending { borrows_vec })
}

/// The type argument of `ty` when it is spelled `wrapper<T>`.
fn generic_argument<'a>(ty: &'a syn::Type, wrapper: &str) -> Option<&'a syn::Type> {
    let syn::Type::Path(path) = ty else { return None };
    let segment = path.path.segments.last().filter(|segment| segment.ident == wrapper)?;
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    arguments.args.iter().find_map(|argument| match argument {
        syn::GenericArgument::Type(inner) => Some(inner),
        _ => None,
    })
}

/// A path without generic arguments, such as `Doc` or `crate::Doc`.
fn is_plain_path(ty: &syn::Type) -> bool {
    matches!(ty, syn::Type::Path(path) if path.path.segments.iter().all(|segment| segment.arguments.is_empty()))
}

fn is_path_named(ty: &syn::Type, name: &str) -> bool {
    is_plain_path(ty)
        && matches!(ty, syn::Type::Path(path) if path.path.segments.last().is_some_and(|s| s.ident == name))
}

/// The referent of `ty` when it is a reference that does not demand `'static`.
fn local_referent(ty: &syn::Type) -> Option<&syn::Type> {
    let syn::Type::Reference(reference) = ty else {
        return None;
    };
    reference
        .lifetime
        .as_ref()
        .is_none_or(|lifetime| lifetime.ident != "static")
        .then_some(&reference.elem)
}

/// `String`, `&str` or `&String`.
fn is_string_element(ty: &syn::Type) -> bool {
    match local_referent(ty) {
        Some(referent) => is_path_named(referent, "str") || is_path_named(referent, "String"),
        None => is_path_named(ty, "String"),
    }
}

/// `char` or `&char`.
fn is_char_element(ty: &syn::Type) -> bool {
    is_path_named(local_referent(ty).unwrap_or(ty), "char")
}

/// Whether the source spells the elements of a borrowed parameter as `&String`.
fn borrows_owned_strings(param: &ParamDef) -> bool {
    use syn::visit::Visit;
    struct StringReference(bool);
    impl<'ast> Visit<'ast> for StringReference {
        fn visit_type_reference(&mut self, reference: &'ast syn::TypeReference) {
            self.0 |= is_path_named(&reference.elem, "String");
            syn::visit::visit_type_reference(self, reference);
        }
    }
    let mut visitor = StringReference(false);
    if let Some(source) = param.original_type.as_deref()
        && let Ok(parsed) = syn::parse_str::<syn::Type>(source)
    {
        visitor.visit_type(&parsed);
    }
    visitor.0
}

fn str_slice_lending(param: &ParamDef) -> Option<Lending> {
    match &param.ty {
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String) => lending(param, is_string_element),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Char) => lending(param, is_char_element),
        _ => None,
    }
}

/// Whether `param` is a core `&[String]`, `&[&str]`, `&[&String]`, `&[char]` or `&[&char]` (or the
/// `&Vec` of one), optionally wrapped in `Option`.
pub(crate) fn is_str_slice(param: &ParamDef) -> bool {
    str_slice_lending(param).is_some()
}

/// The `Option` adapter that lends an owned `Option<Vec<Struct>>` as `param` declares it: `as_ref` for
/// `Option<&Vec<Struct>>`, `as_deref` for `Option<&[Struct]>`.
pub(crate) fn optional_vec_lend(param: &ParamDef) -> &'static str {
    let borrows_vec = lending(param, is_plain_path).is_some_and(|lending| lending.borrows_vec);
    if borrows_vec { "as_ref" } else { "as_deref" }
}

/// Whether `param` is a `&Struct` or `&[Struct]` (optionally in `Option`) that a binding can lend from
/// an owned conversion of its own value. `Option<&Vec<Struct>>` is not: the builders lend an optional
/// vector as a slice.
pub(crate) fn is_borrowed_dto(param: &ParamDef, opaque_types: &ahash::AHashSet<String>) -> bool {
    let named = match &param.ty {
        TypeRef::Named(name) => Some(name),
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => Some(name),
            _ => None,
        },
        _ => None,
    };
    named.is_some_and(|name| !opaque_types.contains(name.as_str()))
        && lending(param, is_plain_path).is_some_and(|lending| !(param.optional && lending.borrows_vec))
}

/// Whether every parameter converts to its core argument for a builder that lends with
/// [`str_slice_argument`] and [`borrowed_dto_argument`], which the shared predicates reject.
pub(crate) fn params_lend_by_borrow(params: &[ParamDef], opaque_types: &ahash::AHashSet<String>) -> bool {
    params.iter().all(|param| {
        !param.sanitized
            && crate::codegen::shared::is_delegatable_param(&param.ty, opaque_types)
            && (!crate::codegen::shared::is_named_ref_param_pub(param, opaque_types)
                || is_borrowed_dto(param, opaque_types)
                || is_str_slice(param))
    })
}

/// [`crate::codegen::shared::can_auto_delegate`] for a builder that lends by borrow.
pub(crate) fn can_delegate_lending(
    method: &crate::core::ir::MethodDef,
    opaque_types: &ahash::AHashSet<String>,
) -> bool {
    let needs_mut =
        matches!(method.receiver, Some(crate::core::ir::ReceiverKind::RefMut)) && method.trait_source.is_none();
    crate::codegen::shared::can_auto_delegate(method, opaque_types)
        || (!needs_mut
            && !method.sanitized
            && params_lend_by_borrow(&method.params, opaque_types)
            && crate::codegen::shared::is_delegatable_return(&method.return_type))
}

/// `call_args` with each `{name}_core` of an optional `&Struct` borrowed from an owned `Option`. For a
/// generator that binds the value owned, so that an async closure or future still owns it.
pub(crate) fn lend_optional_bindings(
    call_args: String,
    params: &[ParamDef],
    opaque_types: &ahash::AHashSet<String>,
) -> String {
    params
        .iter()
        .filter(|p| p.optional && matches!(p.ty, TypeRef::Named(_)) && is_borrowed_dto(p, opaque_types))
        .fold(call_args, |args, p| {
            let bound = format!("{}_core", p.name);
            args.split(", ")
                .map(|arg| {
                    if arg == bound {
                        format!("{bound}.as_ref()")
                    } else {
                        arg.to_string()
                    }
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
}

/// [`lend_optional_bindings`] for an async method: the let bindings are generated from the returned
/// parameters, which bind each optional `&Struct` owned so that the future can take it.
pub(crate) fn owned_optional_bindings(params: &[ParamDef], opaque_types: &ahash::AHashSet<String>) -> Vec<ParamDef> {
    params
        .iter()
        .map(|p| {
            let mut owned = p.clone();
            if p.optional && matches!(p.ty, TypeRef::Named(_)) && is_borrowed_dto(p, opaque_types) {
                owned.is_ref = false;
            }
            owned
        })
        .collect()
}

/// The argument for an [`is_borrowed_dto`] parameter held as the binding's own type under `name`, or
/// `None` for any other parameter. As with [`str_slice_argument`], the temporaries live in the statement
/// that makes the call.
pub(crate) fn borrowed_dto_argument(
    param: &ParamDef,
    name: &str,
    opaque_types: &ahash::AHashSet<String>,
) -> Option<String> {
    if !is_borrowed_dto(param, opaque_types) {
        return None;
    }
    let converted = "cloned().map(Into::into).collect::<Vec<_>>()";
    Some(match (&param.ty, param.optional) {
        (TypeRef::Vec(_), false) => format!("&{name}.iter().{converted}"),
        (TypeRef::Vec(_), true) => format!("{name}.as_ref().map(|v| v.iter().{converted}).as_deref()"),
        (_, false) => format!("&{name}.clone().into()"),
        (_, true) => format!("{name}.clone().map(Into::into).as_ref()"),
    })
}

/// The core argument lent from the owned vector (or `Option` of one) named by `name`, or `None` when
/// `param` is not a string slice. The expression holds its own temporaries, so it must sit inside the
/// statement or `async` block that makes the call.
pub(crate) fn str_slice_argument(param: &ParamDef, name: &str) -> Option<String> {
    let borrows_vec = str_slice_lending(param)?.borrows_vec;
    let lend = if borrows_vec { "as_ref" } else { "as_deref" };
    let is_char = matches!(&param.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Char));
    // A binding passes each `char` as a string; take its first character, as the field conversions do. ~keep
    let chars = "iter().map(|s| s.chars().next().unwrap_or('*')).collect::<Vec<_>>()";
    let references = "iter().collect::<Vec<_>>()";
    // The core elements, from the binding's vector, and for `&[&char]` a second pass over the owned chars. ~keep
    let (elements, borrowed_again) = match (is_char, param.vec_inner_is_ref) {
        (true, true) => (chars, Some(references)),
        (true, false) => (chars, None),
        (false, true) if borrows_owned_strings(param) => (references, None),
        (false, true) => ("iter().map(String::as_str).collect::<Vec<_>>()", None),
        (false, false) if param.optional => return Some(format!("{name}.{lend}()")),
        (false, false) => return Some(format!("&{name}")),
    };
    Some(match (param.optional, borrowed_again) {
        (false, None) => format!("&{name}.{elements}"),
        (false, Some(again)) => format!("&{name}.{elements}.{again}"),
        (true, None) => format!("{name}.as_ref().map(|v| v.{elements}).{lend}()"),
        (true, Some(again)) => {
            format!("{name}.as_ref().map(|v| v.{elements}).as_ref().map(|v| v.{again}).{lend}()")
        }
    })
}

#[cfg(test)]
mod tests;
