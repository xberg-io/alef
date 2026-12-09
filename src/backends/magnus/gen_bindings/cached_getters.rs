//! Cache the Ruby object a mirrored field converts to, so a repeated getter does not rebuild it.
//!
//! A generated accessor returns an owned clone of its field: `fn results(&self) -> Vec<Document>`
//! deep-clones every document, page, table and image in the result, and a `String` accessor copies
//! its whole payload. A loop like `result.results.each { |item| item.content }` therefore
//! re-clones the entire result once per element, i.e. quadratic in the result size (#1044).
//!
//! A mirrored struct is never mutated after construction: generated methods copy their fields into
//! a core value and do not write back, and no accessor exists that could assign a field. The
//! converted Ruby object can therefore be built once and handed out again on later reads. A heavy
//! field gains a `__alef_cached_<name>: AlefCachedValue` companion on the wrapped struct, and its
//! accessor converts on the first read only.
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

/// The companion field that caches a heavy field's converted Ruby object.
pub(super) fn cache_field_name(field_name: &str) -> String {
    format!("__alef_cached_{field_name}")
}

/// Whether a field's value is expensive enough to build that it is worth caching.
///
/// Opaque types are skipped: their binding value is an `Arc`-backed handle whose `Clone` is cheap,
/// and several are `unsendable` wrappers the host does not own.
fn is_heavy_type(ty: &TypeRef, opaque_types: &AHashSet<String>) -> bool {
    match ty {
        // Each of these copies its whole contents into a fresh Ruby object per read.
        TypeRef::String | TypeRef::Json | TypeRef::Bytes | TypeRef::Path | TypeRef::Char => true,
        // A container builds a fresh Ruby Array/Hash and clones every element per read.
        TypeRef::Vec(_) | TypeRef::Map(_, _) => true,
        TypeRef::Optional(inner) => is_heavy_type(inner, opaque_types),
        // A mirrored struct/enum clones all of its fields per read; an opaque handle does not.
        TypeRef::Named(name) => !opaque_types.contains(name.as_str()),
        TypeRef::Primitive(_) | TypeRef::Duration | TypeRef::Unit => false,
    }
}

/// The heavy fields of `typ`, in declaration order, that get a cached getter.
///
/// Filters exactly like the struct declaration and the accessor loop: a field excluded from the
/// binding, or carrying a trait-bridge handle that must not cross a thread boundary, has no
/// accessor and gets no cache.
pub(super) fn cached_fields<'a>(
    typ: &'a TypeDef,
    opaque_types: &AHashSet<String>,
    trait_bridges: &[TraitBridgeConfig],
) -> Vec<&'a FieldDef> {
    binding_fields(&typ.fields)
        .filter(|field| !is_thread_unsafe_field(field, trait_bridges))
        .filter(|field| is_heavy_type(&field.ty, opaque_types))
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
        .any(|typ| binding_fields(&typ.fields).any(|field| is_heavy_type(&field.ty, opaque_types)))
}

/// Insert the cache-field initialisers into a core→binding `From` struct literal.
///
/// The literal is located as the last `Self {` in the impl (the fn signature's `-> Self {` is an
/// earlier occurrence) and its matching closing brace is found with a string-aware scan, since the
/// shared template's rendered output is not newline-formatted here (rustfmt runs later, on the
/// written file). Every cache field goes right before that closing brace; the template already
/// leaves a trailing comma after the last real field.
pub(super) fn init_caches_in_struct_literal(code: &str, cached: &[&FieldDef]) -> String {
    insert_cache_initialisers(code, cached)
}

/// Append the cache-field initialisers to the generated kwargs constructor's `Self { ... }`.
pub(super) fn init_caches_in_constructor(code: &str, cached: &[&FieldDef]) -> String {
    insert_cache_initialisers(code, cached)
}

fn insert_cache_initialisers(code: &str, cached: &[&FieldDef]) -> String {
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
        .map(|field| format!(" {}: Default::default(),", cache_field_name(&field.name)))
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
