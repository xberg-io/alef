//! Borrowed parameter shapes wrapped in a pointer or `Option`, or borrowing references: how a binding
//! lends them, and which items it has to leave out because it cannot.
//!
//! The IR of such a parameter looks like a plain `&T` or `&[T]`, so every call-argument builder writes
//! the plain argument and [`rewrap`] converts that into what the core signature spells.

use crate::codegen::conversions::helpers::{needs_f64_cast, needs_i32_cast, needs_i64_cast};
use crate::codegen::conversions::select_constructor;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, CoreWrapper, FieldDef, ParamDef, PrimitiveType, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

/// The owning pointer a core parameter spells around a value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pointer {
    Box,
    Arc,
}

impl Pointer {
    fn path(self) -> &'static str {
        match self {
            Self::Box => "Box",
            Self::Arc => "std::sync::Arc",
        }
    }
}

/// How the plain argument of a parameter becomes the argument the core signature takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Borrow {
    /// `&T`, `&[T]`, `&Vec<T>` and `Option` of the first two: the plain argument already fits.
    Plain,
    /// `&Box<T>`, `&Arc<T>` and their `Option`.
    Pointed(Pointer),
    /// `&Option<T>` and `&Option<Vec<T>>`.
    OptionRef { vector: bool },
    /// `Option<&Vec<T>>`.
    OptionVec,
    /// `&[&T]`, `&[Box<T>]`, `&[Arc<T>]`, their `&Vec` and `Option` forms.
    Elements {
        pointer: Option<Pointer>,
        borrows_vec: bool,
    },
    /// No conversion from a value the binding owns produces the parameter.
    Unsupported,
}

impl Borrow {
    /// Whether converting the argument clones the core value.
    fn clones(self) -> bool {
        !matches!(self, Self::Plain | Self::Elements { pointer: None, .. })
    }
}

/// The [`Borrow`] of a parameter taken by shared reference.
pub(crate) fn classify(param: &ParamDef) -> Borrow {
    if !param.is_ref || param.is_mut || param.sanitized || param.newtype_wrapper.is_some() {
        return Borrow::Plain;
    }
    let is_vec = matches!(param.ty, TypeRef::Vec(_));
    let Some(source) = param.original_type.as_deref() else {
        let references = is_vec && param.vec_inner_is_ref;
        return match &param.ty {
            TypeRef::Vec(inner) if references && matches!(inner.as_ref(), TypeRef::Named(_)) => Borrow::Elements {
                pointer: None,
                borrows_vec: false,
            },
            _ => Borrow::Plain,
        };
    };
    let Ok(parsed) = syn::parse_str::<syn::Type>(source) else {
        return Borrow::Plain;
    };
    let option = generic_argument(&parsed, "Option");
    let syn::Type::Reference(reference) = option.unwrap_or(&parsed) else {
        return Borrow::Plain;
    };
    if is_static(reference) {
        return Borrow::Unsupported;
    }
    let target = reference.elem.as_ref();
    if let Some(inner) = generic_argument(target, "Option") {
        let element = if is_vec {
            generic_argument(inner, "Vec")
        } else {
            Some(inner)
        };
        return match element {
            Some(element) if option.is_none() && is_plain(element) => Borrow::OptionRef { vector: is_vec },
            _ => Borrow::Unsupported,
        };
    }
    if !is_vec {
        return match pointed(target) {
            Some((pointer, inner)) if is_plain(inner) => Borrow::Pointed(pointer),
            _ if is_plain(target) => Borrow::Plain,
            _ => Borrow::Unsupported,
        };
    }
    let (item, borrows_vec) = match target {
        syn::Type::Slice(slice) => (slice.elem.as_ref(), false),
        _ => match generic_argument(target, "Vec") {
            Some(item) => (item, true),
            None => return Borrow::Unsupported,
        },
    };
    let elements = |pointer| Borrow::Elements { pointer, borrows_vec };
    match item {
        syn::Type::Reference(inner) if !is_static(inner) && is_plain(&inner.elem) => elements(None),
        _ => match pointed(item) {
            Some((pointer, inner)) if is_plain(inner) => elements(Some(pointer)),
            _ if is_plain(item) && borrows_vec && option.is_some() => Borrow::OptionVec,
            _ if is_plain(item) => Borrow::Plain,
            _ => Borrow::Unsupported,
        },
    }
}

/// `plain`, the argument a builder writes for the plain form of `param`, converted into the argument
/// the core signature takes. `plain` unchanged for anything but a struct or enum the binding mirrors.
pub(crate) fn rewrap(param: &ParamDef, opaque_types: &AHashSet<String>, plain: String) -> String {
    let element = match &param.ty {
        TypeRef::Vec(inner) => inner.as_ref(),
        other => other,
    };
    if !matches!(element, TypeRef::Named(name) if !opaque_types.contains(name.as_str())) {
        return plain;
    }
    // A method call borrows its receiver by itself. ~keep
    let receiver = plain.strip_prefix('&').unwrap_or(&plain);
    match classify(param) {
        Borrow::Plain | Borrow::Unsupported => plain,
        Borrow::Pointed(pointer) if param.optional => {
            format!("{receiver}.map(|v| {}::new(Clone::clone(v))).as_ref()", pointer.path())
        }
        Borrow::Pointed(pointer) => format!("&{}::new(Clone::clone({plain}))", pointer.path()),
        Borrow::OptionRef { vector: false } => format!("&{receiver}.cloned()"),
        Borrow::OptionRef { vector: true } => format!("&{receiver}.map(|v| v.to_vec())"),
        Borrow::OptionVec => format!("{receiver}.map(|v| v.to_vec()).as_ref()"),
        Borrow::Elements { pointer, borrows_vec } => {
            let map = pointer.map_or_else(String::new, |pointer| {
                format!(".map(|v| {}::new(Clone::clone(v)))", pointer.path())
            });
            let collect = format!("iter(){map}.collect::<Vec<_>>()");
            if param.optional {
                let lend = if borrows_vec { "as_ref" } else { "as_deref" };
                format!("{receiver}.map(|v| v.{collect}).{lend}()")
            } else {
                format!("&{receiver}.{collect}")
            }
        }
    }
}

/// Whether the backend of `language` calls the core crate from Rust with arguments it converts.
fn covers(language: Language) -> bool {
    matches!(
        language,
        Language::Python
            | Language::Node
            | Language::Ruby
            | Language::Php
            | Language::Elixir
            | Language::Wasm
            | Language::R
    )
}

/// What a binding knows about a struct or enum it mirrors.
#[derive(Debug, Clone, Copy)]
struct Mirrored {
    is_clone: bool,
    is_enum: bool,
    /// Whether the conversion back to the core value compiles.
    buildable: bool,
}

fn mirrored_types(api: &ApiSurface, language: Language) -> AHashMap<&str, Mirrored> {
    let structs = api
        .types
        .iter()
        .filter(|typ| !typ.is_opaque && !typ.is_trait)
        .map(|typ| {
            let mirrored = Mirrored {
                is_clone: typ.is_clone,
                is_enum: false,
                buildable: buildable(api, typ, language),
            };
            (typ.name.as_str(), mirrored)
        });
    let enums = api.enums.iter().map(|item| {
        let mirrored = Mirrored {
            is_clone: item.is_clone,
            is_enum: true,
            buildable: true,
        };
        (item.name.as_str(), mirrored)
    });
    structs.chain(enums).collect()
}

/// A type with generics is converted by calling its constructor with the binding's own values, so the
/// constructor has to exist and the conversion has to write each argument with the declared type.
fn buildable(api: &ApiSurface, typ: &TypeDef, language: Language) -> bool {
    if !typ.has_lifetime_params {
        return true;
    }
    select_constructor(typ).is_some_and(|constructor| {
        !constructor.is_async
            && constructor.error_type.is_none()
            && constructor.return_type == TypeRef::Named(typ.name.clone())
            && constructor.params.iter().all(|param| {
                if param.sanitized || param.newtype_wrapper.is_some() {
                    return false;
                }
                match typ.fields.iter().find(|field| field.name == param.name) {
                    Some(field) => passes_field(field, param, language),
                    None => passes_default(api, param),
                }
            })
    })
}

/// Whether the field of the binding's value, as the conversion writes it, has the parameter's type.
fn passes_field(field: &FieldDef, param: &ParamDef, language: Language) -> bool {
    let same = !param.is_ref
        && field.ty == param.ty
        && field.optional == param.optional
        && !field.binding_excluded
        && !field.sanitized
        && !field.is_boxed
        && field.newtype_wrapper.is_none();
    let owned = field.core_wrapper == CoreWrapper::None;
    same && match &param.ty {
        TypeRef::String => {
            let takes_cow = param
                .original_type
                .as_deref()
                .is_some_and(|spelled| spelled.contains("Cow"));
            field.core_wrapper == CoreWrapper::Cow || (owned && !takes_cow)
        }
        // An integer the binding holds as another type is cast back, which an `Option` cannot be.
        TypeRef::Primitive(primitive) => owned && !(param.optional && casts(language, primitive)),
        TypeRef::Vec(inner) => owned && **inner == TypeRef::String,
        _ => false,
    }
}

/// Whether the binding of `language` holds `primitive` as a type that needs an `as` cast back.
fn casts(language: Language, primitive: &PrimitiveType) -> bool {
    match language {
        Language::Php => needs_i64_cast(primitive),
        Language::R => needs_i32_cast(primitive) || needs_f64_cast(primitive),
        _ => false,
    }
}

/// Whether the `Default::default()` the conversion writes for a parameter with no field of its name
/// has the parameter's type.
fn passes_default(api: &ApiSurface, param: &ParamDef) -> bool {
    let named_default = |name: &str| {
        api.types.iter().any(|typ| typ.name == name && typ.has_default)
            || api.enums.iter().any(|item| item.name == name && item.has_default)
    };
    // A reference is written as `&Default::default()`, which only a sized referent can satisfy.
    if param.is_ref {
        return !param.optional
            && match &param.ty {
                TypeRef::Primitive(_) => true,
                TypeRef::Named(name) => named_default(name),
                _ => false,
            };
    }
    match &param.ty {
        // A map is written as `BTreeMap::new()`, whatever its `Option` or map type.
        TypeRef::Map(..) => !param.optional && param.map_is_btree,
        _ if param.optional => true,
        TypeRef::Named(name) => named_default(name),
        TypeRef::Unit => false,
        _ => true,
    }
}

/// Whether a binding has no way to produce `param`: a struct, enum, string slice or char slice borrowed
/// in a spelling [`rewrap`] does not cover, one that would clone a type that is not `Clone`, or a type
/// with generics that the binding cannot rebuild.
fn is_unlendable(param: &ParamDef, mirrored: &AHashMap<&str, Mirrored>) -> bool {
    let borrow = classify(param);
    let (element, is_vec) = match &param.ty {
        TypeRef::Vec(inner) => (inner.as_ref(), true),
        other => (other, false),
    };
    match element {
        TypeRef::Named(name) => mirrored.get(name.as_str()).is_some_and(|known| {
            // An enum's generics are not recorded, so only its spelling shows them. ~keep
            let generic_enum = known.is_enum && param.original_type.as_deref().is_some_and(|t| t.contains("<'"));
            borrow == Borrow::Unsupported
                || (borrow.clones() && !known.is_clone)
                || (param.is_ref && (!known.buildable || generic_enum))
        }),
        // `codegen::str_slices` lends `&[&String]` and `&[&char]` itself. ~keep
        TypeRef::String | TypeRef::Char if is_vec => !matches!(
            borrow,
            Borrow::Plain | Borrow::OptionVec | Borrow::Elements { pointer: None, .. }
        ),
        _ => false,
    }
}

/// A function or method a binding leaves out, with the parameters that make it uncallable.
pub(crate) struct Omission<'a> {
    pub(crate) owner: Option<&'a str>,
    pub(crate) name: &'a str,
    pub(crate) params: Vec<&'a ParamDef>,
}

/// Every function and method a covered binding cannot call. An item with an adapter keeps the
/// adapter's body, a trait keeps every method because a bridge implements them rather than calling
/// them, and an item marked `binding_excluded` is in no binding to begin with.
pub(crate) fn omissions<'a>(
    api: &'a ApiSurface,
    config: &ResolvedCrateConfig,
    language: Language,
) -> Vec<Omission<'a>> {
    let mirrored = mirrored_types(api, language);
    let functions = api
        .functions
        .iter()
        .map(|f| (None, f.name.as_str(), f.binding_excluded, &f.params));
    let types = api.types.iter().filter(|t| !t.is_trait).map(|t| (&t.name, &t.methods));
    let enums = api.enums.iter().map(|e| (&e.name, &e.methods));
    let methods = types.chain(enums).flat_map(|(owner, methods)| {
        let owner = Some(owner.as_str());
        methods
            .iter()
            .map(move |m| (owner, m.name.as_str(), m.binding_excluded, &m.params))
    });
    functions
        .chain(methods)
        .filter(|(owner, name, excluded, _)| {
            let has_adapter = config
                .adapters
                .iter()
                .any(|adapter| adapter.name == *name && adapter.owner_type.as_deref() == *owner);
            !excluded && !has_adapter
        })
        .filter_map(|(owner, name, _, params)| {
            let params: Vec<_> = params.iter().filter(|p| is_unlendable(p, &mirrored)).collect();
            (!params.is_empty()).then_some(Omission { owner, name, params })
        })
        .collect()
}

/// `api` without the [`omissions`], or `None` when the binding of `language` can call everything.
pub(crate) fn omit_unlendable(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    language: Language,
) -> Option<ApiSurface> {
    if !covers(language) {
        return None;
    }
    let omitted: AHashSet<(Option<&str>, &str)> = omissions(api, config, language)
        .iter()
        .map(|o| (o.owner, o.name))
        .collect();
    if omitted.is_empty() {
        return None;
    }
    let mut kept = api.clone();
    kept.functions.retain(|f| !omitted.contains(&(None, f.name.as_str())));
    for typ in kept.types.iter_mut().filter(|typ| !typ.is_trait) {
        let owner = Some(typ.name.as_str());
        typ.methods.retain(|m| !omitted.contains(&(owner, m.name.as_str())));
    }
    for item in &mut kept.enums {
        let owner = Some(item.name.as_str());
        item.methods.retain(|m| !omitted.contains(&(owner, m.name.as_str())));
    }
    Some(kept)
}

fn pointed(ty: &syn::Type) -> Option<(Pointer, &syn::Type)> {
    generic_argument(ty, "Box")
        .map(|inner| (Pointer::Box, inner))
        .or_else(|| generic_argument(ty, "Arc").map(|inner| (Pointer::Arc, inner)))
}

/// A path whose only generic arguments are lifetimes a binding's value satisfies, such as `Doc`, `str`,
/// `crate::Doc` or `Doc<'_>`.
fn is_plain(ty: &syn::Type) -> bool {
    let local = |argument: &syn::GenericArgument| matches!(argument, syn::GenericArgument::Lifetime(lifetime) if lifetime.ident != "static");
    let lifetimes_only = |arguments: &syn::PathArguments| match arguments {
        syn::PathArguments::None => true,
        syn::PathArguments::AngleBracketed(generics) => generics.args.iter().all(local),
        syn::PathArguments::Parenthesized(_) => false,
    };
    matches!(ty, syn::Type::Path(path) if path.path.segments.iter().all(|s| lifetimes_only(&s.arguments)))
}

fn is_static(reference: &syn::TypeReference) -> bool {
    reference
        .lifetime
        .as_ref()
        .is_some_and(|lifetime| lifetime.ident == "static")
}

/// The type argument of `ty` when it is spelled `wrapper<T>`.
pub(crate) fn generic_argument<'a>(ty: &'a syn::Type, wrapper: &str) -> Option<&'a syn::Type> {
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

#[cfg(test)]
mod tests;
