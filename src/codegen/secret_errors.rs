//! Errors for data that decodes into a type holding a secret.
//!
//! serde quotes the value it refuses (`invalid type: string "..."`, `unknown variant ...`), so a
//! generated decode into a type that holds an `alef(sensitive)` field, at any depth, replaces the
//! parser's message before anything reports it.
//!
//! Every Rust-emitting backend records the secret-bearing types of its API surface for the length
//! of a generation run. Templates then append one of the `redact*` filters to the decode call, and
//! Rust emitters call the functions of the same names. Each yields nothing for a type without a
//! secret.

use crate::core::ir::{ApiSurface, FieldDef, TypeRef};
use ahash::AHashSet;
use std::cell::RefCell;

const OMITTED: &str = "(details omitted: they can quote a secret)";

thread_local! {
    static SECRET_BEARING: RefCell<AHashSet<String>> = RefCell::new(AHashSet::new());
}

pub(crate) struct SecretBearingTypes(AHashSet<String>);

impl Drop for SecretBearingTypes {
    fn drop(&mut self) {
        SECRET_BEARING.set(std::mem::take(&mut self.0));
    }
}

/// Record the types that hold a secret for as long as the returned value lives.
#[must_use]
pub(crate) fn record_secret_bearing_types(api: &ApiSurface) -> SecretBearingTypes {
    SecretBearingTypes(SECRET_BEARING.replace(secret_bearing_types(api)))
}

/// The identifiers of a Rust type expression such as `Option<Vec<core::Config>>`.
fn identifiers(type_expr: &str) -> impl Iterator<Item = &str> {
    type_expr
        .split(|c: char| !c.is_alphanumeric() && c != '_')
        .filter(|identifier| !identifier.is_empty())
}

/// The first secret-bearing type the type expression names.
pub(crate) fn secret_type_in(type_expr: &str) -> Option<String> {
    SECRET_BEARING.with_borrow(|names| {
        identifiers(type_expr)
            .find(|identifier| names.contains(*identifier))
            .map(str::to_string)
    })
}

/// True when the type expression names a type that holds a secret, directly or through another.
pub(crate) fn is_secret_bearing(type_expr: &str) -> bool {
    secret_type_in(type_expr).is_some()
}

/// True when any type of the recorded surface holds a secret, for helpers generic over the type.
pub(crate) fn has_secret_bearing_types() -> bool {
    SECRET_BEARING.with_borrow(|names| !names.is_empty())
}

/// Every recorded secret-bearing type in name order, for helpers that test the type at run time.
pub(crate) fn secret_bearing_type_names() -> Vec<String> {
    let mut names: Vec<String> = SECRET_BEARING.with_borrow(|names| names.iter().cloned().collect());
    names.sort();
    names
}

/// The `format!` call that describes a refused `serde_json` document by position only.
pub(crate) fn json_message(name: &str) -> String {
    format!("format!(\"invalid JSON for {name} at line {{}} column {{}} {OMITTED}\", e.line(), e.column())")
}

/// The message for a refused value that has no position, such as a JavaScript or JSON value.
pub(crate) fn value_message(name: &str) -> String {
    format!("invalid value for {name} {OMITTED}")
}

/// Suffix for a `Result<_, serde_json::Error>`: turns the error into a `String` without the input.
pub(crate) fn redact_json(type_expr: &str) -> String {
    secret_type_in(type_expr)
        .map(|name| format!(".map_err(|e| {})", json_message(&name)))
        .unwrap_or_default()
}

/// [`redact_json`] that keeps the error a `serde_json::Error`, for callers that convert it.
pub(crate) fn redact_serde(type_expr: &str) -> String {
    secret_type_in(type_expr)
        .map(|name| {
            format!(
                ".map_err(|e| <serde_json::Error as serde::de::Error>::custom({}))",
                json_message(&name)
            )
        })
        .unwrap_or_default()
}

/// Suffix for any other decode `Result`: turns the error into a `String` without the input.
pub(crate) fn redact_value(type_expr: &str) -> String {
    secret_type_in(type_expr)
        .map(|name| format!(".map_err(|_| String::from(\"{}\"))", value_message(&name)))
        .unwrap_or_default()
}

/// The names of the types an IR type refers to, as a type expression the functions above accept.
pub(crate) fn named_in(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Named(name) => name.clone(),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => named_in(inner),
        TypeRef::Map(key, value) => format!("{}, {}", named_in(key), named_in(value)),
        _ => String::new(),
    }
}

/// Make `redact_json`, `redact_serde` and `redact_value` available to templates.
pub(crate) fn add_filters(env: &mut minijinja::Environment<'_>) {
    env.add_filter("redact_json", |type_expr: String| redact_json(&type_expr));
    env.add_filter("redact_serde", |type_expr: String| redact_serde(&type_expr));
    env.add_filter("redact_value", |type_expr: String| redact_value(&type_expr));
}

/// True when `original_type`, the spelling sanitization replaced, names one of `secrets`.
fn originally_reaches(field: &FieldDef, secrets: &AHashSet<String>) -> bool {
    field
        .original_type
        .as_deref()
        .is_some_and(|original| identifiers(original).any(|identifier| secrets.contains(identifier)))
}

/// Every struct, enum and error that has a sensitive field or variant, or a field that reaches one.
fn secret_bearing_types(api: &ApiSurface) -> AHashSet<String> {
    let structs = api.types.iter().map(|item| {
        let fields: Vec<&FieldDef> = item.fields.iter().collect();
        (item.name.as_str(), false, fields)
    });
    let enums = api.enums.iter().map(|item| {
        let sensitive_variant = item.variants.iter().any(|variant| variant.sensitive);
        let fields: Vec<&FieldDef> = item.variants.iter().flat_map(|variant| &variant.fields).collect();
        (item.name.as_str(), sensitive_variant, fields)
    });
    let errors = api.errors.iter().map(|item| {
        let fields: Vec<&FieldDef> = item.variants.iter().flat_map(|variant| &variant.fields).collect();
        (item.name.as_str(), false, fields)
    });
    let items: Vec<(&str, bool, Vec<&FieldDef>)> = structs.chain(enums).chain(errors).collect();

    let mut found: AHashSet<String> = items
        .iter()
        .filter(|(_, sensitive_variant, fields)| *sensitive_variant || fields.iter().any(|field| field.sensitive))
        .map(|(name, ..)| (*name).to_string())
        .collect();
    // Grow to a fixed point, which also ends for types that refer to each other. ~keep
    loop {
        let reaching: Vec<String> = items
            .iter()
            .filter(|(name, ..)| !found.contains(*name))
            .filter(|(_, _, fields)| {
                fields.iter().any(|field| {
                    found.iter().any(|secret| field.ty.references_named(secret)) || originally_reaches(field, &found)
                })
            })
            .map(|(name, ..)| (*name).to_string())
            .collect();
        if reaching.is_empty() {
            return found;
        }
        found.extend(reaching);
    }
}

#[cfg(test)]
mod tests;
