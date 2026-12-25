//! Cached PHP host objects for class-backed getters (alef#1044).
//!
//! `get_results()` / `get_tables()` / `get_images()` used to run `self.field.clone()`, which
//! rebuilt every element as a new PHP object on each read. The cache stores the array or object
//! as a [`Zval`] once and the getter hands back a refcounted [`Zval::shallow_clone`]; repeated
//! reads share the same host objects instead of re-cloning the whole result.
//!
//! The cache is a plain per-instance `RefCell`: `Clone` gives a binding clone its own empty cache
//! (see `crate::backends::php::gen_bindings::types::structs::clone_impl`), so a value derived from a
//! clone can never hand a sibling the parent's view. A `Zval` is request-scoped and holds no
//! thread-safe refcount, so it stays inside the class instance, which PHP drops at request end.
//! `#[serde(skip)]` keeps it out of the wire shape; it is an accelerator, never data.

use crate::core::ir::{FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

/// One field's PHP host-object cache.
#[derive(Clone)]
pub(crate) struct ViewCache {
    /// The binding field the getter reads.
    pub(crate) field: String,
    /// The hidden struct field that stores the rendered `Zval`.
    pub(crate) cache_field: String,
    /// Whether the field is stored as an `Option`.
    pub(crate) optional: bool,
}

impl ViewCache {
    /// The explicit initializer for a struct literal.
    ///
    /// Not `..Default::default()`: a type with a custom core `Default` gets a delegating
    /// `Default` impl that rebuilds the binding through `From<core>`, so spreading the type's
    /// own default inside that `From` would recurse forever.
    pub(crate) fn initializer(&self) -> String {
        format!("{}: ::core::default::Default::default()", self.cache_field)
    }

    /// The `(return type, body)` of the getter.
    ///
    /// The first read renders the stored value into PHP objects once; every later read returns a
    /// refcounted [`Zval`]. `shallow_clone` bumps the array/object reference count, so PHP's own
    /// copy-on-write still isolates a caller's writes to the array while the elements are the
    /// same host objects.
    pub(crate) fn getter(&self) -> (String, String) {
        let field = &self.field;
        let cache = &self.cache_field;
        let into_zval =
            format!("::ext_php_rs::convert::IntoZval::into_zval(self.{field}.clone(), false).unwrap_or_default()");
        if self.optional {
            (
                "Option<::ext_php_rs::types::Zval>".to_string(),
                format!(
                    // `?` on the borrow both proves the value is present and reads it, so the
                    // generated crate stays clean under `clippy::question_mark` (-D warnings).
                    "self.{field}.as_ref()?;\n    \
                     if let Some(view) = self.{cache}.borrow().as_ref() {{\n        \
                     return Some(view.shallow_clone());\n    }}\n    \
                     let value = self.{field}.clone()?;\n    \
                     let view = ::ext_php_rs::convert::IntoZval::into_zval(value, false).unwrap_or_default();\n    \
                     *self.{cache}.borrow_mut() = Some(view.shallow_clone());\n    Some(view)"
                ),
            )
        } else {
            (
                "::ext_php_rs::types::Zval".to_string(),
                format!(
                    "if let Some(view) = self.{cache}.borrow().as_ref() {{\n        \
                     return view.shallow_clone();\n    }}\n    \
                     let view = {into_zval};\n    \
                     *self.{cache}.borrow_mut() = Some(view.shallow_clone());\n    view"
                ),
            )
        }
    }
}

/// The hidden struct field that stores a field's cached PHP view.
pub(crate) fn cache_field(field: &str) -> String {
    format!("__alef_{field}_view")
}

/// Append the hidden host-object caches to the generated `#[php_class]` struct.
///
/// The shared struct generator only knows the IR fields, so the accelerator fields are inserted
/// into its output here. `#[serde(skip)]` keeps them out of the wire shape; `Default` fills them.
/// `gen_struct_with_per_field_attrs` always derives `serde::Serialize`/`Deserialize` for a PHP
/// binding struct, so the skip attribute is always valid.
pub(crate) fn inject_view_cache_fields(rendered: String, type_name: &str, caches: &[ViewCache]) -> String {
    if caches.is_empty() {
        return rendered;
    }
    let marker = format!("pub struct {type_name} {{");
    let Some(start) = rendered.find(&marker) else {
        return rendered;
    };
    let body_start = start + marker.len();
    let Some(close) = rendered[body_start..].find("\n}").map(|offset| body_start + offset) else {
        return rendered;
    };
    let mut insertion = String::new();
    for cache in caches {
        insertion.push_str("    #[serde(skip)]\n");
        insertion.push_str(&format!(
            "    pub(crate) {}: ::std::cell::RefCell<::std::option::Option<::ext_php_rs::types::Zval>>,\n",
            cache.cache_field
        ));
    }
    let mut out = rendered;
    out.insert_str(close, &format!("\n{insertion}"));
    out
}

/// The manual `Clone` impl for a binding struct that carries a view cache.
///
/// `ext_php_rs::types::Zval` is not `Clone`, so the derived `Clone` cannot exist on a struct with
/// a cache field. Beyond compiling, a clone must *not* copy the cache: two instances whose fields
/// start equal may diverge (a wither or setter on the clone assigns one field), and a shared cache
/// would then hand one instance the other's rendered value. An empty cache is always correct -- the
/// next read re-renders from that instance's own fields.
pub(crate) fn clone_impl(typ: &TypeDef, caches: &[ViewCache]) -> String {
    let mut fields = String::new();
    for field in crate::codegen::shared::binding_fields(&typ.fields) {
        fields.push_str(&format!("            {}: self.{}.clone(),\n", field.name, field.name));
    }
    for field in crate::codegen::skipped_fields::carried_skipped_fields(typ) {
        fields.push_str(&format!(
            "            {}: self.{}.clone(),\n",
            crate::codegen::skipped_fields::carried_field_name(&field.name),
            crate::codegen::skipped_fields::carried_field_name(&field.name)
        ));
    }
    for cache in caches {
        fields.push_str(&format!(
            "            {}: ::core::default::Default::default(),\n",
            cache.cache_field
        ));
    }
    format!(
        "\nimpl ::core::clone::Clone for {} {{\n    fn clone(&self) -> Self {{\n        Self {{\n{fields}        }}\n    }}\n}}\n",
        typ.name
    )
}

/// Append explicit cache initializers to a constructor's `Self { … }` literal.
///
/// Explicit fields rather than `..Default::default()`: a type with a custom core `Default` has a
/// delegating `Default` impl, so spreading it here would rebuild the binding through `From<core>`
/// and recurse. The cache fields are `Default`, so each initializer is cheap.
pub(crate) fn insert_initializers(source: String, initializers: &str) -> String {
    if initializers.is_empty() {
        return source;
    }
    let Some(literal) = source.rfind("Self {") else {
        return source;
    };
    let Some(close) = matching_brace(&source, literal) else {
        return source;
    };
    // Nothing may follow a struct update base, so the initializers go in front of one.
    let body = source[..close].trim_end();
    if let Some(fields) = body.strip_suffix("..Default::default()") {
        let spread = fields.len();
        return format!(
            "{}{initializers},\n            {}",
            &source[..spread],
            &source[spread..]
        );
    }
    let previous = source[..close].chars().last();
    let mut out = String::with_capacity(source.len() + initializers.len() + 16);
    out.push_str(&source[..close]);
    if previous != Some(',') && !previous.is_some_and(char::is_whitespace) {
        out.push(',');
    }
    out.push_str("\n        ");
    out.push_str(initializers);
    out.push_str(",\n    ");
    out.push_str(&source[close..]);
    out
}

/// The byte index of the `}` matching the first `{` at or after `start`, ignoring braces inside
/// string and character literals.
fn matching_brace(source: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut opened = false;
    let mut in_string = false;
    let mut in_char = false;
    let mut escaped = false;
    for (offset, ch) in source[start..].char_indices() {
        if in_string || in_char {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if (in_string && ch == '"') || (in_char && ch == '\'') {
                in_string = false;
                in_char = false;
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '\'' => in_char = true,
            '{' => {
                depth += 1;
                opened = true;
            }
            '}' => {
                depth -= 1;
                if opened && depth == 0 {
                    return Some(start + offset);
                }
            }
            _ => {}
        }
    }
    None
}

/// Every class-backed field of `typ` that needs a cached getter.
pub(crate) fn view_caches(
    typ: &TypeDef,
    untagged_data_enum_names: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    opaque_types: &AHashSet<String>,
    bridge_type_aliases: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
) -> Vec<ViewCache> {
    // A newtype is emitted as a one-field `Self { _0: … }`; the cache field would not fit that
    // shape and the shared conversion literal, so it keeps its plain getter. ~keep
    if crate::codegen::conversions::helpers::is_newtype(typ) {
        return Vec::new();
    }
    typ.fields
        .iter()
        .filter(|field| super::constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
        .filter_map(|field| {
            cache_for_field(
                field,
                untagged_data_enum_names,
                enum_names,
                opaque_types,
                bridge_type_aliases,
            )
        })
        .collect()
}

fn cache_for_field(
    field: &FieldDef,
    untagged_data_enum_names: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    opaque_types: &AHashSet<String>,
    bridge_type_aliases: &AHashSet<String>,
) -> Option<ViewCache> {
    let is_optional_ref = matches!(field.ty, TypeRef::Optional(_));
    let optional = field.optional || is_optional_ref;
    let base = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        ty => ty,
    };
    let class = match base {
        TypeRef::Named(name) => name,
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(name) => name,
            _ => return None,
        },
        _ => return None,
    };
    // Enums cross as `String` (unit variants) or `serde_json::Value` (untagged), opaque handles
    // keep their existing ownership semantics, and bridge aliases are read through their wither
    // methods. None of those has a stable PHP class we can cache here.
    if enum_names.contains(class.as_str())
        || opaque_types.contains(class.as_str())
        || bridge_type_aliases.contains(class.as_str())
        || untagged_data_enum_names.contains(class.as_str())
    {
        return None;
    }
    Some(ViewCache {
        field: field.name.clone(),
        cache_field: cache_field(&field.name),
        optional,
    })
}

#[cfg(test)]
mod tests {
    use super::insert_initializers;

    #[test]
    fn should_insert_the_cache_initializers_before_a_struct_update_base() {
        let source = "Self {\n    name,\n    ..Default::default()\n}".to_string();

        assert_eq!(
            insert_initializers(source, "cache: ::core::default::Default::default()"),
            "Self {\n    name,\n    cache: ::core::default::Default::default(),\n            ..Default::default()\n}"
        );
    }
}
