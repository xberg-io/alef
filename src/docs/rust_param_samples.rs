use crate::core::config::Language;
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};

pub(crate) fn rust_original_param_sample(param: &ParamDef, lang: Language, api: &ApiSurface) -> Option<String> {
    if lang != Language::Rust {
        return None;
    }
    let named = match &param.ty {
        TypeRef::Named(name) => Some(name.as_str()),
        _ => None,
    };
    // A resolved primitive/container already has a language-native sample; `original_type` only
    // identifies a named type to construct when the binding lowered it to `String`/`Named`.
    if !param.sanitized && !type_contains_named(&param.ty) {
        return None;
    }
    // `original_type` keeps the source borrow shape (`&T`, `&mut T`, `Option<&T>`); the caller
    // re-applies the borrow, so resolve the path behind it.
    if let Some(original) = param
        .original_type
        .as_deref()
        .map(|original| borrowed_path(original).unwrap_or(original))
        && let Some(sample) = sample_for_original(original, api)
    {
        return Some(sample);
    }
    if let Some(named) = named
        && let Some(sample) = sample_for_original(named, api)
    {
        return Some(sample);
    }
    Some("todo!()".to_string())
}

fn type_contains_named(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Named(_) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => type_contains_named(inner),
        TypeRef::Map(key, value) => type_contains_named(key) || type_contains_named(value),
        _ => false,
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
    let variant = enum_def
        .variants
        .iter()
        .find(|variant| variant.is_default && variant.fields.is_empty())
        .or_else(|| enum_def.variants.iter().find(|variant| variant.fields.is_empty()));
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
