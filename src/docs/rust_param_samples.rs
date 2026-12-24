use crate::core::config::Language;
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};
use crate::docs::is_doc_hidden;

pub(crate) fn rust_param_sample(param: &ParamDef, ffi_prefix: &str, api: &ApiSurface) -> String {
    let signature = crate::docs::rust_types::rust_param_type_in(param, ffi_prefix, api);
    let sample = syn::parse_str::<syn::Type>(&signature)
        .map(|ty| sample_syn_type(&ty, api))
        .unwrap_or_else(|_| "todo!()".to_string());
    name_unsampled(sample, &param.name)
}

fn name_unsampled(sample: String, param_name: &str) -> String {
    if !sample.contains("todo!()") {
        return sample;
    }
    // `_` is a pattern, not a value an argument expression can name.
    let name = if param_name == "_" {
        "value".to_string()
    } else {
        crate::core::keywords::rust_raw_ident(param_name)
    };
    sample.replace("todo!()", &name)
}

pub(crate) fn rust_original_param_sample(param: &ParamDef, lang: Language, api: &ApiSurface) -> Option<String> {
    if lang != Language::Rust {
        return None;
    }
    let named = match &param.ty {
        TypeRef::Named(name) => Some(name.as_str()),
        _ => None,
    };
    let has_original = param.original_type.is_some();
    // A resolved primitive/container already has a language-native sample; `original_type` only
    // identifies a named type to construct when the binding lowered it to `String`/`Named`.
    if !has_original && !param.sanitized && !param.ty.contains_named() {
        return None;
    }
    // `original_type` keeps the source borrow shape (`&T`, `&mut T`, `Option<&T>`); the caller
    // re-applies the borrow, so resolve the path behind it.
    if let Some(original) = param.original_type.as_deref() {
        if let Some(path) = borrowed_path(original)
            && let Some(sample) = sample_for_original(path, api)
        {
            return Some(name_unsampled(sample, &param.name));
        }
        if let Ok(source_type) = syn::parse_str::<syn::Type>(original) {
            return Some(name_unsampled(sample_syn_type(&source_type, api), &param.name));
        }
    }
    if let Some(named) = named
        && let Some(sample) = sample_for_original(named, api)
    {
        return Some(name_unsampled(sample, &param.name));
    }
    Some(name_unsampled("todo!()".to_string(), &param.name))
}

fn sample_syn_type(ty: &syn::Type, api: &ApiSurface) -> String {
    if let Some(closure) = closure_sample(ty, false) {
        return closure;
    }
    match ty {
        syn::Type::Reference(reference) => sample_reference(reference, api),
        syn::Type::Path(type_path) => sample_path_type(&type_path.path, api),
        syn::Type::Paren(paren) => sample_syn_type(&paren.elem, api),
        syn::Type::Group(group) => sample_syn_type(&group.elem, api),
        syn::Type::Tuple(tuple) if tuple.elems.is_empty() => "()".to_string(),
        _ => "todo!()".to_string(),
    }
}

/// `typed` spells out the closure's argument types, for a position that gives it no expected
/// signature to infer them from.
fn closure_sample(ty: &syn::Type, typed: bool) -> Option<String> {
    match peel_grouped_type(ty) {
        syn::Type::TraitObject(object) => closure_sample_from_bounds(&object.bounds, typed),
        syn::Type::ImplTrait(impltrait) => closure_sample_from_bounds(&impltrait.bounds, typed),
        _ => None,
    }
}

fn closure_sample_from_bounds(
    bounds: &syn::punctuated::Punctuated<syn::TypeParamBound, syn::Token![+]>,
    typed: bool,
) -> Option<String> {
    bounds.iter().find_map(|bound| match bound {
        syn::TypeParamBound::Trait(bound) => closure_sample_from_path(&bound.path, typed),
        _ => None,
    })
}

fn closure_sample_from_path(path: &syn::Path, typed: bool) -> Option<String> {
    let segment = path.segments.last()?;
    let name = segment.ident.to_string();
    if !matches!(name.as_str(), "Fn" | "FnMut" | "FnOnce") {
        return None;
    }
    let syn::PathArguments::Parenthesized(arguments) = &segment.arguments else {
        return None;
    };
    if let syn::ReturnType::Type(_, ret) = &arguments.output
        && !matches!(peel_grouped_type(ret), syn::Type::Tuple(tuple) if tuple.elems.is_empty())
    {
        return None;
    }
    let placeholders = arguments
        .inputs
        .iter()
        .map(|input| {
            if typed {
                format!("_: {}", type_text(&input.ty))
            } else {
                "_".to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    Some(format!("|{placeholders}| {{}}"))
}

/// Source spelling of a callback argument type.
fn type_text(ty: &syn::Type) -> String {
    match peel_grouped_type(ty) {
        syn::Type::Reference(reference) => {
            let lifetime = reference.lifetime.as_ref().map(|lifetime| format!("{lifetime} "));
            let mutability = if reference.mutability.is_some() { "mut " } else { "" };
            let elem = type_text(&reference.elem);
            format!("&{}{mutability}{elem}", lifetime.unwrap_or_default())
        }
        syn::Type::Slice(slice) => format!("[{}]", type_text(&slice.elem)),
        other => quote::quote!(#other)
            .to_string()
            .replace(" :: ", "::")
            .replace(" < ", "<")
            .replace(" >", ">"),
    }
}

fn sample_reference(reference: &syn::TypeReference, api: &ApiSurface) -> String {
    match peel_grouped_type(&reference.elem) {
        syn::Type::Path(type_path) => {
            if let Some(last) = type_path.path.segments.last() {
                match last.ident.to_string().as_str() {
                    "str" => return "\"value\"".to_string(),
                    "Path" if matches!(&last.arguments, syn::PathArguments::None) => {
                        return format!("{}::new(\"value\")", path_text(&type_path.path));
                    }
                    _ => {}
                }
            }
        }
        syn::Type::Slice(slice) if is_u8_type(&slice.elem) => return "b\"data\"".to_string(),
        syn::Type::Slice(_) => return "todo!()".to_string(),
        _ => {}
    }
    let mut_keyword = if reference.mutability.is_some() { "mut " } else { "" };
    format!("&{mut_keyword}{}", sample_syn_type(&reference.elem, api))
}

fn sample_path_type(path: &syn::Path, api: &ApiSurface) -> String {
    let Some(last) = path.segments.last() else {
        return "todo!()".to_string();
    };
    let ident = last.ident.to_string();
    let path = path_text(path);
    let argument = first_type_argument(last);
    match ident.as_str() {
        "Arc" | "Rc" | "Box" | "Mutex" | "RwLock" | "RefCell" | "Cell" => {
            let Some(inner) = argument else {
                return "todo!()".to_string();
            };
            let erases_signature = matches!(ident.as_str(), "Mutex" | "RwLock" | "RefCell" | "Cell");
            if let Some(closure) = closure_sample(inner, erases_signature) {
                return format!("{path}::new({closure})");
            }
            if is_unsized_type(inner) {
                return "todo!()".to_string();
            }
            format!("{path}::new({})", sample_syn_type(inner, api))
        }
        "Option" => match argument {
            Some(inner) if !is_unsized_type(inner) => format!("Some({})", sample_syn_type(inner, api)),
            _ => "todo!()".to_string(),
        },
        "Vec" => match argument {
            Some(inner) if is_u8_type(inner) => "vec![100, 97, 116, 97]".to_string(),
            Some(_) => "vec![]".to_string(),
            None => "todo!()".to_string(),
        },
        "Bytes" if matches!(&last.arguments, syn::PathArguments::None) => {
            format!("{path}::from(vec![100, 97, 116, 97])")
        }
        "PathBuf" if matches!(&last.arguments, syn::PathArguments::None) => format!("{path}::from(\"value\")"),
        "Path" if matches!(&last.arguments, syn::PathArguments::None) => "todo!()".to_string(),
        "String" => format!("{path}::from(\"value\")"),
        "str" => "\"value\"".to_string(),
        "Duration" if matches!(&last.arguments, syn::PathArguments::None) => format!("{path}::from_secs(1)"),
        "HashMap" | "BTreeMap" | "AHashMap" | "IndexMap" | "FxHashMap" | "HashSet" | "BTreeSet" | "AHashSet"
        | "IndexSet" | "FxHashSet" => format!("{path}::new()"),
        _ => {
            if let Some(sample) = primitive_sample(&ident) {
                sample.to_string()
            } else if matches!(&last.arguments, syn::PathArguments::None) {
                sample_for_original(&path, api).unwrap_or_else(|| "todo!()".to_string())
            } else {
                "todo!()".to_string()
            }
        }
    }
}

fn first_type_argument(segment: &syn::PathSegment) -> Option<&syn::Type> {
    let syn::PathArguments::AngleBracketed(arguments) = &segment.arguments else {
        return None;
    };
    arguments.args.iter().find_map(|argument| match argument {
        syn::GenericArgument::Type(ty) => Some(ty),
        _ => None,
    })
}

fn path_text(path: &syn::Path) -> String {
    path.segments
        .iter()
        .map(|segment| segment.ident.to_string())
        .collect::<Vec<_>>()
        .join("::")
}

fn peel_grouped_type(ty: &syn::Type) -> &syn::Type {
    match ty {
        syn::Type::Paren(paren) => peel_grouped_type(&paren.elem),
        syn::Type::Group(group) => peel_grouped_type(&group.elem),
        _ => ty,
    }
}

fn is_u8_type(ty: &syn::Type) -> bool {
    match peel_grouped_type(ty) {
        syn::Type::Path(type_path) => type_path
            .path
            .segments
            .last()
            .is_some_and(|segment| segment.ident == "u8"),
        _ => false,
    }
}

fn is_unsized_type(ty: &syn::Type) -> bool {
    match peel_grouped_type(ty) {
        syn::Type::TraitObject(_) | syn::Type::ImplTrait(_) | syn::Type::Slice(_) => true,
        syn::Type::Path(type_path) => type_path
            .path
            .segments
            .last()
            .is_some_and(|segment| matches!(segment.ident.to_string().as_str(), "str" | "Path" | "OsStr" | "CStr")),
        _ => false,
    }
}

fn primitive_sample(ident: &str) -> Option<&'static str> {
    match ident {
        "bool" => Some("true"),
        "f32" | "f64" => Some("0.5"),
        "u8" | "u16" | "u32" | "u64" | "usize" | "i8" | "i16" | "i32" | "i64" | "isize" => Some("42"),
        _ => None,
    }
}

fn sample_for_original(original: &str, api: &ApiSurface) -> Option<String> {
    let short_name = original.rsplit("::").next().unwrap_or(original);

    if let Some(enum_def) = uniquely_qualified_match(&api.enums, original, &api.crate_name, |item| &item.rust_path) {
        return Some(enum_sample(enum_def, original));
    }
    if let Some(type_def) = uniquely_qualified_match(&api.types, original, &api.crate_name, |item| &item.rust_path) {
        return Some(default_or_placeholder(original, type_def.has_default));
    }
    let live_enums: Vec<_> = api
        .enums
        .iter()
        .filter(|type_def| type_def.name == short_name)
        .collect();
    let live_types: Vec<_> = api
        .types
        .iter()
        .filter(|type_def| type_def.name == short_name)
        .collect();
    if live_enums.len() + live_types.len() != 1 {
        return (live_enums.len() + live_types.len() > 1).then(|| "todo!()".to_string());
    }
    if let Some(enum_def) = live_enums.first() {
        return Some(enum_sample(enum_def, original));
    }
    live_types
        .first()
        .map(|type_def| default_or_placeholder(original, type_def.has_default))
}

fn borrowed_path(original: &str) -> Option<&str> {
    let mut path = original.trim();
    if let Some(inner) = path.strip_prefix("Option<").and_then(|rest| rest.strip_suffix('>')) {
        path = inner.trim();
    }
    if let Some(rest) = path.strip_prefix('&') {
        path = rest.trim_start();
        if path.starts_with('\'') {
            path = path.split_once(char::is_whitespace)?.1.trim_start();
        }
        path = path.strip_prefix("mut ").unwrap_or(path).trim_start();
    }
    let is_plain_path = !path.is_empty() && path.chars().all(|c| c.is_alphanumeric() || c == '_' || c == ':');
    is_plain_path.then_some(path)
}

fn uniquely_qualified_match<'a, T>(
    items: &'a [T],
    original: &str,
    crate_name: &str,
    rust_path: impl Fn(&T) -> &String,
) -> Option<&'a T> {
    let normalized_crate = crate_name.replace('-', "_");
    let crate_relative = original.strip_prefix("crate::").unwrap_or(original);
    let mut matches = items.iter().filter(|item| {
        let path = rust_path(item).replace('-', "_");
        path == original
            || path == format!("{normalized_crate}::{crate_relative}")
            || (original.contains("::") && path.strip_prefix(&format!("{normalized_crate}::")) == Some(original))
    });
    let found = matches.next()?;
    matches.next().is_none().then_some(found)
}

fn enum_sample(enum_def: &crate::core::ir::EnumDef, original: &str) -> String {
    let shown = || {
        enum_def
            .variants
            .iter()
            .filter(|variant| !is_doc_hidden(&variant.binding_exclusion_reason))
    };
    let variant = shown()
        .find(|variant| variant.is_default && variant.fields.is_empty())
        .or_else(|| shown().find(|variant| variant.fields.is_empty()));
    match variant {
        Some(variant) => format!("{original}::{}", variant.name),
        None => default_or_placeholder(original, enum_def.has_default),
    }
}

fn default_or_placeholder(original: &str, has_default: bool) -> String {
    if has_default {
        format!("{original}::default()")
    } else {
        "todo!()".to_string()
    }
}
