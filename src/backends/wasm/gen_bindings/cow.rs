//! Copy-on-write storage for generated wasm-bindgen classes (alef#1044).
//!
//! A generated class used to store its fields inline, so a getter returning another class (or a
//! `Vec` of them) deep-cloned the whole nested value on every read: reading `result.results` in a
//! loop rebuilt every document, page, table and image once per iteration, quadratic in the result
//! size.
//!
//! The exported class now holds its data in a plain mirror struct behind an `Rc` and dereferences
//! to it:
//!
//! - `Clone` is one refcount bump, so a getter hands wasm-bindgen a **fresh** handle without
//!   copying the payload. Each handle is independently freeable, which a shared `JsValue` is not:
//!   `free()` zeroes that object's pointer, and a cached handle returned afterwards would be dead.
//! - `DerefMut` goes through `Rc::make_mut`, so the first write through a returned handle clones
//!   the mirror once and leaves the parent untouched. That is the detached-copy contract the
//!   getters have always documented, preserved exactly.
//!
//! `Rc` rather than `Arc`: wasm is single-threaded and `wasm-bindgen` classes are not `Send`.
//! The mirror is `pub` only because `Deref::Target` cannot be more private than the exported class
//! that dereferences to it; `#[doc(hidden)]` keeps it out of the documentation surface.

use crate::core::ir::TypeDef;
use ahash::AHashSet;

/// The hidden field an exported class uses to hold its shared data.
pub(in crate::backends::wasm::gen_bindings) const COW_FIELD: &str = "__alef_inner";

/// The name of a class's data mirror, without the backend prefix.
///
/// The conversion generators prepend the backend prefix themselves, so the mirror follows the
/// ordinary `{prefix}{name}` rule. The `Alef` prefix keeps a generated mirror from colliding with
/// a consumer type's own binding class, and the loop covers a consumer type literally named
/// `Alef{Name}Data`.
pub(in crate::backends::wasm::gen_bindings) fn value_type_name(
    typ: &TypeDef,
    prefix: &str,
    api_types: &[TypeDef],
) -> String {
    let taken: AHashSet<String> = api_types
        .iter()
        .map(|candidate| format!("{prefix}{}", candidate.name))
        .collect();
    let mut name = format!("Alef{}Data", typ.name);
    while taken.contains(&format!("{prefix}{name}")) {
        name.push('_');
    }
    name
}

/// Render the mirror struct, the exported class, and the `Clone`/`Deref`/`DerefMut` glue.
///
/// `fields` is the exact field list the class stores, in declaration order. `derives_default` is
/// the same answer the previous inline struct used: a type whose core `Default` must delegate
/// through `From<core>` gets no mirror `Default` here, because its own `impl Default` is emitted
/// separately.
pub(in crate::backends::wasm::gen_bindings) fn render_storage(
    rustdoc: &str,
    wrapper_name: &str,
    value_name: &str,
    fields: &[(String, String)],
    derives_default: bool,
) -> String {
    let mut out = String::with_capacity(512);
    out.push_str("#[doc(hidden)]\n#[derive(Clone");
    if derives_default {
        out.push_str(", Default");
    }
    out.push_str(")]\n");
    out.push_str(&format!("pub struct {value_name} {{\n"));
    for (name, ty) in fields {
        out.push_str(&format!("    {name}: {ty},\n"));
    }
    out.push_str("}\n\n");
    // The rustdoc documents the exported class, so it must sit immediately before it rather than
    // before the hidden mirror.
    out.push_str(rustdoc);
    out.push_str(&format!(
        "#[wasm_bindgen]\npub struct {wrapper_name} {{\n    {COW_FIELD}: ::std::rc::Rc<{value_name}>,\n}}\n\n\
         impl ::std::clone::Clone for {wrapper_name} {{\n    fn clone(&self) -> Self {{\n        \
         Self {{ {COW_FIELD}: ::std::rc::Rc::clone(&self.{COW_FIELD}) }}\n    }}\n}}\n\n\
         impl ::core::ops::Deref for {wrapper_name} {{\n    type Target = {value_name};\n    \
         fn deref(&self) -> &Self::Target {{\n        &self.{COW_FIELD}\n    }}\n}}\n\n\
         impl ::core::ops::DerefMut for {wrapper_name} {{\n    \
         fn deref_mut(&mut self) -> &mut Self::Target {{\n        \
         ::std::rc::Rc::make_mut(&mut self.{COW_FIELD})\n    }}\n}}\n"
    ));
    if derives_default {
        out.push_str(&format!(
            "\nimpl ::core::default::Default for {wrapper_name} {{\n    fn default() -> Self {{\n        \
             Self {{ {COW_FIELD}: ::std::rc::Rc::new(<{value_name} as ::core::default::Default>::default()) }}\n    }}\n}}\n"
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typ(name: &str) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn value_type_is_namespaced_away_from_the_exported_class() {
        assert_eq!(
            value_type_name(&typ("Palette"), "Wasm", &[typ("Palette")]),
            "AlefPaletteData"
        );
    }

    /// A consumer type literally named `Alef{Name}Data` would otherwise make the mirror collide
    /// with that type's own exported class.
    #[test]
    fn value_type_avoids_a_consumer_type_with_the_same_binding_name() {
        let api = [typ("Palette"), typ("AlefPaletteData")];
        let name = value_type_name(&typ("Palette"), "Wasm", &api);
        assert_ne!(format!("Wasm{name}"), "WasmAlefPaletteData");
        assert!(!api.iter().any(|t| format!("Wasm{}", t.name) == format!("Wasm{name}")));
    }
}
