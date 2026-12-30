//! Python comparisons for types whose Rust source implements the comparison traits.
//!
//! The bindings and the `.pyi` stubs both ask this module which types compare and how.

use crate::codegen::generators::{enum_has_data_variants, type_needs_mutex, type_needs_tokio_mutex};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, CoreWrapper, EnumDef, TypeDef, TypeRef, ValueTrait};
use ahash::AHashSet;
use std::collections::BTreeSet;

/// How a wrapper reaches the core value it compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CoreValue {
    /// The wrapper holds the core value in `inner`.
    Inner,
    /// The wrapper mirrors the fields; the core value at this path is rebuilt from them.
    Rebuilt(String),
}

/// The comparisons one wrapper class gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Comparisons {
    pub(super) value: CoreValue,
    ordered: bool,
    hashed: bool,
}

fn declared<'a>(api: &'a ApiSurface, rust_path: &str, original: &str) -> Option<&'a BTreeSet<ValueTrait>> {
    let traits = &api.docs_only.value_traits;
    traits.get(original).or_else(|| traits.get(rust_path))
}

/// Warn when a struct's comparison traits, or a fieldless enum's ordering, do not reach Python.
pub(super) fn warn_unbound(rust_path: &str, original: &str, api: &ApiSurface) {
    let comparisons = declared(api, rust_path, original).map(|traits| {
        let compares = |item: &&ValueTrait| **item != ValueTrait::Serialize;
        traits.iter().filter(compares).collect::<Vec<_>>()
    });
    if let Some(traits) = comparisons.filter(|traits| !traits.is_empty()) {
        tracing::warn!("comparisons {traits:?} of `{rust_path}` are not bound");
    }
}

fn comparisons(traits: &BTreeSet<ValueTrait>, value: CoreValue) -> Option<Comparisons> {
    traits.contains(&ValueTrait::PartialEq).then(|| Comparisons {
        value,
        ordered: traits.contains(&ValueTrait::PartialOrd),
        hashed: traits.contains(&ValueTrait::Hash),
    })
}

/// Comparisons of a data enum wrapper. Fieldless enums keep the `eq`/`eq_int` they already have.
pub(super) fn enum_comparisons(enum_def: &EnumDef, api: &ApiSurface) -> Option<Comparisons> {
    if !enum_has_data_variants(enum_def) {
        return None;
    }
    let traits = declared(api, &enum_def.rust_path, &enum_def.original_rust_path)?;
    comparisons(traits, CoreValue::Inner)
}

/// Comparisons of a struct wrapper. A mirrored struct gets them only when rebuilding the core value
/// keeps every field, so that two different values never compare equal. `convertible` is
/// [`convertible_types`](crate::codegen::conversions::convertible_types) of `api`.
pub(super) fn type_comparisons(
    typ: &TypeDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    convertible: &AHashSet<String>,
) -> Option<Comparisons> {
    if typ.is_trait {
        return None;
    }
    let traits = declared(api, &typ.rust_path, &typ.original_rust_path)?;
    let value = if typ.is_opaque {
        if typ.has_lifetime_params || type_needs_mutex(typ) || type_needs_tokio_mutex(typ) {
            return None;
        }
        CoreValue::Inner
    } else {
        if !crate::codegen::conversions::can_generate_conversion(typ, convertible)
            || !rebuilds_exactly(typ, api, &mut AHashSet::new())
        {
            return None;
        }
        CoreValue::Rebuilt(crate::codegen::conversions::core_type_path(
            typ,
            &config.core_import_name(),
        ))
    };
    comparisons(traits, value)
}

fn rebuilds_exactly<'a>(typ: &'a TypeDef, api: &'a ApiSurface, seen: &mut AHashSet<&'a str>) -> bool {
    if typ.is_opaque
        || typ.is_trait
        || typ.has_private_fields
        || !typ.private_fields.is_empty()
        || typ.has_stripped_cfg_fields
        || typ.has_lifetime_params
    {
        return false;
    }
    if !seen.insert(&typ.name) {
        return true;
    }
    typ.fields.iter().all(|field| {
        !field.sanitized
            && !field.binding_excluded
            && field.cfg.is_none()
            && field.newtype_wrapper.is_none()
            && matches!(field.core_wrapper, CoreWrapper::None | CoreWrapper::Cow)
            && field.vec_inner_core_wrapper == CoreWrapper::None
            && ref_rebuilds_exactly(&field.ty, api, seen)
    })
}

/// `Duration`, `Path`, `Json` and `char` are left out: their binding form drops information.
fn ref_rebuilds_exactly<'a>(ty: &'a TypeRef, api: &'a ApiSurface, seen: &mut AHashSet<&'a str>) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Bytes | TypeRef::Unit => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => ref_rebuilds_exactly(inner, api, seen),
        TypeRef::Map(key, value) => ref_rebuilds_exactly(key, api, seen) && ref_rebuilds_exactly(value, api, seen),
        TypeRef::Named(name) => {
            if let Some(typ) = api.types.iter().find(|t| &t.name == name) {
                return rebuilds_exactly(typ, api, seen);
            }
            api.enums.iter().find(|e| &e.name == name).is_some_and(|e| {
                if enum_has_data_variants(e) {
                    e.is_clone
                } else {
                    e.excluded_variants.is_empty() && e.variants.iter().all(|v| !v.originally_had_data_fields)
                }
            })
        }
        TypeRef::Path | TypeRef::Json | TypeRef::Duration | TypeRef::Char => false,
    }
}

impl Comparisons {
    /// The `#[pymethods]` entries delegating to the Rust traits.
    pub(super) fn rust_methods(&self) -> String {
        let (prelude, lhs, rhs) = match &self.value {
            CoreValue::Inner => (String::new(), "self.inner", "other.inner"),
            CoreValue::Rebuilt(path) => (format!("        let lhs = {path}::from(self.clone());\n"), "lhs", "rhs"),
        };
        let both = match &self.value {
            CoreValue::Inner => String::new(),
            CoreValue::Rebuilt(path) => format!("{prelude}        let rhs = {path}::from(other.clone());\n"),
        };
        let mut operators = vec![("__eq__", "==")];
        if self.ordered {
            operators.extend([("__lt__", "<"), ("__le__", "<="), ("__gt__", ">"), ("__ge__", ">=")]);
        }
        let mut out: String = operators
            .into_iter()
            .map(|(name, operator)| {
                format!(
                    "\n    fn {name}(&self, other: &Self) -> bool {{\n{both}        {lhs} {operator} {rhs}\n    }}\n"
                )
            })
            .collect();
        if self.hashed {
            out.push_str(&format!(
                "\n    fn __hash__(&self) -> u64 {{\n{prelude}        \
                 let mut hasher = std::collections::hash_map::DefaultHasher::new();\n        \
                 std::hash::Hash::hash(&{lhs}, &mut hasher);\n        \
                 std::hash::Hasher::finish(&hasher)\n    }}\n"
            ));
        }
        out
    }

    /// The matching `.pyi` declarations for the class `name`.
    pub(super) fn stub_methods(&self, name: &str) -> String {
        let mut lines = vec!["    def __eq__(self, other: object) -> bool: ...".to_string()];
        if self.ordered {
            lines.extend(
                ["__lt__", "__le__", "__gt__", "__ge__"]
                    .map(|operator| format!("    def {operator}(self, other: {name}) -> bool: ...")),
            );
        }
        if self.hashed {
            lines.push("    def __hash__(self) -> int: ...".to_string());
        }
        lines.join("\n")
    }
}
