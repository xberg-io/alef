//! Cache the Ruby object a mirrored field converts to, so a repeated getter does not rebuild it.
//!
//! A generated accessor returns an owned clone of its field: `fn results(&self) -> Vec<Document>`
//! deep-clones every document, page, table and image in the result. A loop like
//! `result.results.each { |item| item.content }` therefore re-clones the entire result once per
//! element, i.e. quadratic in the result size (#1044).
//!
//! Only a conversion that does real deep work is cached: a field whose type transitively contains
//! a mirrored struct or enum. Scalars — `String`, `Bytes`, `Path`, `Char`, `Json`, and containers
//! whose elements are all scalars — keep their plain getter, exactly as before the cache existed.
//! Caching them would save a copy but change the object a caller receives.
//!
//! Sharing is only unobservable for the mirror itself. A mirrored struct/enum has no setters and
//! its Rust value never changes after construction, so `Named` (and `Option<Named>`) hands back the
//! cached wrapper directly. A container of mirrors (`Vec<Named>`, `Map<_, Named>`, and their
//! optional forms) is mutable Ruby, so its accessor caches the converted container but builds a
//! fresh Array/Hash tree over the cached elements on every read: `result.results << doc` must not
//! reach the document, and the next read must not see it.
//!
//! The cached value lives behind [`magnus::value::Opaque`] so no raw Ruby object sits on the Rust
//! heap, and the struct's `DataTypeFunctions::mark` (enabled by `#[magnus(class = ..., mark)]` on
//! the `TypedData` derive) marks it, so the GC keeps it alive exactly as long as the wrapper.
//! `Clone`/`Deserialize` copy or skip the cache; both are safe because every clone refers to the
//! same immutable value.
//!
//! Fields that are cheap to read — primitives, durations, unit, and opaque `Arc` handles — keep
//! their direct getter; caching them would add a `RefCell` and a GC root for no gain.

use crate::codegen::shared::binding_fields;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

/// How a cached field's accessor hands the cached object back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CacheKind {
    /// A mirrored struct or enum, or an `Option` of one. The wrapper has no setters and its Rust
    /// value never changes, so the same object can be handed out on every read.
    Wrapper,
    /// A container of mirrored values. The converted container is cached, but each read builds a
    /// fresh Array/Hash tree over the cached elements so mutating the result cannot reach the
    /// document.
    Container,
}

/// A field whose conversion is cached, and how its accessor must hand the cache back.
pub(super) struct CachedField<'a> {
    pub field: &'a FieldDef,
    pub kind: CacheKind,
}

/// The companion field that caches a heavy field's converted Ruby object.
pub(super) fn cache_field_name(field_name: &str) -> String {
    format!("__alef_cached_{field_name}")
}

/// Whether `ty` transitively contains a mirrored struct/enum, i.e. a conversion that rebuilds Ruby
/// objects rather than copying a scalar.
fn contains_mirrored_named(ty: &TypeRef, opaque_types: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Named(name) => !opaque_types.contains(name.as_str()),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => contains_mirrored_named(inner, opaque_types),
        TypeRef::Map(key, value) => {
            contains_mirrored_named(key, opaque_types) || contains_mirrored_named(value, opaque_types)
        }
        TypeRef::Primitive(_)
        | TypeRef::String
        | TypeRef::Char
        | TypeRef::Bytes
        | TypeRef::Path
        | TypeRef::Json
        | TypeRef::Unit
        | TypeRef::Duration => false,
    }
}

/// How `ty` must be cached, or `None` when its conversion is a cheap copy that keeps the plain
/// getter.
fn cache_kind(ty: &TypeRef, opaque_types: &AHashSet<String>) -> Option<CacheKind> {
    match ty {
        // A mirrored struct/enum has no setters and never changes, so sharing it is unobservable.
        TypeRef::Named(name) if !opaque_types.contains(name.as_str()) => Some(CacheKind::Wrapper),
        TypeRef::Optional(inner) => cache_kind(inner, opaque_types),
        // A container of mirrors is mutable Ruby; cache the conversion but copy the container on
        // every read. A container of scalars is not cached at all.
        TypeRef::Vec(inner) if contains_mirrored_named(inner, opaque_types) => Some(CacheKind::Container),
        TypeRef::Map(key, value)
            if contains_mirrored_named(key, opaque_types) || contains_mirrored_named(value, opaque_types) =>
        {
            Some(CacheKind::Container)
        }
        _ => None,
    }
}

/// The fields of `typ`, in declaration order, that get a cached getter.
///
/// Filters exactly like the struct declaration and the accessor loop: a field excluded from the
/// binding, or carrying a trait-bridge handle that must not cross a thread boundary, has no
/// accessor and gets no cache.
pub(super) fn cached_fields<'a>(
    typ: &'a TypeDef,
    opaque_types: &AHashSet<String>,
    trait_bridges: &[TraitBridgeConfig],
) -> Vec<CachedField<'a>> {
    binding_fields(&typ.fields)
        .filter(|field| !is_thread_unsafe_field(field, trait_bridges))
        .filter_map(|field| cache_kind(&field.ty, opaque_types).map(|kind| CachedField { field, kind }))
        .collect()
}

fn is_thread_unsafe_field(field: &FieldDef, trait_bridges: &[TraitBridgeConfig]) -> bool {
    crate::codegen::generators::trait_bridge::is_bridge_handle_type_ref(&field.ty, trait_bridges)
}

/// Whether any mirrored struct needs the generated [`AlefCachedValue`] helper.
pub(super) fn api_has_cached_getters(api: &crate::core::ir::ApiSurface, opaque_types: &AHashSet<String>) -> bool {
    api.types
        .iter()
        .filter(|typ| !typ.is_trait && !typ.is_opaque)
        .any(|typ| binding_fields(&typ.fields).any(|field| cache_kind(&field.ty, opaque_types).is_some()))
}

/// Insert the cache-field initialisers into a core→binding `From` struct literal.
///
/// The literal is located as the last `Self {` in the impl (the fn signature's `-> Self {` is an
/// earlier occurrence) and its matching closing brace is found with a string-aware scan, since the
/// shared template's rendered output is not newline-formatted here (rustfmt runs later, on the
/// written file). Every cache field goes right before that closing brace; the template already
/// leaves a trailing comma after the last real field.
pub(super) fn init_caches_in_struct_literal(code: &str, cached: &[CachedField<'_>]) -> String {
    insert_cache_initialisers(code, cached)
}

/// Append the cache-field initialisers to the generated kwargs constructor's `Self { ... }`.
pub(super) fn init_caches_in_constructor(code: &str, cached: &[CachedField<'_>]) -> String {
    insert_cache_initialisers(code, cached)
}

fn insert_cache_initialisers(code: &str, cached: &[CachedField<'_>]) -> String {
    if cached.is_empty() {
        return code.to_string();
    }
    let Some(literal_open) = code.rfind("Self {") else {
        return code.to_string();
    };
    let brace = literal_open + "Self {".len() - 1;
    let Some(close) = find_matching_brace(code, brace) else {
        return code.to_string();
    };
    let initialisers: String = cached
        .iter()
        .map(|cached| format!(" {}: Default::default(),", cache_field_name(&cached.field.name)))
        .collect();
    let mut out = String::with_capacity(code.len() + initialisers.len());
    out.push_str(&code[..close]);
    out.push_str(&initialisers);
    out.push_str(&code[close..]);
    out
}

/// Index of the `}` matching the `{` at `open`, skipping string and char contents so a brace
/// inside `format!("{:?}")` is not counted.
fn find_matching_brace(code: &str, open: usize) -> Option<usize> {
    let bytes = code.as_bytes();
    if bytes.get(open) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut index = open;
    while index < bytes.len() {
        match bytes[index] {
            b'"' => index = skip_string(bytes, index),
            b'\'' => index = skip_char_or_lifetime(bytes, index),
            b'/' if bytes.get(index + 1) == Some(&b'/') => {
                index = bytes[index..]
                    .iter()
                    .position(|byte| *byte == b'\n')
                    .map_or(bytes.len(), |offset| index + offset);
            }
            b'/' if bytes.get(index + 1) == Some(&b'*') => {
                index = skip_block_comment(bytes, index + 2);
            }
            b'{' => {
                depth += 1;
                index += 1;
            }
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
                index += 1;
            }
            _ => index += 1,
        }
    }
    None
}

fn skip_string(bytes: &[u8], quotes: usize) -> usize {
    let mut index = quotes + 1;
    while index < bytes.len() {
        if bytes[index] == b'\\' {
            index += 2;
            continue;
        }
        if bytes[index] == b'"' {
            return index + 1;
        }
        index += 1;
    }
    bytes.len()
}

/// A `'` opens a char literal only when a closing `'` follows within a few bytes; otherwise it is a
/// lifetime (`&'a str`), which carries no braces and can be stepped over one byte at a time.
fn skip_char_or_lifetime(bytes: &[u8], quote: usize) -> usize {
    let mut index = quote + 1;
    while index < bytes.len() && index <= quote + 12 {
        match bytes[index] {
            b'\\' => {
                index += 2;
                continue;
            }
            b'\'' => return index + 1,
            b'{' | b'}' | b'\n' => return quote + 1,
            _ => index += 1,
        }
    }
    quote + 1
}

fn skip_block_comment(bytes: &[u8], start: usize) -> usize {
    let mut index = start;
    while index + 1 < bytes.len() {
        if bytes[index] == b'*' && bytes[index + 1] == b'/' {
            return index + 2;
        }
        index += 1;
    }
    bytes.len()
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod runtime_tests;
