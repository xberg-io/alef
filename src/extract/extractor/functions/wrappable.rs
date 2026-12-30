//! Which method signatures a generated wrapper can call, judged from the source spelling.
//!
//! The IR lowers `&[T]`, `char`, `Box<Self>` and `unsafe fn` to shapes it cannot be told apart
//! from, so this is decided while the syntax is still at hand.

const SCALARS: &[&str] = &[
    "bool", "u8", "u16", "u32", "u64", "usize", "i8", "i16", "i32", "i64", "isize", "f32", "f64", "String",
];

/// The last path segment of `ty` with its single type argument, if it has one.
fn named(ty: &syn::Type) -> Option<(String, Option<&syn::Type>)> {
    let syn::Type::Path(path) = ty else {
        return None;
    };
    let segment = path.path.segments.last()?;
    let argument = match &segment.arguments {
        syn::PathArguments::None => None,
        syn::PathArguments::AngleBracketed(arguments) => arguments.args.iter().find_map(|a| match a {
            syn::GenericArgument::Type(ty) => Some(ty),
            _ => None,
        }),
        syn::PathArguments::Parenthesized(_) => return None,
    };
    Some((segment.ident.to_string(), argument))
}

fn shared_reference(ty: &syn::Type) -> Option<&syn::Type> {
    match ty {
        syn::Type::Reference(reference) if reference.mutability.is_none() => Some(&reference.elem),
        _ => None,
    }
}

fn is_str(ty: &syn::Type) -> bool {
    matches!(named(ty), Some((name, None)) if name == "str")
}

fn is_scalar(ty: &syn::Type) -> bool {
    matches!(named(ty), Some((name, None)) if SCALARS.contains(&name.as_str()))
}

fn is_char(ty: &syn::Type) -> bool {
    matches!(named(ty), Some((name, None)) if name == "char")
}

/// A `HashMap`, `BTreeMap` or `IndexMap` whose keys and values are scalars or `char`.
fn is_scalar_map(ty: &syn::Type) -> bool {
    let syn::Type::Path(path) = ty else {
        return false;
    };
    let Some(segment) = path.path.segments.last() else {
        return false;
    };
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return false;
    };
    let types: Vec<&syn::Type> = arguments
        .args
        .iter()
        .filter_map(|a| match a {
            syn::GenericArgument::Type(ty) => Some(ty),
            _ => None,
        })
        .collect();
    ["HashMap", "BTreeMap", "IndexMap", "AHashMap"]
        .iter()
        .any(|map| segment.ident == map)
        && types.len() >= 2
        && types[..2].iter().all(|ty| is_scalar(ty) || is_char(ty))
}

fn param(ty: &syn::Type) -> bool {
    if let Some(inner) = shared_reference(ty) {
        return is_str(inner)
            || is_scalar_map(inner)
            || matches!(inner, syn::Type::Slice(slice) if owned(&slice.elem) || is_char(&slice.elem))
            || owned(inner) && !is_scalar(inner);
    }
    match named(ty) {
        Some((name, Some(inner))) if name == "Option" => {
            !matches!(named(inner), Some((name, _)) if name == "Option" || name == "Vec") && param(inner)
                || matches!(named(inner), Some((name, Some(element))) if name == "Vec" && owned(element))
        }
        Some((name, Some(inner))) if name == "Vec" => owned(inner) || is_char(inner),
        _ => owned(ty) || is_char(ty) || is_scalar_map(ty),
    }
}

/// A scalar, or a type named without generics. Whether the latter has a class is the backend's call.
fn owned(ty: &syn::Type) -> bool {
    matches!(named(ty), Some((name, None)) if name != "str" && name != "char")
}

/// A borrowed list of scalars or strings, which the wrapper copies.
fn borrowed_list(ty: &syn::Type) -> bool {
    let element = |ty: &syn::Type| is_scalar(ty) || shared_reference(ty).is_some_and(is_str);
    match named(ty) {
        Some((name, Some(inner))) if name == "Vec" => shared_reference(inner).is_some_and(is_str),
        _ => matches!(shared_reference(ty), Some(syn::Type::Slice(slice)) if element(&slice.elem)),
    }
}

fn borrowed(ty: &syn::Type) -> bool {
    shared_reference(ty)
        .is_some_and(|inner| is_str(inner) || is_scalar_map(inner) || (owned(inner) && !is_scalar(inner)))
}

fn value(ty: &syn::Type) -> bool {
    let one = |ty: &syn::Type| owned(ty) || borrowed(ty) || is_char(ty) || is_scalar_map(ty) || borrowed_list(ty);
    match named(ty) {
        Some((name, Some(inner))) if name == "Option" => one(inner),
        Some((name, Some(inner))) if name == "Vec" => owned(inner) || borrowed_list(ty),
        Some((name, Some(inner))) if name == "Cow" => is_str(inner),
        _ => one(ty),
    }
}

fn returned(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Tuple(tuple) => tuple.elems.is_empty(),
        _ => match named(ty) {
            Some((name, Some(inner))) if name == "Result" => returned(inner),
            _ => value(ty),
        },
    }
}

/// Why no wrapper can call `method`, or `None` when its signature is one they are built for.
pub(super) fn unwrappable_reason(method: &syn::ImplItemFn) -> Option<&'static str> {
    let signature = &method.sig;
    if matches!(signature.safety, syn::Safety::Unsafe(_)) {
        return Some("unsupported signature: unsafe fn");
    }
    for input in &signature.inputs {
        match input {
            syn::FnArg::Receiver(receiver) if matches!(receiver.kind, syn::ReceiverKind::Typed(..)) => {
                return Some("unsupported signature: explicitly typed receiver");
            }
            syn::FnArg::Typed(typed) => {
                // `py` is the name the wrappers give the interpreter token. ~keep
                let usable_name = matches!(
                    &*typed.pat,
                    syn::Pat::Ident(i) if i.ident != "py" && !i.ident.to_string().starts_with("r#")
                );
                if !usable_name {
                    return Some("unsupported signature: parameter name");
                }
                if !param(&typed.ty) {
                    return Some("unsupported signature: parameter type");
                }
            }
            syn::FnArg::Receiver(_) => {}
        }
    }
    match &signature.output {
        syn::ReturnType::Type(_, ty) if !returned(ty) => Some("unsupported signature: return type"),
        _ => None,
    }
}
