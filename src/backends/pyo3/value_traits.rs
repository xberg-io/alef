//! Python comparisons for types whose Rust source implements the comparison traits.
//!
//! The bindings and the `.pyi` stubs both ask this module which types compare and how.

use crate::codegen::cfg::is_host_owned_rust_path;
use crate::codegen::generators::{enum_has_data_variants, type_needs_mutex, type_needs_tokio_mutex};
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, CoreWrapper, DefaultValue, EnumDef, TypeDef, TypeRef, ValueTrait};
use ahash::AHashSet;
use std::collections::{BTreeMap, BTreeSet};

/// How a wrapper reaches the core value it compares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum CoreValue {
    /// The wrapper holds the core value in `inner`.
    Inner,
    /// The wrapper mirrors the fields; the core value at this path is rebuilt from them.
    Rebuilt(String),
}

/// The `#[cfg]` predicate a comparison sits behind, if any.
type Gate = Option<String>;

/// The comparisons one wrapper class gets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Comparisons {
    pub(super) value: CoreValue,
    equality: Gate,
    ordering: Option<Gate>,
    hashing: Option<Gate>,
}

/// The traits one type implements, and the gates of those only some builds have.
#[derive(Default)]
struct Declared {
    traits: BTreeMap<ValueTrait, Gate>,
}

/// `Serialize` is recorded with the comparison traits but is not one.
fn is_comparison(implemented: &&ValueTrait) -> bool {
    **implemented != ValueTrait::Serialize
}

fn declared(api: &ApiSurface, config: &ResolvedCrateConfig, rust_path: &str, original: &str) -> Declared {
    let docs = &api.docs_only;
    let mut declared = Declared::default();
    // Only the crate that owns the type has features the binding can name. ~keep
    if crate::codegen::cfg::is_host_owned_rust_path(&config.core_import_name(), rust_path)
        && let Some(gated) = docs
            .gated_value_traits
            .get(original)
            .or_else(|| docs.gated_value_traits.get(rust_path))
    {
        declared.traits.extend(
            gated
                .iter()
                .filter(|(implemented, _)| is_comparison(implemented))
                .map(|(implemented, gate)| (*implemented, Some(gate.clone()))),
        );
    }
    if let Some(traits) = docs
        .value_traits
        .get(original)
        .or_else(|| docs.value_traits.get(rust_path))
    {
        declared.traits.extend(
            traits
                .iter()
                .filter(is_comparison)
                .map(|implemented| (*implemented, None)),
        );
    }
    declared
}

impl Declared {
    fn comparisons(&self, value: CoreValue) -> Option<Comparisons> {
        Some(Comparisons {
            value,
            equality: self.traits.get(&ValueTrait::PartialEq)?.clone(),
            ordering: self.traits.get(&ValueTrait::PartialOrd).cloned(),
            hashing: self.traits.get(&ValueTrait::Hash).cloned(),
        })
    }

    fn names(&self) -> BTreeSet<ValueTrait> {
        self.traits.keys().copied().collect()
    }
}

/// Warn about gated comparisons of a type from another crate, whose features the binding cannot name.
pub(super) fn warn_foreign_gates(api: &ApiSurface, config: &ResolvedCrateConfig, rust_path: &str, original: &str) {
    let docs = &api.docs_only;
    let gated = docs
        .gated_value_traits
        .get(original)
        .or_else(|| docs.gated_value_traits.get(rust_path));
    let gated: Vec<_> = gated
        .into_iter()
        .flat_map(|traits| traits.keys())
        .filter(is_comparison)
        .collect();
    if !gated.is_empty() && !crate::codegen::cfg::is_host_owned_rust_path(&config.core_import_name(), rust_path) {
        tracing::warn!(
            "comparisons {gated:?} of `{rust_path}` are not bound: they are gated in a crate the binding cannot gate on"
        );
    }
}

/// Comparisons of a data enum wrapper.
pub(super) fn enum_comparisons(
    enum_def: &EnumDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> Option<Comparisons> {
    if !enum_has_data_variants(enum_def) {
        return None;
    }
    declared(api, config, &enum_def.rust_path, &enum_def.original_rust_path).comparisons(CoreValue::Inner)
}

/// Whether the mirrored fieldless enum and the core enum convert into each other variant for variant.
pub(super) fn exact_fieldless(enum_def: &EnumDef, is_host_enum: bool) -> bool {
    !enum_has_data_variants(enum_def)
        && !enum_def.variants.is_empty()
        && enum_def.excluded_variants.is_empty()
        && enum_def
            .variants
            .iter()
            .all(|v| !v.originally_had_data_fields && !v.binding_excluded && (v.cfg.is_none() || is_host_enum))
        && crate::codegen::conversions::can_generate_enum_conversion_from_core(enum_def)
}

/// Comparisons of a fieldless enum, which otherwise compares by discriminant. `Err` explains why a
/// type that implements the traits keeps that.
pub(super) fn fieldless_comparisons(
    enum_def: &EnumDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
) -> Result<Option<Comparisons>, String> {
    if enum_has_data_variants(enum_def) {
        return Ok(None);
    }
    let declared = declared(api, config, &enum_def.rust_path, &enum_def.original_rust_path);
    let core_import = config.core_import_name();
    let path = crate::codegen::conversions::core_enum_path(enum_def, &core_import);
    let Some(comparisons) = declared.comparisons(CoreValue::Rebuilt(path)) else {
        return Ok(None);
    };
    let is_host = crate::codegen::cfg::is_host_owned_rust_path(&core_import, &enum_def.rust_path);
    if !exact_fieldless(enum_def, is_host) || !crate::codegen::conversions::can_generate_enum_conversion(enum_def) {
        return Err(format!(
            "comparisons {:?} of `{}` are not bound: the Python enum does not mirror every variant",
            declared.names(),
            enum_def.rust_path
        ));
    }
    Ok(Some(Comparisons {
        // Equal variants must hash alike, which the discriminant hash the class already has does
        // through its own canonical form. ~keep
        hashing: None,
        ..comparisons
    }))
}

/// Comparisons of a struct wrapper. A mirrored struct gets them only when rebuilding the core value
/// keeps every field, so that two different values never compare equal. `convertible` is
/// [`convertible_types`](crate::codegen::conversions::convertible_types) of `api`. `Err` explains
/// why a type that implements the traits gets none.
pub(super) fn type_comparisons_or_reason(
    typ: &TypeDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    convertible: &AHashSet<String>,
) -> Result<Option<Comparisons>, String> {
    if typ.is_trait {
        return Ok(None);
    }
    let declared = declared(api, config, &typ.rust_path, &typ.original_rust_path);
    if declared.traits.is_empty() {
        return Ok(None);
    }
    let refused = |why: &str| {
        Err(format!(
            "comparisons {:?} of `{}` are not bound: {why}",
            declared.names(),
            typ.rust_path
        ))
    };
    if !declared.traits.contains_key(&ValueTrait::PartialEq) {
        return refused("it has no `PartialEq` this binding can call");
    }
    let value = if typ.is_opaque {
        if typ.has_lifetime_params || type_needs_mutex(typ) || type_needs_tokio_mutex(typ) {
            return refused("the wrapper holds it behind a lock or a lifetime");
        }
        CoreValue::Inner
    } else {
        if let Some(obstacle) = rebuild_obstacle(typ, api, &config.core_import_name(), &mut AHashSet::new()) {
            return refused(&format!(
                "{obstacle}, so the value rebuilt from the Python object could compare equal to a different one"
            ));
        }
        if !crate::codegen::conversions::can_generate_conversion(typ, convertible) {
            return refused("the binding cannot convert it back to the Rust type");
        }
        CoreValue::Rebuilt(crate::codegen::conversions::core_type_path(
            typ,
            &config.core_import_name(),
        ))
    };
    Ok(declared.comparisons(value))
}

/// [`type_comparisons_or_reason`] without the reason.
pub(super) fn type_comparisons(
    typ: &TypeDef,
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    convertible: &AHashSet<String>,
) -> Option<Comparisons> {
    type_comparisons_or_reason(typ, api, config, convertible).ok().flatten()
}

/// What the public `@dataclass` of a comparable type delegates to its native class.
pub(super) struct DataclassComparisons {
    pub(super) ordered: bool,
    pub(super) hashed: bool,
}

/// Warn when `typ` implements `PartialEq` but its dataclass still compares field by field.
pub(super) fn warn_field_wise_dataclass(typ: &TypeDef, api: &ApiSurface, core_import: &str) {
    let docs = &api.docs_only;
    let path = &typ.rust_path;
    let original = &typ.original_rust_path;
    let ungated = docs.value_traits.get(original).or_else(|| docs.value_traits.get(path));
    let gated = docs
        .gated_value_traits
        .get(original)
        .or_else(|| docs.gated_value_traits.get(path));
    let compares = ungated.is_some_and(|traits| traits.contains(&ValueTrait::PartialEq))
        || gated.is_some_and(|traits| traits.contains_key(&ValueTrait::PartialEq));
    if compares && dataclass_comparisons(typ, api, core_import).is_none() {
        tracing::warn!(
            "the dataclass `{}` compares its fields, not through the Rust implementation: the trait is gated, \
             or converting it to the native class would not keep its value",
            typ.name
        );
    }
}

/// The dataclass twin of `typ` compares through the native class only where every build has the
/// trait, and where the conversion it goes through keeps `None` apart from every other value.
pub(super) fn dataclass_comparisons(
    typ: &TypeDef,
    api: &ApiSurface,
    core_import: &str,
) -> Option<DataclassComparisons> {
    let traits = api
        .docs_only
        .value_traits
        .get(&typ.original_rust_path)
        .or_else(|| api.docs_only.value_traits.get(&typ.rust_path))?;
    if !traits.contains(&ValueTrait::PartialEq)
        || typ.is_opaque
        || typ.is_trait
        || !rebuilds_exactly(typ, api, core_import)
        || defaults_replace_none(typ, api, &mut AHashSet::new())
        || !crate::codegen::conversions::can_generate_conversion(
            typ,
            &crate::codegen::conversions::convertible_types(api),
        )
    {
        return None;
    }
    Some(DataclassComparisons {
        ordered: traits.contains(&ValueTrait::PartialOrd),
        hashed: traits.contains(&ValueTrait::Hash),
    })
}

/// Whether an `Option` field has a default other than `None`, which converting the dataclass would
/// put in place of a `None` the Rust value holds.
fn defaults_replace_none<'a>(typ: &'a TypeDef, api: &'a ApiSurface, seen: &mut AHashSet<&'a str>) -> bool {
    seen.insert(&typ.name)
        && typ.fields.iter().any(|field| {
            let replaced = field.optional
                && !matches!(
                    field.typed_default,
                    None | Some(DefaultValue::None | DefaultValue::Empty)
                );
            replaced || reaches_replaced_default(&field.ty, api, seen)
        })
}

fn reaches_replaced_default<'a>(ty: &'a TypeRef, api: &'a ApiSurface, seen: &mut AHashSet<&'a str>) -> bool {
    match ty {
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => reaches_replaced_default(inner, api, seen),
        TypeRef::Map(key, value) => {
            reaches_replaced_default(key, api, seen) || reaches_replaced_default(value, api, seen)
        }
        TypeRef::Named(name) => api
            .types
            .iter()
            .find(|t| &t.name == name)
            .is_some_and(|nested| defaults_replace_none(nested, api, seen)),
        _ => false,
    }
}

/// Whether the binding's mirror of `typ` keeps every field of the core value.
pub(super) fn rebuilds_exactly(typ: &TypeDef, api: &ApiSurface, core_import: &str) -> bool {
    rebuild_obstacle(typ, api, core_import, &mut AHashSet::new()).is_none()
}

/// What `typ` loses on the way through its mirror, if anything.
fn rebuild_obstacle<'a>(
    typ: &'a TypeDef,
    api: &'a ApiSurface,
    core_import: &str,
    seen: &mut AHashSet<&'a str>,
) -> Option<String> {
    let name = &typ.name;
    let structural = [
        (typ.is_opaque, "is opaque"),
        (typ.is_trait, "is a trait"),
        (
            typ.has_private_fields || !typ.private_fields.is_empty(),
            "has private fields",
        ),
        (typ.has_stripped_cfg_fields, "has fields behind `#[cfg]`"),
        (typ.has_lifetime_params, "borrows"),
    ];
    if let Some((_, why)) = structural.into_iter().find(|(holds, _)| *holds) {
        return Some(format!("`{name}` {why}"));
    }
    if !seen.insert(&typ.name) {
        return None;
    }
    typ.fields.iter().find_map(|field| {
        let kept = !field.sanitized
            && !field.binding_excluded
            && field.cfg.is_none()
            && field.newtype_wrapper.is_none()
            && matches!(field.core_wrapper, CoreWrapper::None | CoreWrapper::Cow)
            && field.vec_inner_core_wrapper == CoreWrapper::None;
        if !kept {
            return Some(format!("field `{name}.{}` is not mirrored as it is", field.name));
        }
        ref_obstacle(&field.ty, api, core_import, seen).map(|why| format!("field `{name}.{}`: {why}", field.name))
    })
}

/// `Duration`, `Path`, `Json` and `char` are left out: their binding form drops information.
fn ref_obstacle<'a>(
    ty: &'a TypeRef,
    api: &'a ApiSurface,
    core_import: &str,
    seen: &mut AHashSet<&'a str>,
) -> Option<String> {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Bytes | TypeRef::Unit => None,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => ref_obstacle(inner, api, core_import, seen),
        TypeRef::Map(key, value) => {
            ref_obstacle(key, api, core_import, seen).or_else(|| ref_obstacle(value, api, core_import, seen))
        }
        TypeRef::Named(name) => {
            if let Some(typ) = api.types.iter().find(|t| &t.name == name) {
                return rebuild_obstacle(typ, api, core_import, seen);
            }
            let exact = api.enums.iter().find(|e| &e.name == name).is_some_and(|e| {
                if enum_has_data_variants(e) {
                    e.is_clone
                } else {
                    exact_fieldless(e, is_host_owned_rust_path(core_import, &e.rust_path))
                }
            });
            (!exact).then(|| format!("`{name}` does not convert back exactly"))
        }
        TypeRef::Path => Some("a path loses non-UTF-8 bytes".into()),
        TypeRef::Json => Some("JSON crosses as text".into()),
        TypeRef::Duration => Some("a duration loses precision".into()),
        TypeRef::Char => Some("a `char` crosses as a string of any length".into()),
    }
}

const ORDERING: [(&str, &str, &str); 4] = [
    ("__lt__", "<", "Lt"),
    ("__le__", "<=", "Le"),
    ("__gt__", ">", "Gt"),
    ("__ge__", ">=", "Ge"),
];

impl Comparisons {
    /// The `#[pymethods]` entries delegating to the Rust traits.
    pub(super) fn rust_methods(&self) -> String {
        // PyO3 builds the comparison slot from every `__lt__`-style method without their `#[cfg]`,
        // so a gated comparison needs one slot that gates inside. ~keep
        if self.is_gated() {
            return self.gated_methods();
        }
        let (prelude, lhs, rhs) = match &self.value {
            CoreValue::Inner => (String::new(), "self.inner", "other.inner"),
            CoreValue::Rebuilt(path) => (format!("        let lhs = {path}::from(self.clone());\n"), "lhs", "rhs"),
        };
        let both = match &self.value {
            CoreValue::Inner => String::new(),
            CoreValue::Rebuilt(path) => format!("{prelude}        let rhs = {path}::from(other.clone());\n"),
        };
        let mut operators = vec![("__eq__", "==")];
        if self.ordering.is_some() {
            operators.extend(ORDERING.map(|(name, operator, _)| (name, operator)));
        }
        let mut out: String = operators
            .into_iter()
            .map(|(name, operator)| {
                format!(
                    "\n    fn {name}(&self, other: &Self) -> bool {{\n{both}        {lhs} {operator} {rhs}\n    }}\n"
                )
            })
            .collect();
        if self.hashing.is_some() {
            out.push_str(&format!(
                "\n    fn __hash__(&self) -> u64 {{\n{prelude}        \
                 let mut hasher = std::collections::hash_map::DefaultHasher::new();\n        \
                 std::hash::Hash::hash(&{lhs}, &mut hasher);\n        \
                 std::hash::Hasher::finish(&hasher)\n    }}\n"
            ));
        }
        out
    }

    fn is_gated(&self) -> bool {
        self.equality.is_some() || matches!(self.ordering, Some(Some(_))) || matches!(self.hashing, Some(Some(_)))
    }

    /// `__richcmp__` and `__hash__` of a wrapper whose traits only some builds have. Without the
    /// `PartialEq` gate the class keeps identity equality and hashing.
    fn gated_methods(&self) -> String {
        let not_implemented = "Ok(py.NotImplemented())";
        let (convert, lhs, rhs) = match &self.value {
            CoreValue::Inner => (String::new(), "self.inner", "other.inner"),
            CoreValue::Rebuilt(path) => (
                format!(
                    "let lhs = {path}::from(self.clone());\n                \
                     let rhs = {path}::from(other.clone());\n                "
                ),
                "lhs",
                "rhs",
            ),
        };
        let richcmp = self
            .richcmp(&convert, lhs, rhs, [not_implemented, not_implemented])
            .replace("{fallback}", not_implemented);
        let hashed = match &self.value {
            CoreValue::Inner => "slf.inner".to_string(),
            CoreValue::Rebuilt(path) => format!("{path}::from((*slf).clone())"),
        };
        let hash = format!(
            "{{\n            let mut hasher = std::collections::hash_map::DefaultHasher::new();\n            \
             std::hash::Hash::hash(&{hashed}, &mut hasher);\n            \
             Ok(std::hash::Hasher::finish(&hasher))\n        }}"
        );
        let unhashable = "Err(pyo3::exceptions::PyTypeError::new_err(\"unhashable type\"))";
        let compared = match (&self.equality, &self.hashing) {
            (equality, Some(hashing)) => {
                let gates: Vec<&str> = [equality, hashing].into_iter().filter_map(Option::as_deref).collect();
                match gates.as_slice() {
                    [] => format!("        {hash}\n"),
                    gates => {
                        let both = if gates.len() == 1 {
                            gates[0].to_string()
                        } else {
                            format!("all({})", gates.join(", "))
                        };
                        let without = hashing.as_ref().map_or_else(String::new, |hashing| {
                            let gate = equality.as_ref().map_or_else(
                                || format!("not({hashing})"),
                                |equality| format!("all({equality}, not({hashing}))"),
                            );
                            format!("        #[cfg({gate})]\n        {{\n            {unhashable}\n        }}\n")
                        });
                        format!("        #[cfg({both})]\n        {hash}\n{without}")
                    }
                }
            }
            (None, None) => format!("        {unhashable}\n"),
            (Some(equality), None) => {
                format!("        #[cfg({equality})]\n        {{\n            {unhashable}\n        }}\n")
            }
        };
        let identity = self.equality.as_ref().map_or_else(String::new, |equality| {
            format!("        #[cfg(not({equality}))]\n        {{\n            Ok(slf.as_ptr() as u64)\n        }}\n")
        });
        format!(
            "{richcmp}\n    fn __hash__(slf: pyo3::PyRef<'_, Self>) -> pyo3::PyResult<u64> {{\n\
             {compared}{identity}    }}\n"
        )
    }

    /// One comparison slot. `otherwise` holds what `==` and `!=` answer in a build without the trait.
    fn richcmp(&self, convert: &str, lhs: &str, rhs: &str, otherwise: [&str; 2]) -> String {
        let not_implemented = "Ok(py.NotImplemented())";
        let arm = |variant: &str, gate: &Gate, operator: &str, otherwise: &str| {
            let arm = format!(
                "pyo3::pyclass::CompareOp::{variant} => {{\n                \
                 {convert}({lhs} {operator} {rhs}).into_py_any(py)\n            }}\n            "
            );
            match gate {
                None => arm,
                Some(gate) => format!(
                    "#[cfg({gate})]\n            {arm}#[cfg(not({gate}))]\n            \
                     pyo3::pyclass::CompareOp::{variant} => {otherwise},\n            "
                ),
            }
        };
        let mut arms = arm("Eq", &self.equality, "==", otherwise[0]);
        arms.push_str(&arm("Ne", &self.equality, "!=", otherwise[1]));
        for (_, operator, variant) in ORDERING {
            match &self.ordering {
                Some(gate) => arms.push_str(&arm(variant, gate, operator, not_implemented)),
                None => arms.push_str(&format!(
                    "pyo3::pyclass::CompareOp::{variant} => {not_implemented},\n            "
                )),
            }
        }
        format!(
            "
    fn __richcmp__(
        &self,
        py: Python<'_>,
        other: &pyo3::Bound<'_, pyo3::types::PyAny>,
        op: pyo3::pyclass::CompareOp,
    ) -> pyo3::PyResult<pyo3::Py<pyo3::types::PyAny>> {{
        use pyo3::IntoPyObjectExt;
        use pyo3::types::PyAnyMethods;
        if let Ok(other) = other.cast::<Self>() {{
            let other = other.borrow();
            return match op {{
            {arms}}};
        }}
        {{fallback}}
    }}
"
        )
    }

    /// Replace the discriminant comparison of a fieldless enum wrapper with the Rust traits. An integer
    /// equals a variant only when it is the variant's hash, which equal variants share.
    pub(super) fn apply_to_fieldless(&self, code: &str, enum_def: &EnumDef) -> String {
        let CoreValue::Rebuilt(path) = &self.value else {
            return code.to_string();
        };
        let convert = format!(
            "let lhs = {path}::from(self.clone());\n                \
             let rhs = {path}::from(other.clone());\n                "
        );
        let discriminants = [
            "(self.clone() == other.clone()).into_py_any(py)",
            "(self.clone() != other.clone()).into_py_any(py)",
        ];
        let richcmp = self.richcmp(&convert, "lhs", "rhs", discriminants).replace(
            "{fallback}",
            "let discriminant = self.__hash__();
        match (op, other.extract::<isize>()) {
            (pyo3::pyclass::CompareOp::Eq, Ok(value)) => (discriminant == value).into_py_any(py),
            (pyo3::pyclass::CompareOp::Ne, Ok(value)) => (discriminant != value).into_py_any(py),
            _ => Ok(py.NotImplemented()),
        }",
        );
        let opening = format!("#[pymethods]\nimpl {} {{", enum_def.name);
        code.replacen("pyclass(eq, eq_int, ", "pyclass(", 1)
            .replacen(
                "        self.clone() as isize\n",
                &self.canonical_hash(path, enum_def),
                1,
            )
            .replacen(&opening, &format!("{opening}{richcmp}"), 1)
    }

    /// The discriminant of the first variant equal to this one.
    fn canonical_hash(&self, path: &str, enum_def: &EnumDef) -> String {
        let variants: String = enum_def
            .variants
            .iter()
            .map(|v| {
                let cfg = v.cfg.as_ref().map_or_else(String::new, |cfg| format!("#[cfg({cfg})] "));
                format!("{cfg}Self::{}, ", v.name)
            })
            .collect();
        let canonical = format!(
            "let value = {path}::from(self.clone());\n        [{variants}]\n            .into_iter()\n            \
             .find(|other| {path}::from(other.clone()) == value)\n            \
             .map_or(self.clone() as isize, |other| other as isize)"
        );
        match &self.equality {
            None => format!("        {canonical}\n"),
            Some(gate) => format!(
                "        #[cfg({gate})]\n        {{\n        {canonical}\n        }}\n        \
                 #[cfg(not({gate}))]\n        {{\n        self.clone() as isize\n        }}\n"
            ),
        }
    }

    /// The matching `.pyi` declarations for the class `name`.
    pub(super) fn stub_methods(&self, name: &str) -> String {
        let mut lines = vec!["    def __eq__(self, other: object) -> bool: ...".to_string()];
        if self.ordering.is_some() {
            lines.extend(
                ORDERING.map(|(operator, _, _)| format!("    def {operator}(self, other: {name}) -> bool: ...")),
            );
        }
        if self.hashing.is_some() {
            lines.push("    def __hash__(self) -> int: ...".to_string());
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::{defaults_replace_none, rebuilds_exactly};
    use crate::core::ir::DefaultValue;
    use crate::core::ir::{ApiSurface, EnumDef, EnumVariant, FieldDef, TypeDef, TypeRef};
    use ahash::AHashSet;

    /// Whether a struct holding an enum with one variant gated in `owner` rebuilds.
    fn rebuilds_with_gated_variant(owner: &str) -> bool {
        let variant = |name: &str, cfg: Option<&str>| EnumVariant {
            name: name.into(),
            cfg: cfg.map(Into::into),
            ..EnumVariant::default()
        };
        let api = ApiSurface {
            crate_name: "configured-name".into(),
            enums: vec![EnumDef {
                name: "Mode".into(),
                rust_path: format!("{owner}::Mode"),
                variants: vec![variant("On", None), variant("Extra", Some("feature = \"extra\""))],
                ..EnumDef::default()
            }],
            ..ApiSurface::default()
        };
        let typ = TypeDef {
            name: "Holder".into(),
            fields: vec![FieldDef {
                name: "mode".into(),
                ty: TypeRef::Named("Mode".into()),
                ..FieldDef::default()
            }],
            ..TypeDef::default()
        };
        rebuilds_exactly(&typ, &api, "host")
    }

    #[test]
    fn should_find_a_replaced_default_behind_a_map() {
        let holder = |name: &str, field: FieldDef| TypeDef {
            name: name.into(),
            fields: vec![field],
            ..TypeDef::default()
        };
        let retry = holder(
            "Retry",
            FieldDef {
                name: "attempts".into(),
                optional: true,
                typed_default: Some(DefaultValue::IntLiteral(3)),
                ..FieldDef::default()
            },
        );
        let rules = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Named("Retry".into())));
        let policy = holder(
            "Policy",
            FieldDef {
                name: "rules".into(),
                ty: rules,
                ..FieldDef::default()
            },
        );
        let api = ApiSurface {
            types: vec![retry, policy],
            ..ApiSurface::default()
        };
        assert!(defaults_replace_none(&api.types[1], &api, &mut AHashSet::new()));
    }

    #[test]
    fn should_refuse_a_field_whose_enum_has_a_variant_gated_in_another_crate() {
        assert!(rebuilds_with_gated_variant("host"));
        assert!(!rebuilds_with_gated_variant("foreign"));
    }
}
