//! Data-enum payload DTO coercion for the pyo3 backend.
//!
//! A data-enum per-variant constructor (e.g. `EmbeddingModelType.llm(...)`) accepts a public payload
//! — a `@dataclass`, a `dict`, or a list/map of either — for a config-DTO field and coerces it into
//! the core type, rather than demanding the compiled `#[pyclass]` instance. This module owns that
//! concern end to end: the module-level runtime helper ([`PYO3_DTO_COERCE_HELPER`]), the classifier
//! that decides which payload fields are coercible and in what shape ([`coercible_payload`] /
//! [`CoercibleShape`]), the per-DTO rename-schema const naming ([`pyo3_wire_schema_const_name`]),
//! and the per-field init expression the variant-constructor emitter splices in
//! ([`coercible_field_init`]). The variant-constructor emission itself lives in [`super::enums`].

use super::enums::{collect_pyo3_variant_constructors, enum_has_data_variants, variant_constructor_is_reachable};
use crate::core::ir::{EnumDef, TypeRef};
use ahash::AHashSet;

/// Module-level runtime helper coercing a public payload (dataclass / dict / JSON-native value)
/// into a core type via serde. Emitted once per pyo3 module when any data-enum variant constructor
/// has a coercible config-DTO field. Mirrors the struct-field `_to_rust_*` coercion on the Python
/// side so enum-variant payloads accept the same inputs (the public `LlmConfig` dataclass or a
/// `dict`), instead of demanding the compiled `#[pyclass]` instance.
///
/// The helper is non-parameterized (this rule allows a static `const` for non-interpolated code).
/// Per-DTO rename fidelity is supplied at the call site as a runtime `&[__AlefAlias]` schema (the
/// `__ALEF_WIRE_*` module consts emitted by the pyo3 backend), so a dataclass whose fields use
/// `#[serde(rename)]` or `#[serde(rename_all)]` — including nested DTOs, sequences, maps, and
/// optionals — round-trips faithfully. Plain dicts already carry serde wire names and pass straight
/// through without remapping.
pub const PYO3_DTO_COERCE_HELPER: &str = r#"struct __AlefAlias {
    rust: &'static str,
    wire: &'static str,
    kind: __AlefKind,
    nested: &'static [__AlefAlias],
}

enum __AlefKind {
    Leaf,
    Object,
    Seq,
    Map,
}

fn __alef_apply_aliases(value: &mut serde_json::Value, aliases: &[__AlefAlias]) {
    let serde_json::Value::Object(map) = value else {
        return;
    };
    for alias in aliases {
        if !alias.nested.is_empty()
            && let Some(child) = map.get_mut(alias.rust)
        {
            match alias.kind {
                __AlefKind::Object => __alef_apply_aliases(child, alias.nested),
                __AlefKind::Seq => {
                    if let serde_json::Value::Array(items) = child {
                        for item in items.iter_mut() {
                            __alef_apply_aliases(item, alias.nested);
                        }
                    }
                }
                __AlefKind::Map => {
                    if let serde_json::Value::Object(entries) = child {
                        for entry in entries.values_mut() {
                            __alef_apply_aliases(entry, alias.nested);
                        }
                    }
                }
                __AlefKind::Leaf => {}
            }
        }
        if alias.rust != alias.wire
            && let Some(taken) = map.remove(alias.rust)
        {
            map.insert(alias.wire.to_string(), taken);
        }
    }
}

fn __alef_coerce_dto<T: serde::de::DeserializeOwned>(
    py: Python<'_>,
    value: &Bound<'_, pyo3::types::PyAny>,
    aliases: &[__AlefAlias],
) -> PyResult<T> {
    // A public @dataclass is not directly JSON-serializable: convert it via `dataclasses.asdict`
    // (which emits Rust field names) and rewrite the keys to serde wire names so renamed fields
    // survive. A plain dict / JSON-native value already uses wire names and passes straight through.
    if value.hasattr("__dataclass_fields__")? {
        let as_dict = py.import("dataclasses")?.call_method1("asdict", (value,))?;
        let json_str: String = py.import("json")?.call_method1("dumps", (as_dict,))?.extract()?;
        let mut json_value: serde_json::Value =
            serde_json::from_str(&json_str).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))?;
        __alef_apply_aliases(&mut json_value, aliases);
        serde_json::from_value(json_value).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
    } else {
        let json_str: String = py.import("json")?.call_method1("dumps", (value,))?.extract()?;
        serde_json::from_str(&json_str).map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
    }
}

fn __alef_coerce_dto_seq<T: serde::de::DeserializeOwned>(
    py: Python<'_>,
    value: &Bound<'_, pyo3::types::PyAny>,
    aliases: &[__AlefAlias],
) -> PyResult<Vec<T>> {
    let items: Vec<Bound<'_, pyo3::types::PyAny>> = value.extract()?;
    let mut out = Vec::with_capacity(items.len());
    for item in &items {
        out.push(__alef_coerce_dto(py, item, aliases)?);
    }
    Ok(out)
}

fn __alef_coerce_dto_map<T: serde::de::DeserializeOwned>(
    py: Python<'_>,
    value: &Bound<'_, pyo3::types::PyAny>,
    aliases: &[__AlefAlias],
) -> PyResult<T> {
    // Build a wire-keyed JSON object from the mapping's items (each value coerced like a DTO via
    // the object helper), then deserialize the whole map into the core type.
    let items: Vec<(String, Bound<'_, pyo3::types::PyAny>)> = value.call_method0("items")?.extract()?;
    let mut object = serde_json::Map::with_capacity(items.len());
    for (key, val) in &items {
        object.insert(key.clone(), __alef_coerce_dto(py, val, aliases)?);
    }
    serde_json::from_value(serde_json::Value::Object(object))
        .map_err(|e| pyo3::exceptions::PyValueError::new_err(e.to_string()))
}"#;

/// Runtime helper that walks a Python return value (public dataclass, dict/mapping, sequence, or
/// native binding object such as a data-enum pyclass exposing `to_json`) into JSON-serializable
/// Python values. Dataclass fields are read via `dataclasses.fields` rather than `asdict` so nested
/// native pyclass values are preserved for the `to_json` conversion instead of going through
/// `copy.deepcopy`; mappings and sequences recurse so a data-enum object nested anywhere in a DTO
/// serializes to its serde wire form. Primitives and `StrEnum` values pass through unchanged for
/// `json.dumps`.
///
/// Emitted once per generated PyO3 module beside the trait-bridge options helper, and included in
/// standalone trait-bridge support output so a generated bridge never references an unemitted
/// symbol.
pub const PYO3_PY_TO_JSON_HELPER: &str = r#"#[allow(dead_code)]
fn __alef_py_to_json_ready<'py>(
    py: Python<'py>,
    value: &pyo3::Bound<'py, pyo3::types::PyAny>,
) -> PyResult<pyo3::Bound<'py, pyo3::types::PyAny>> {
    const MAX_DEPTH: usize = 128;

    fn walk<'py>(
        py: Python<'py>,
        value: &pyo3::Bound<'py, pyo3::types::PyAny>,
        seen: &mut Vec<usize>,
        depth: usize,
    ) -> PyResult<pyo3::Bound<'py, pyo3::types::PyAny>> {
        if depth > MAX_DEPTH {
            return Err(pyo3::exceptions::PyValueError::new_err(
                "value nesting exceeds the maximum JSON conversion depth",
            ));
        }
        let is_dataclass = value.hasattr("__dataclass_fields__")?;
        let dict = value.cast::<pyo3::types::PyDict>().ok();
        let list = value.cast::<pyo3::types::PyList>().ok();
        let tuple = value.cast::<pyo3::types::PyTuple>().ok();
        if is_dataclass || dict.is_some() || list.is_some() || tuple.is_some() {
            let id = value.as_ptr() as usize;
            if seen.contains(&id) {
                return Err(pyo3::exceptions::PyValueError::new_err(
                    "cyclic Python value cannot be converted to JSON",
                ));
            }
            seen.push(id);
            let result = (|| -> PyResult<pyo3::Bound<'py, pyo3::types::PyAny>> {
                if is_dataclass {
                    let fields = py.import("dataclasses")?.call_method1("fields", (value,))?;
                    let out = pyo3::types::PyDict::new(py);
                    for field in fields.try_iter()? {
                        let field = field?;
                        let name: String = field.getattr("name")?.extract()?;
                        let item = value.getattr(name.as_str())?;
                        out.set_item(name, walk(py, &item, seen, depth + 1)?)?;
                    }
                    return Ok(out.into_any());
                }
                if let Some(dict) = dict {
                    let out = pyo3::types::PyDict::new(py);
                    for (key, item) in dict.iter() {
                        out.set_item(key, walk(py, &item, seen, depth + 1)?)?;
                    }
                    return Ok(out.into_any());
                }
                if let Some(list) = list {
                    let out = pyo3::types::PyList::empty(py);
                    for item in list.iter() {
                        out.append(walk(py, &item, seen, depth + 1)?)?;
                    }
                    return Ok(out.into_any());
                }
                if let Some(tuple) = tuple {
                    let out = pyo3::types::PyList::empty(py);
                    for item in tuple.iter() {
                        out.append(walk(py, &item, seen, depth + 1)?)?;
                    }
                    return Ok(out.into_any());
                }
                Ok(value.clone())
            })();
            seen.pop();
            return result;
        }
        if value.hasattr("to_json")? {
            let text: String = value.call_method0("to_json")?.extract()?;
            return py.import("json")?.call_method1("loads", (text,));
        }
        Ok(value.clone())
    }

    let mut seen = Vec::new();
    walk(py, value, &mut seen, 0)
}"#;

/// [`PYO3_DTO_COERCE_HELPER`] as the module being generated needs it. The helpers are generic over
/// the target type, so one secret-bearing type anywhere in the surface makes every refusal omit the
/// input.
pub(crate) fn pyo3_dto_coerce_helper() -> String {
    if !crate::codegen::secret_errors::has_secret_bearing_types() {
        return PYO3_DTO_COERCE_HELPER.to_string();
    }
    let message =
        crate::codegen::secret_errors::json_message("{}").replacen("\",", "\", std::any::type_name::<T>(),", 1);
    PYO3_DTO_COERCE_HELPER.replace(
        "PyValueError::new_err(e.to_string())",
        &format!("PyValueError::new_err({message})"),
    )
}

/// The alias-schema half of [`PYO3_DTO_COERCE_HELPER`] — the `__AlefAlias`/`__AlefKind` types and
/// `__alef_apply_aliases` — for standalone trait bridges that apply a rename schema without any
/// data-enum DTO coercion call sites. Sliced from the full helper so the two cannot drift.
pub(crate) fn pyo3_wire_alias_helper() -> &'static str {
    const COERCION_FNS_MARKER: &str = "\n\nfn __alef_coerce_dto<";
    let end = PYO3_DTO_COERCE_HELPER
        .find(COERCION_FNS_MARKER)
        .expect("PYO3_DTO_COERCE_HELPER must keep the alias helper before the coercion functions");
    &PYO3_DTO_COERCE_HELPER[..end]
}

/// The module-const identifier holding the `&[__AlefAlias]` rename schema for a coercible DTO
/// (`LlmConfig` → `__ALEF_WIRE_LLM_CONFIG`). Shared between the pyo3 backend (which emits the const)
/// and the variant-constructor call site (which references it) so there is a single naming path.
pub fn pyo3_wire_schema_const_name(type_name: &str) -> String {
    use heck::ToShoutySnakeCase;
    format!("__ALEF_WIRE_{}", type_name.to_shouty_snake_case())
}

/// The JSON shape a coercible payload field takes, selecting which runtime coercion helper the
/// generated factory calls.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CoercibleShape {
    /// A single DTO (`Named` / `Optional<Named>`) → `__alef_coerce_dto`.
    Object,
    /// A list of DTOs (`Vec<Named>` / `Optional<Vec<Named>>`) → `__alef_coerce_dto_seq`.
    Seq,
    /// A string-keyed map of DTOs (`Map<_, Named>` / `Optional<Map<_, Named>>`) → `__alef_coerce_dto_map`.
    Map,
}

impl CoercibleShape {
    /// The `__AlefKind` variant name this shape recurses as in a `__ALEF_WIRE_*` rename schema.
    pub fn wire_kind(self) -> &'static str {
        match self {
            CoercibleShape::Object => "Object",
            CoercibleShape::Seq => "Seq",
            CoercibleShape::Map => "Map",
        }
    }
}

/// Resolve the coercible config-DTO a variant payload field carries and the JSON shape of its value.
/// `Optional` is transparent. Returns `None` when the field is not (or does not contain) a coercible
/// DTO — those keep the compiled-instance `.into()` path. The returned `&str` is the DTO type name,
/// used to select its `__ALEF_WIRE_*` rename schema. Single source of truth for both the
/// variant-constructor call site and the pyo3 backend's rename-schema generation.
pub fn coercible_payload<'a>(ty: &'a TypeRef, coercible: &AHashSet<&str>) -> Option<(&'a str, CoercibleShape)> {
    let named_if_coercible = |t: &'a TypeRef| match t {
        TypeRef::Named(n) if coercible.contains(n.as_str()) => Some(n.as_str()),
        _ => None,
    };
    match ty {
        TypeRef::Optional(inner) => coercible_payload(inner, coercible),
        TypeRef::Vec(inner) => named_if_coercible(inner).map(|n| (n, CoercibleShape::Seq)),
        TypeRef::Map(_, value) => named_if_coercible(value).map(|n| (n, CoercibleShape::Map)),
        TypeRef::Named(_) => named_if_coercible(ty).map(|n| (n, CoercibleShape::Object)),
        _ => None,
    }
}

/// True when any generated variant constructor of `enum_def` has a coercible config-DTO payload
/// field — i.e. the [`PYO3_DTO_COERCE_HELPER`] runtime helper must be emitted into the module.
///
/// `is_host_enum` excludes a constructor `gen_pyo3_enum_variant_constructors_content` itself drops
/// as an unreachable FOREIGN cfg-gated variant, so a dropped constructor's coercible field never
/// pulls in the coercion helper / rename-schema consts on its own.
pub fn data_enum_needs_dto_coercion(
    enum_def: &EnumDef,
    coercible_dto_names: &AHashSet<&str>,
    is_host_enum: bool,
) -> bool {
    if !enum_has_data_variants(enum_def) {
        return false;
    }
    collect_pyo3_variant_constructors(enum_def)
        .iter()
        .filter(|c| {
            enum_def
                .variants
                .iter()
                .find(|v| v.name == c.variant_name)
                .is_some_and(|v| variant_constructor_is_reachable(v, is_host_enum))
        })
        .any(|c| {
            c.params
                .iter()
                .any(|p| coercible_payload(&p.ty, coercible_dto_names).is_some())
        })
}

/// Build the struct-literal init expression for a coercible config-DTO payload field. The param
/// arrives as `&Bound<PyAny>` (or `Option<&Bound<PyAny>>` when optional/promoted) and is routed
/// through the shape-appropriate `__alef_coerce_dto*` helper, whose target core type is resolved by
/// inference from the variant literal slot — so the core type path is never named (non-re-exported
/// core DTOs work unchanged). The `dto` type name selects the per-DTO `&[__AlefAlias]` rename schema
/// const so the dataclass round-trips with full serde-rename fidelity (a `Seq`/`Map` field applies
/// it to each element/value).
///
/// `promoted` is true when the binding signature widened a non-optional core field to `Option<T>`
/// because it follows an optional param; the coerced value is unwrapped to the field default.
pub(crate) fn coercible_field_init(
    name: &str,
    dto: &str,
    shape: CoercibleShape,
    optional: bool,
    promoted: bool,
) -> String {
    let schema = pyo3_wire_schema_const_name(dto);
    let helper = match shape {
        CoercibleShape::Object => "__alef_coerce_dto",
        CoercibleShape::Seq => "__alef_coerce_dto_seq",
        CoercibleShape::Map => "__alef_coerce_dto_map",
    };
    if optional {
        format!("{name}.map(|v| {helper}(py, v, {schema})).transpose()?")
    } else if promoted {
        format!("{name}.map(|v| {helper}(py, v, {schema})).transpose()?.unwrap_or_default()")
    } else {
        format!("{helper}(py, {name}, {schema})?")
    }
}

#[cfg(test)]
mod tests {
    use super::PYO3_PY_TO_JSON_HELPER;

    /// The recursive Python-to-JSON walk must reject cyclic containers and excessive nesting with
    /// a catchable `PyValueError` instead of recursing until the interpreter stack overflows.
    #[test]
    fn py_to_json_helper_guards_cycles_and_depth_with_value_error() {
        let helper = PYO3_PY_TO_JSON_HELPER;
        assert!(helper.contains("const MAX_DEPTH: usize = 128;"), "{helper}");
        assert!(helper.contains("if depth > MAX_DEPTH"), "{helper}");
        assert!(
            helper.contains("PyValueError::new_err")
                && helper.contains("cyclic Python value")
                && helper.contains("nesting exceeds"),
            "cycle and depth failures must return a catchable PyValueError:\n{helper}"
        );
        assert!(helper.contains("value.as_ptr() as usize"), "{helper}");
        assert!(helper.contains("if seen.contains(&id)"), "{helper}");
        assert!(helper.contains("seen.push(id);"), "{helper}");
        assert!(helper.contains("seen.pop();"), "{helper}");
        assert_eq!(
            helper.matches("walk(py, &item, seen, depth + 1)").count(),
            4,
            "dataclass, dict, list and tuple walks must all recurse with the shared seen/depth guard:\n{helper}"
        );
    }
}
