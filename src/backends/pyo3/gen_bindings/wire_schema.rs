//! Generation of `__ALEF_WIRE_*` rename-schema consts for DTO coercion.
//!
//! A data-enum per-variant constructor accepts a public payload (a `@dataclass` or a `dict`) for a
//! config-DTO field and coerces it into the core type via the `__alef_coerce_dto` runtime helper
//! (see [`crate::codegen::generators::PYO3_DTO_COERCE_HELPER`]). A `@dataclass` carries Rust field
//! names, while serde deserializes by wire name, so the helper rewrites the keys using a per-DTO
//! `&[__AlefAlias]` schema emitted here. The same schema applies to trait-bridge callback DTO
//! returns before their JSON fallback deserializes. The schema honors both `#[serde(rename)]` and
//! `#[serde(rename_all)]` (sourced from the centralized [`crate::codegen::naming`] transforms — the
//! same single source of truth the Python `_to_rust_*` converters use) and recurses through nested
//! DTOs, sequences, maps, and optionals so renamed fields at any depth survive the round-trip.

use super::errors::is_dataclass_backed_config;
use crate::codegen::cfg::is_host_owned_rust_path;
use crate::codegen::generators::{
    coercible_payload, collect_pyo3_variant_constructors, data_enum_needs_dto_coercion, enum_has_data_variants,
    pyo3_wire_schema_const_name, variant_constructor_is_reachable,
};
use crate::codegen::naming::wire_field_name;
use crate::codegen::shared::binding_fields;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

/// Whether `typ` is a DTO whose Python attributes / mapping keys may differ from its serde wire
/// names: a non-trait, non-opaque struct with at least one public field. Unit enums live in
/// `api.enums`, so they are not selected here.
fn is_dto_struct_type(typ: &TypeDef) -> bool {
    !typ.is_trait && !typ.is_opaque && binding_fields(&typ.fields).next().is_some()
}

/// All DTO struct type names in `api`, used to recurse into nested structs when building a trait
/// return type's rename schema (a callback return DTO can nest another DTO whose field names also
/// differ from its wire names).
pub(super) fn dto_struct_type_names(api: &ApiSurface) -> AHashSet<&str> {
    api.types
        .iter()
        .filter(|typ| is_dto_struct_type(typ))
        .map(|typ| typ.name.as_str())
        .collect()
}

/// Names of bare `Named` return types of `trait_type`'s methods that resolve to a DTO struct in
/// `api`. Their trait-bridge JSON fallback must apply the DTO's `__ALEF_WIRE_*` rename schema
/// before serde deserialization, mirroring the data-enum `__alef_coerce_dto` contract.
pub(in crate::backends::pyo3) fn trait_return_dto_type_names(
    trait_type: &TypeDef,
    api: &ApiSurface,
) -> std::collections::HashSet<String> {
    let dto_types: AHashSet<&str> = api
        .types
        .iter()
        .filter(|typ| is_dto_struct_type(typ))
        .map(|typ| typ.name.as_str())
        .collect();
    trait_type
        .methods
        .iter()
        .filter_map(|method| match &method.return_type {
            TypeRef::Named(name) if dto_types.contains(name.as_str()) => Some(name.clone()),
            _ => None,
        })
        .collect()
}

/// Names of every trait-bridge DTO root whose Python value must be remapped to serde wire names:
/// bare `Named` callback returns plus the `&mut` DTO parameter of an async writeback method.
/// The module-level coercion section and the standalone bridge support both seed schema consts
/// from this single set, so a bridge never references a `__ALEF_WIRE_*` const that was not emitted.
pub(in crate::backends::pyo3) fn trait_wire_schema_dto_type_names(
    trait_type: &TypeDef,
    api: &ApiSurface,
) -> std::collections::HashSet<String> {
    let mut names = trait_return_dto_type_names(trait_type, api);
    for method in &trait_type.methods {
        if !method.is_async || !matches!(method.return_type, TypeRef::Unit) {
            continue;
        }
        for param in &method.params {
            if !param.is_mut {
                continue;
            }
            if let TypeRef::Named(name) = &param.ty
                && crate::codegen::generators::trait_bridge::is_native_marshalled_struct(name, api)
            {
                names.insert(name.clone());
            }
        }
    }
    names
}

/// Classify the dataclass-backed config-DTO type names: their public name resolves to a
/// `@dataclass` (via `options.py`), not the compiled `#[pyclass]`. Enum-variant payload fields of
/// these types must accept the public wrapper or a raw dict — coerced into the core type — for
/// parity with struct-field `_to_rust_*` coercion. Native-return types stay compiled and are left
/// untouched. Same source of truth as `gen_init_py`'s import routing.
pub(in crate::backends::pyo3) fn coercible_dto_names<'a>(
    api: &'a ApiSurface,
    config: &ResolvedCrateConfig,
) -> AHashSet<&'a str> {
    let output_style = config.dto.python_output_style();
    let reexported_vec: Vec<String> = config
        .python
        .as_ref()
        .map(|p| p.reexported_types.clone())
        .unwrap_or_default();
    let reexported: AHashSet<&str> = reexported_vec.iter().map(String::as_str).collect();
    // Widened (OR) with the `has_default` closure -- see `types::options_dataclass_type_names`'s
    // doc and `gen_init_py`'s matching widen -- so a data-enum variant's payload field typed as a
    // closure-added type (no core `Default` of its own) gets the same DTO coercion as one typed
    // as a `has_default` config. ~keep
    let dataclass_names =
        crate::backends::pyo3::gen_bindings::types::options_dataclass_type_names(api, &reexported_vec);
    api.types
        .iter()
        .filter(|t| is_dataclass_backed_config(t, output_style, &reexported) || dataclass_names.contains(&t.name))
        .map(|t| t.name.as_str())
        .collect()
}

/// Emit the module-level DTO-wire-renaming section for the generated pyo3 module: the runtime
/// coercion helper ([`PYO3_DTO_COERCE_HELPER`]) followed by the per-DTO `__ALEF_WIRE_*`
/// rename-schema consts. Needed when a data-enum variant constructor coerces a DTO payload or a
/// trait-bridge callback returns a DTO that must have Python field names remapped to serde wire
/// names. Returns an empty string when neither applies (or `serde` is unavailable — the helper
/// deserializes the coerced JSON into the core type). The helper and the schema consts are joined
/// the same way `RustFileBuilder` joins items (`"\n\n"`), so emitting this as a single item is
/// byte-identical to emitting them separately.
pub(super) fn emit_dto_coercion_section<'a>(
    api: &'a ApiSurface,
    has_serde: bool,
    coercible: &AHashSet<&'a str>,
    trait_return_dtos: &AHashSet<String>,
    core_import: &str,
) -> String {
    let needs_data_enum_coercion = has_serde
        && api.enums.iter().any(|e| {
            let is_host_enum = is_host_owned_rust_path(core_import, &e.rust_path);
            data_enum_needs_dto_coercion(e, coercible, is_host_enum)
        });
    let needs_trait_return_schema = has_serde && !trait_return_dtos.is_empty();
    if !needs_data_enum_coercion && !needs_trait_return_schema {
        return String::new();
    }
    let schema_consts = if needs_trait_return_schema {
        let mut schema_coercible: AHashSet<&str> = coercible.clone();
        schema_coercible.extend(dto_struct_type_names(api));
        let mut seeds = data_enum_schema_seeds(api, coercible, core_import);
        let mut roots: Vec<String> = trait_return_dtos.iter().cloned().collect();
        roots.sort();
        for root in roots {
            if !seeds.iter().any(|s| s == &root) {
                seeds.push(root);
            }
        }
        gen_wire_schema_consts_for_seeds(api, &seeds, &schema_coercible)
    } else {
        gen_wire_schema_consts(api, coercible, core_import)
    };
    if schema_consts.is_empty() {
        crate::codegen::generators::dto_coercion::PYO3_DTO_COERCE_HELPER.to_string()
    } else {
        format!(
            "{}\n\n{schema_consts}",
            crate::codegen::generators::dto_coercion::PYO3_DTO_COERCE_HELPER
        )
    }
}

/// Self-contained rename-schema support for a standalone trait-bridge output: the bounded alias
/// helper (`__AlefAlias`, `__AlefKind`, `__alef_apply_aliases`) plus the `__ALEF_WIRE_*` consts for
/// every trait-return DTO root and its nested DTOs. The module-level pipeline emits the same consts
/// through [`emit_dto_coercion_section`]; standalone callers get their own copy here so their
/// output never references unemitted symbols.
pub(in crate::backends::pyo3) fn emit_trait_wire_schema_support(
    api: &ApiSurface,
    trait_return_dtos: &AHashSet<String>,
) -> String {
    let py_to_json = crate::codegen::generators::dto_coercion::PYO3_PY_TO_JSON_HELPER;
    if trait_return_dtos.is_empty() {
        return py_to_json.to_string();
    }
    let schema_coercible = dto_struct_type_names(api);
    let mut roots: Vec<String> = trait_return_dtos.iter().cloned().collect();
    roots.sort();
    roots.dedup();
    let schema_consts = gen_wire_schema_consts_for_seeds(api, &roots, &schema_coercible);
    if schema_consts.is_empty() {
        return format!(
            "{py_to_json}\n\n{}",
            crate::codegen::generators::dto_coercion::pyo3_wire_alias_helper()
        );
    }
    format!(
        "{py_to_json}\n\n{}\n\n{schema_consts}",
        crate::codegen::generators::dto_coercion::pyo3_wire_alias_helper()
    )
}

/// One emitted `__AlefAlias` row.
struct AliasEntry {
    rust: String,
    wire: String,
    kind: &'static str,
    /// Nested schema const name, or `&[]` for a leaf (rename-only) field.
    nested: String,
}

/// Emit the `__ALEF_WIRE_*` rename-schema consts for every coercible DTO reachable from a data-enum
/// variant-constructor payload field (transitively through nested coercible DTO fields). Returns an
/// empty string when no coercion is in play. Cyclic type graphs are broken at back-edges (the deeper
/// occurrence references `&[]`) so the emitted consts never form a const-evaluation cycle.
pub(super) fn gen_wire_schema_consts(
    api: &ApiSurface,
    coercible_dto_names: &AHashSet<&str>,
    core_import: &str,
) -> String {
    let seeds = data_enum_schema_seeds(api, coercible_dto_names, core_import);
    gen_wire_schema_consts_for_seeds(api, &seeds, coercible_dto_names)
}

/// Like [`gen_wire_schema_consts`], also seeding schema consts from `extra_roots` (e.g. trait
/// callback return DTOs). Data-enum payload seeds and extra roots share one memoized graph so a
/// type both kinds reference is emitted once.
#[cfg(test)]
pub(super) fn gen_wire_schema_consts_with_roots(
    api: &ApiSurface,
    coercible_dto_names: &AHashSet<&str>,
    extra_roots: &[String],
    core_import: &str,
) -> String {
    let mut seeds = data_enum_schema_seeds(api, coercible_dto_names, core_import);
    let mut roots: Vec<String> = extra_roots.to_vec();
    roots.sort();
    for root in roots {
        if !seeds.iter().any(|s| s == &root) {
            seeds.push(root);
        }
    }
    gen_wire_schema_consts_for_seeds(api, &seeds, coercible_dto_names)
}

/// Collect the DTO type names seeded by reachable data-enum variant constructors whose payload
/// field is coercible per `coercible_dto_names`.
fn data_enum_schema_seeds(api: &ApiSurface, coercible_dto_names: &AHashSet<&str>, core_import: &str) -> Vec<String> {
    let mut seeds: Vec<String> = Vec::new();
    for e in &api.enums {
        if !enum_has_data_variants(e) {
            continue;
        }
        let is_host_enum = is_host_owned_rust_path(core_import, &e.rust_path);
        let reachable_ctors = collect_pyo3_variant_constructors(e).into_iter().filter(|ctor| {
            e.variants
                .iter()
                .find(|v| v.name == ctor.variant_name)
                .is_some_and(|v| variant_constructor_is_reachable(v, is_host_enum))
        });
        for ctor in reachable_ctors {
            for p in &ctor.params {
                if let Some((dto, _)) = coercible_payload(&p.ty, coercible_dto_names)
                    && !seeds.iter().any(|s| s == dto)
                {
                    seeds.push(dto.to_string());
                }
            }
        }
    }
    seeds
}

/// Build and render the schema consts for `seeds`, recursing through nested DTO fields whose types
/// are in `schema_coercible`. Cyclic type graphs are broken at back-edges (the deeper occurrence
/// references `&[]`) so the emitted consts never form a const-evaluation cycle.
fn gen_wire_schema_consts_for_seeds(api: &ApiSurface, seeds: &[String], schema_coercible: &AHashSet<&str>) -> String {
    if seeds.is_empty() {
        return String::new();
    }
    let types: AHashMap<&str, &TypeDef> = api.types.iter().map(|t| (t.name.as_str(), t)).collect();

    let mut sorted_seeds: Vec<&str> = seeds.iter().map(String::as_str).collect();
    sorted_seeds.sort_unstable();
    sorted_seeds.dedup();

    let mut built: Vec<(String, Vec<AliasEntry>)> = Vec::new();
    let mut done: AHashSet<String> = AHashSet::new();
    for seed in sorted_seeds {
        build_type(seed, &types, schema_coercible, &mut Vec::new(), &mut done, &mut built);
    }

    built.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = String::new();
    for (const_name, entries) in &built {
        let rendered_entries: Vec<minijinja::Value> = entries
            .iter()
            .map(|e| {
                crate::alef_context! {
                    rust => &e.rust,
                    wire => &e.wire,
                    kind => e.kind,
                    nested => &e.nested,
                }
            })
            .collect();
        out.push_str(&crate::backends::pyo3::template_env::render(
            "pyo3_wire_schema_const.jinja",
            crate::alef_context! {
                const_name => const_name,
                entries => rendered_entries,
            },
        ));
        out.push('\n');
    }
    out
}

/// Build (and memoize) the schema const for `type_name`, recursing into nested coercible DTOs.
/// `path` tracks the current DFS ancestry so a back-edge to a type still being built is broken
/// (`&[]`) — guaranteeing the const-reference graph stays acyclic.
fn build_type(
    type_name: &str,
    types: &AHashMap<&str, &TypeDef>,
    coercible: &AHashSet<&str>,
    path: &mut Vec<String>,
    done: &mut AHashSet<String>,
    built: &mut Vec<(String, Vec<AliasEntry>)>,
) {
    if done.contains(type_name) {
        return;
    }
    let Some(typ) = types.get(type_name) else {
        done.insert(type_name.to_string());
        built.push((pyo3_wire_schema_const_name(type_name), Vec::new()));
        return;
    };
    done.insert(type_name.to_string());
    path.push(type_name.to_string());

    let rename_all = typ.serde_rename_all.as_deref();
    let mut entries: Vec<AliasEntry> = Vec::new();
    for field in binding_fields(&typ.fields) {
        let wire = wire_field_name(&field.name, field.serde_rename.as_deref(), rename_all);
        // `rust` is looked up against the dict the dataclass field walk produces, so it has to be
        // the *emitted* attribute name, not the Rust one — the dataclass field for `global` is
        // `global_` (`types.rs`, via `python_ident`). This is also what decides whether a field
        // needs an alias entry at all: a keyword field's attribute name differs from its wire name
        // even when no `serde(rename)` is involved, so comparing the wire name against the raw Rust
        // name would drop the entry and silently ship `{"global_": ...}` on the wire. ~keep
        let python_attr = crate::core::keywords::python_ident(&field.name);
        match coercible_payload(&field.ty, coercible) {
            Some((dto_name, shape)) => {
                let nested = if path.iter().any(|p| p == dto_name) {
                    "&[]".to_string()
                } else {
                    build_type(dto_name, types, coercible, path, done, built);
                    pyo3_wire_schema_const_name(dto_name)
                };
                entries.push(AliasEntry {
                    rust: python_attr,
                    wire,
                    kind: shape.wire_kind(),
                    nested,
                });
            }
            None => {
                if wire != python_attr {
                    entries.push(AliasEntry {
                        rust: python_attr,
                        wire,
                        kind: "Leaf",
                        nested: "&[]".to_string(),
                    });
                }
            }
        }
    }

    path.pop();
    built.push((pyo3_wire_schema_const_name(type_name), entries));
}

#[cfg(test)]
mod tests;
