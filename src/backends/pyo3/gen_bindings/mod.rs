//! PyO3 (Python) backend: orchestration and `Backend` trait implementation.

mod async_thread_bound;
pub(crate) mod binding_exclusions;
/// A unit enum without `Clone` or any variant the binding cannot name.
fn is_borrowed_payload_enum(enum_def: &crate::core::ir::EnumDef) -> bool {
    !enum_def.is_clone
        && !enum_def.binding_excluded
        && enum_def.excluded_variants.is_empty()
        && !enum_def.is_non_exhaustive
        && enum_def
            .variants
            .iter()
            .all(|v| v.fields.is_empty() && !v.originally_had_data_fields && !v.binding_excluded && v.cfg.is_none())
}

fn gen_enum_from_core_reference(enum_def: &crate::core::ir::EnumDef, core_import: &str) -> String {
    let name = &enum_def.name;
    let core_path = crate::codegen::conversions::core_enum_path(enum_def, core_import);
    let arms: String = enum_def
        .variants
        .iter()
        .map(|v| format!("            {core_path}::{v} => Self::{v},\n", v = v.name))
        .collect();
    format!(
        "impl From<&{core_path}> for {name} {{\n    fn from(val: &{core_path}) -> Self {{\n        \
         match val {{\n{arms}        }}\n    }}\n}}"
    )
}

#[cfg(test)]
mod bytes_tests;
pub mod capsule;
mod capsule_methods;
mod cfg_fields;
#[cfg(test)]
mod cfg_variant_e2e_tests;
mod enum_method_body;
mod value_members;

/// The interpreter the generated Python is exercised with: `PYO3_PYTHON` when the environment
/// names one (the interpreter the binding targets), otherwise `python3` from `PATH`.
#[cfg(test)]
pub(crate) fn probe_python() -> String {
    std::env::var("PYO3_PYTHON")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "python3".to_string())
}
mod components;
mod config;
mod configured;
use crate::backends::pyo3::keyword_params::rename_keyword_parameters;
use crate::backends::pyo3::trait_bridge::scoped_context::lazy_readers;
use crate::codegen::private_accessors::{with_private_accessor_fields_except, with_private_accessor_methods};
use configured::ConfiguredPyo3Backend;
mod config_opaque;
pub(in crate::backends::pyo3) mod constructors;
#[cfg(test)]
mod dataclass_closure_tests;
pub mod enums;
pub mod errors;
pub mod functions;
mod host_getters;
pub(crate) mod managed_runtime;
pub(in crate::backends::pyo3) mod method_conversions;
pub mod methods;
mod mutex;
#[cfg(test)]
mod native_delegation_tests;
#[cfg(test)]
mod nested_data_enum_tests;
#[cfg(test)]
mod nested_serde_default_tests;
mod opaque_fields;
mod opaque_helpers;
mod postprocess;
mod public_files;
mod serde_defaults;
pub mod service_api;
mod support_items;
#[cfg(test)]
mod tests;
mod transparent_strings;
pub mod types;
pub(in crate::backends::pyo3) use types::{natively_accepted_dataclasses, type_has_from_json};
// pub(crate): e2e::codegen::python calls `crate_has_serde` to mirror the pyo3 backend's
// crate-level serde detection, and `options_dataclass_type_names`/`options_return_dataclass_names`
// to know which type names `__init__.py` exports as the `options.py` dataclass (fields and forwarded instance methods, no static helpers) rather
// than the native `#[pyclass]` -- required before trusting the from_json eligibility predicate,
// which only knows what the native class carries, not which class the public name resolves to. ~keep
pub(crate) use types::{
    crate_has_serde, forwarded_method_names, options_dataclass_type_names, options_return_dataclass_names,
    python_visible_field_name,
};
pub(in crate::backends::pyo3) mod wire_schema;

use crate::backends::pyo3::type_map::Pyo3Mapper;
use crate::codegen::builder::RustFileBuilder;
use crate::codegen::generators;
use crate::core::backend::{Backend, BuildConfig, BuildDependency, Capabilities, GeneratedFile};
use crate::core::config::{AdapterPattern, Language, ResolvedCrateConfig, resolve_output_dir};
use crate::core::ir::ApiSurface;
use ahash::AHashSet;
use capsule::gen_capsule_function;
use capsule_methods::rewrite_capsule_methods;
use std::path::PathBuf;

pub struct Pyo3Backend;

impl Backend for ConfiguredPyo3Backend {
    fn name(&self) -> &str {
        "pyo3"
    }

    fn language(&self) -> Language {
        Language::Python
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            supports_async: true,
            supports_classes: true,
            supports_enums: true,
            supports_option: true,
            supports_result: true,
            supports_service_api: true,
            ..Capabilities::default()
        }
    }

    fn generate_bindings(&self, api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        let _class_names = crate::codegen::error_gen::reserve_python_class_names(config, &api.types, &api.enums);
        // to the core crate — which resolves the cfg itself — and emits no `#[cfg]` gate on the
        // wrapper, so two same-named entries would otherwise produce duplicate `#[pyfunction]`
        self.validate_host_aliases(api, config)?;
        let sorted_api = crate::backends::ir_order::with_sorted_items(api).with_deduped_functions();
        let sorted_api = rename_keyword_parameters(&sorted_api);
        let deduped_api = with_private_accessor_fields_except(&sorted_api, lazy_readers(config));
        let api = &deduped_api;
        let active_trait_bridges: Vec<crate::core::config::TraitBridgeConfig> = config
            .trait_bridges_for(crate::core::config::Language::Python)
            .cloned()
            .collect();
        use crate::backends::pyo3::trait_bridge::scoped_context::{RUNTIME, ScopedContextAccessor};
        let scoped_contexts = config
            .python
            .as_ref()
            .map(|python| {
                ScopedContextAccessor::resolve(api, config, &active_trait_bridges, &python.visitor_context_accessors)
            })
            .transpose()?
            .unwrap_or_default();

        // should store them as `Option<Py<PyAny>>` with `#[serde(skip)]` so the visitor can
        let mut trait_type_names: ahash::AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_trait)
            .map(|t| t.name.clone())
            .collect();
        for bridge in &active_trait_bridges {
            if crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge, api).is_none() {
                continue;
            }
            if bridge.bind_via == crate::core::config::BridgeBinding::OptionsField
                && let Some(alias) = &bridge.type_alias
            {
                trait_type_names.insert(alias.clone());
            }
        }
        let mapper = Pyo3Mapper { trait_type_names };
        let core_import = config.core_import_name();
        // This binding's own configured feature set (already expanded through the core crate's
        // `[features]` graph), used to decide whether a FOREIGN-owned cfg-gated enum variant is
        // provably unreachable for this binding -- see
        // `codegen::conversions::enums::enum_conversion_needs_catch_all_for_features`. ~keep
        let enabled_features = crate::codegen::cfg::enabled_features_for_language(config, Language::Python);

        let output_dir = resolve_output_dir(config.output_paths.get("python"), &config.name, "crates/{name}-py/src/");
        let has_serde = crate_has_serde(config);
        let to_json_types = crate::codegen::conversions::pyo3_to_json_type_names(api, has_serde);

        let mut adapter_bodies = crate::adapters::build_adapter_bodies(config, Language::Python)?;

        let mut builder = RustFileBuilder::new().with_generated_header();
        support_items::add_generated_module_attributes(
            &mut builder,
            &config.extra_clippy_allows,
            &config.crate_attributes,
        );
        builder.add_import("pyo3::prelude::*");
        // import is needed — that would trigger clippy::single_component_path_imports.
        if api_uses_bytes(api) {
            support_items::add_py_backed_bytes(&mut builder);
        }

        if has_serde {
            builder.add_import("serde_json");
        }

        for trait_path in generators::collect_trait_imports(api) {
            builder.add_import(&trait_path);
        }

        let has_async = managed_runtime::has_async(api);
        if has_async {
            builder.add_import("pyo3_async_runtimes");
            let has_async_error = api
                .functions
                .iter()
                .any(|f| f.is_async && !f.sanitized && f.error_type.is_some())
                || api
                    .types
                    .iter()
                    .flat_map(|t| &t.methods)
                    .chain(api.enums.iter().flat_map(|e| &e.methods))
                    .any(|m| m.is_async && !m.sanitized && m.error_type.is_some());
            if has_async_error {
                builder.add_import("pyo3::exceptions::PyRuntimeError");
            }
        }

        // binding-side #[pyclass] wrapper structs and must be treated as opaque in return wrapping
        let opaque_types = config_opaque::opaque_type_names(api, config);
        // Types that both take a borrowed core argument and have a borrowed `From<&T>` conversion
        // generated below. Storing the names in the config prevents a `PyRef` on a type the
        // conversion loop declined to emit.
        let pyref_types = pyo3_pyref_param_type_names(api, &opaque_types);
        let error_converters: Vec<String> = api
            .errors
            .iter()
            .map(|e| {
                use heck::ToSnakeCase;
                format!("{}_to_py_err", e.name.to_snake_case())
            })
            .collect();
        let mut cfg = config::binding_config(&core_import, has_serde);
        let mut cfg_unsendable = config::unsendable_binding_config(&core_import, has_serde);
        let type_paths = crate::codegen::generators::type_paths::build_type_path_lookup(api);
        // Every free function, method and associated function raises the typed exception through the
        // converter for its declared error type. Set before the method configs below copy it. ~keep
        cfg.error_converters = Some(&error_converters);
        cfg_unsendable.error_converters = Some(&error_converters);
        cfg.type_paths = Some(&type_paths);
        cfg_unsendable.type_paths = Some(&type_paths);
        cfg.pyref_param_type_names = Some(&pyref_types);
        cfg_unsendable.pyref_param_type_names = Some(&pyref_types);
        // Methods and opaque implementations keep the plain `Vec<u8>` boundary (their call sites
        // have their own conversion paths); only DTO fields, constructors and free functions use
        // the borrowed byte wrapper.
        let methods_cfg = {
            let mut cfg = cfg;
            cfg.bytes_type_override = None;
            cfg
        };
        let unsendable_methods_cfg = {
            let mut cfg = cfg_unsendable;
            cfg.bytes_type_override = None;
            cfg
        };
        let data_enum_names: Vec<String> = api
            .enums
            .iter()
            .filter(|e| generators::enum_has_data_variants(e))
            .map(|e| e.name.clone())
            .collect();
        let bridge_type_aliases: Vec<String> = config
            .trait_bridges_for(Language::Python)
            .filter(|b| crate::backends::pyo3::trait_bridge::active_bridge_trait(b, api).is_some())
            .filter_map(|b| b.type_alias.clone())
            .collect();
        let conversion_opaque_set: AHashSet<String> =
            opaque_types.iter().chain(bridge_type_aliases.iter()).cloned().collect();
        transparent_strings::add_adapters(&mut adapter_bodies, api, &core_import, &opaque_types, &mapper, &cfg);
        mutex::lock_stream_owners(&mut adapter_bodies, api, config)?;
        let mut opaque_names_vec: Vec<String> = opaque_types.iter().cloned().collect();
        let serializable_opaque_names_vec: Vec<String> = data_enum_names.clone();
        opaque_names_vec.extend(data_enum_names);
        opaque_names_vec.extend(bridge_type_aliases);
        opaque_fields::extend_nonserializable_records(api, &mut opaque_names_vec, &serializable_opaque_names_vec);
        cfg.opaque_type_names = &opaque_names_vec;
        cfg_unsendable.opaque_type_names = &opaque_names_vec;
        cfg.serializable_opaque_type_names = &serializable_opaque_names_vec;
        cfg_unsendable.serializable_opaque_type_names = &serializable_opaque_names_vec;
        // emitted `#[new]` filters out fields with `f.cfg.is_some()`, but the python
        let never_skip_cfg_field_names = cfg_fields::never_skip_cfg_field_names(api, config);
        cfg.never_skip_cfg_field_names = &never_skip_cfg_field_names;
        cfg_unsendable.never_skip_cfg_field_names = &never_skip_cfg_field_names;
        let mutex_types: AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_opaque && generators::type_needs_mutex(t))
            .map(|t| t.name.clone())
            .collect();
        if !mutex_types.is_empty() {
            builder.add_item(&crate::codegen::handle_locks::each_lock_helpers());
        }
        let tokio_mutex_types: AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_opaque && generators::type_needs_tokio_mutex(t))
            .map(|t| t.name.clone())
            .collect();
        if !tokio_mutex_types.is_empty() {
            builder.add_item(&crate::codegen::handle_locks::tokio_lock_helper());
        }
        if !opaque_types.is_empty() {
            builder.add_import("std::sync::Arc");
            if mutex_types.iter().any(|n| !tokio_mutex_types.contains(n)) {
                builder.add_import("std::sync::Mutex");
            }
        }

        let public_dataclasses =
            natively_accepted_dataclasses(api, &config.dto, &public_files::python_reexported_types(config));
        if !public_dataclasses.is_empty() || !active_trait_bridges.is_empty() {
            builder.add_item(&crate::backends::pyo3::template_env::render(
                "package_record.rs.jinja",
                crate::alef_context! { package => public_files::python_package_name(config) },
            ));
        }
        if !public_dataclasses.is_empty() {
            let dataclasses: Vec<_> = public_dataclasses
                .iter()
                .map(|name| minijinja::context! { name => name, snake => heck::ToSnakeCase::to_snake_case(name.as_str()) })
                .collect();
            builder.add_item(&crate::backends::pyo3::template_env::render(
                "public_dataclass_argument.rs.jinja",
                crate::alef_context! {
                    package => public_files::python_package_name(config),
                    dataclasses => dataclasses,
                },
            ));
        }

        let type_ref_is_map = functions::holds_map;
        let has_maps = api.types.iter().any(|t| {
            t.fields.iter().any(|f| type_ref_is_map(&f.ty))
                || t.methods
                    .iter()
                    .any(|m| m.params.iter().any(|p| type_ref_is_map(&p.ty)) || type_ref_is_map(&m.return_type))
        }) || api
            .functions
            .iter()
            .any(|f| f.params.iter().any(|p| type_ref_is_map(&p.ty)) || type_ref_is_map(&f.return_type));
        if has_maps {
            builder.add_import("std::collections::HashMap");
        }

        support_items::add_py_visitor_ref(&mut builder);

        support_items::add_json_helpers(&mut builder);

        // Every generated sync callback (trait method, visitor, plugin lifecycle) and the
        // service handler bridges call `crate::alef_run_off_worker`, so emit it once here.
        if !active_trait_bridges.is_empty() || !api.services.is_empty() {
            support_items::add_worker_offload(&mut builder);
        }

        let custom_mods = config.custom_modules.for_language(Language::Python);
        for module in custom_mods {
            builder.add_item(&format!("pub mod {module};"));
        }

        // `#[pyfunction]` entrypoints are compiled and can be registered in the module init.
        if !api.services.is_empty() {
            builder.add_item("pub mod service;");
        }

        if !config.components.is_empty() {
            builder.add_item(&components::gen_component_runtime(api, config)?);
        }

        for adapter in &config.adapters {
            match adapter.pattern {
                AdapterPattern::Streaming => {
                    let key = crate::adapters::stream_struct_key(adapter);
                    if let Some(struct_code) = adapter_bodies.get(&key) {
                        builder.add_item(struct_code);
                    }
                }
                AdapterPattern::CallbackBridge => {
                    let struct_key = format!("{}.__bridge_struct__", adapter.name);
                    let impl_key = format!("{}.__bridge_impl__", adapter.name);
                    if let Some(struct_code) = adapter_bodies.get(&struct_key) {
                        builder.add_item(struct_code);
                    }
                    if let Some(impl_code) = adapter_bodies.get(&impl_key) {
                        builder.add_item(impl_code);
                    }
                }
                _ => {}
            }
        }

        let py_exclude_functions: ahash::AHashSet<String> = config
            .python
            .as_ref()
            .map(|c| c.exclude_functions.iter().cloned().collect())
            .unwrap_or_default();
        crate::codegen::handle_locks::reject_unsupported_mut_handles(
            api.functions.iter().filter(|f| !py_exclude_functions.contains(&f.name)),
            api.types.iter().filter(|t| !t.binding_excluded),
            &opaque_types,
            &mutex_types,
            false,
        )?;
        // otherwise emit as a SECOND `#[pyfunction]` of the same Rust name — a redefinition
        let bridge_duck_register_fns: AHashSet<&str> = config
            .trait_bridges_for(Language::Python)
            .filter(|b| crate::backends::pyo3::trait_bridge::active_bridge_trait(b, api).is_some())
            .filter_map(|b| crate::codegen::generators::trait_bridge::bridge_register_symbol(b))
            .collect();
        // Shared with the visitor trait bridge and the `.pyi` protocol stub, both of which write
        // a generated class name and must not name one this loop skips. ~keep
        let py_exclude_types = binding_exclusions::pyclass_absent_type_names(config, &api.types, &api.errors);
        let send_sync_types = config_opaque::send_sync_type_names(api, config, &py_exclude_types)?;
        // An async call that carries a thread-bound opaque type leaks it: pyo3 refuses to drop
        // it on a runtime thread. The generator cannot make the type sendable for the project,
        // so it names the option that does (alef #526). ~keep
        for thread_bound in async_thread_bound::thread_bound_async_types(api, &opaque_types, &send_sync_types) {
            tracing::warn!(
                item = %thread_bound.item,
                type_name = %thread_bound.type_name,
                role = thread_bound.role.as_str(),
                "python async call crosses the runtime boundary with a thread-bound opaque type; \
                 list it in `python.send_sync_types` so pyo3 may drop it off-thread (alef #526)"
            );
        }
        // Types listed in capsule_types bypass #[pyclass] generation entirely — they are
        let capsule_types = config
            .python
            .as_ref()
            .map(|c| c.capsule_types.clone())
            .unwrap_or_default();
        let release_gil = config.python.as_ref().is_some_and(|python| python.release_gil);

        let mut error_type_names: AHashSet<String> = AHashSet::new();
        for error in &api.errors {
            error_type_names.insert(error.name.clone());
            for variant in &error.variants {
                let exc_name = crate::codegen::error_gen::python_exception_name(&variant.name, &error.name);
                error_type_names.insert(exc_name);
            }
        }
        transparent_strings::reject_unsupported_flattened_wrapper_fields(api, |typ| {
            !typ.is_trait
                && !typ.is_opaque
                && !typ.binding_excluded
                && !py_exclude_types.contains(&typ.name)
                && !capsule_types.contains_key(typ.name.as_str())
                && !error_type_names.contains(typ.name.as_str())
        })?;

        // Track emitted #[pyclass] struct names to prevent duplicate definitions (E0255/E0428).
        let mut emitted_pyclass_names: AHashSet<&str> = AHashSet::new();
        // core types whose `impl Default` is `#[alef(skip)]`'d (so `has_default` is false on the
        let default_required_types = cfg_fields::default_required_types(api);
        // whose type is not in the convertible set) must keep #[derive(Default)] instead of
        let core_to_binding_for_default = crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
        cfg.emit_delegating_default_for_types = Some(&core_to_binding_for_default);
        cfg_unsendable.emit_delegating_default_for_types = Some(&core_to_binding_for_default);
        // Same convertible set already gates `gen_from_core_to_binding_cfg` below (see
        // `core_to_binding` a few hundred lines down) -- reusing it here guarantees the
        // `From<core::Type>` a delegating `Deserialize` needs is always emitted too. ~keep
        cfg.delegate_deserialize_to_core_for_types = Some(&core_to_binding_for_default);
        cfg_unsendable.delegate_deserialize_to_core_for_types = Some(&core_to_binding_for_default);
        // Structs a `crate::serde_defaults` shim may produce by `.into()` from a resolved core
        // default: exactly the ones `core_to_binding_from_impl_emitted` gives a `From<core::T>`,
        // minus anything the loop below never emits as a pyclass (excluded, capsule, error). ~keep
        let mirrored_structs: serde_defaults::MirroredStructs = api
            .types
            .iter()
            .filter(|typ| !typ.is_trait && !typ.is_opaque && !py_exclude_types.contains(&typ.name))
            .filter(|typ| !error_type_names.contains(typ.name.as_str()))
            .filter(|typ| !capsule_types.contains_key(typ.name.as_str()))
            .filter(|typ| {
                crate::codegen::conversions::core_to_binding_from_impl_emitted(typ, &core_to_binding_for_default)
            })
            .map(|typ| typ.name.clone())
            .collect();
        // The constructor emitter re-types the bridge's carrier field as a bridge parameter,
        // so reading the raw `config.trait_bridges` here made it do that for a bridge pyo3
        // does not emit. Harmless on its own -- the declaration it produced matched the one
        // the ordinary field walk emits -- but once the per-language prune marks the carrier
        // `binding_excluded`, the mirror loses the field while `#[new]` keeps assigning it:
        // `error[E0560]: struct RunOptions has no field named on_progress` (alef #480). Same
        // filtered list the wrapper and stub passes already use. ~keep
        let convertible = crate::codegen::conversions::convertible_types(api);
        for typ in api
            .types
            .iter()
            .filter(|typ| !typ.is_trait && !py_exclude_types.contains(&typ.name))
        {
            if error_type_names.contains(typ.name.as_str()) {
                continue;
            }
            // Capsule types bypass #[pyclass] entirely — they travel as raw PyCapsule handles
            // produce an unused #[pyclass] that conflicts with the capsule-based call sites.
            if capsule_types.contains_key(typ.name.as_str()) {
                continue;
            }
            if !emitted_pyclass_names.insert(typ.name.as_str()) {
                continue;
            }
            let type_cfg = if opaque_types.contains(typ.name.as_str()) && !send_sync_types.contains(&typ.name) {
                &cfg_unsendable
            } else {
                &cfg
            };
            let methods_type_cfg = if opaque_types.contains(typ.name.as_str()) && !send_sync_types.contains(&typ.name) {
                &unsendable_methods_cfg
            } else {
                &methods_cfg
            };
            if typ.is_opaque {
                crate::codegen::mut_writeback::reject_mut_dto_methods(
                    typ,
                    &opaque_types,
                    &adapter_bodies,
                    crate::codegen::mut_writeback::is_unwritable_mut_dto_param,
                )?;
                let mut struct_code = generators::gen_opaque_struct(typ, type_cfg);
                let mut impl_block = generators::gen_opaque_impl_block(
                    typ,
                    &mapper,
                    methods_type_cfg,
                    &opaque_types,
                    &mutex_types,
                    &adapter_bodies,
                );
                if tokio_mutex_types.contains(&typ.name) {
                    struct_code = mutex::rewrite_to_tokio_mutex_struct(&struct_code);
                    impl_block = mutex::rewrite_to_tokio_mutex_impl(&impl_block);
                }
                // PyCapsule objects instead of the (non-existent) #[pyclass] wrapper structs.
                if !capsule_types.is_empty() {
                    impl_block =
                        rewrite_capsule_methods(impl_block, typ, &capsule_types, &error_converters, release_gil);
                }
                // the type into a Python-level constructor by appending a `#[new]
                // block. pyo3 forbids multiple `#[pymethods] impl T` blocks (without
                // alongside the existing `#[staticmethod] pub fn new`. The two
                // `#[new]` attribute regardless of the Rust name.
                if typ.is_variant_wrapper
                    && !impl_block.is_empty()
                    && let Some(ctor_body) = opaque_helpers::variant_wrapper_constructor_body(typ, &mapper)
                {
                    impl_block = opaque_helpers::inject_into_impl_block(&impl_block, &ctor_body);
                }
                impl_block = value_members::add_type_comparisons(impl_block, typ, api, config, &convertible);
                opaque_helpers::add_opaque_items(&mut builder, typ, &struct_code, impl_block, &default_required_types);
                // Client constructor — emit a separate #[pymethods] impl with #[new]
                if let Some(ctor) = config.client_constructors.get(&typ.name) {
                    let ctor_body = generators::gen_opaque_constructor(ctor, &typ.name, &core_import, "#[new]");
                    let ctor_impl = format!("#[pymethods]\nimpl {} {{\n{}}}", typ.name, ctor_body);
                    builder.add_item(&ctor_impl);
                }
            } else {
                // gen_struct adds #[derive(Default)] when typ.has_default is true,
                // attribute (e.g. `#[pyo3(get, name = "class")]`) and the serde rename
                // attribute (`#[serde(rename = "class")]`) so the user-facing API is unchanged.
                let type_name = typ.name.clone();
                let config_ref = config;
                // Heavy fields (strings, byte payloads, containers, nested mirrors) would rebuild
                // their whole Python object on every `#[pyo3(get)]` read; cache each one on the
                // instance instead. See `host_getters` and alef #1044. ~keep
                // The cache relies on the mirror being get-only after construction. `frozen`
                // supplies that guarantee; an `unsendable` mirror keeps plain field getters.
                let cache_fields = type_cfg
                    .struct_attrs
                    .iter()
                    .any(|attr| attr.starts_with("pyclass") && attr.contains("frozen"));
                let getters = host_getters::host_getters(typ, config_ref, &opaque_types, cache_fields);
                let struct_code = generators::gen_struct_with_rename(
                    typ,
                    &mapper,
                    type_cfg,
                    |field| {
                        let is_json_field = matches!(field.ty, crate::core::ir::TypeRef::Json);
                        let is_opt_json_field = field.optional && is_json_field
                            || matches!(&field.ty, crate::core::ir::TypeRef::Optional(inner) if matches!(inner.as_ref(), crate::core::ir::TypeRef::Json));
                        let json_attr = if is_opt_json_field {
                            Some("serde(default, deserialize_with = \"alef_json_str_opt::deserialize\")".to_string())
                        } else if is_json_field {
                            Some("serde(default, deserialize_with = \"alef_json_str::deserialize\")".to_string())
                        } else {
                            None
                        };

                        let mut attrs = if config_ref
                            .resolve_field_name(crate::core::config::Language::Python, &type_name, &field.name)
                            .is_some()
                        {
                            // `resolve_field_name` folds two renames that need opposite treatment
                            // here; `python_visible_field_name` owns that rule so every reader of
                            // the published attribute name gets the same answer.
                            //
                            // `serde(rename)` stays on the *wire* name in both cases, and prefers
                            // the core type's own `#[serde(rename)]` when it has one -- deriving
                            // the JSON key from the escaped Rust field name instead would silently
                            // move it. ~keep
                            let python_name = types::python_visible_field_name(config_ref, &type_name, field);
                            let wire_name = field.serde_rename.clone().unwrap_or_else(|| field.name.clone());
                            let mut attrs = vec![
                                format!("pyo3(get, name = \"{python_name}\")"),
                                format!("serde(rename = \"{wire_name}\")"),
                            ];
                            if let Some(a) = json_attr {
                                attrs.push(a);
                            }
                            attrs
                        } else if let Some(a) = json_attr {
                            vec![a]
                        } else {
                            vec![]
                        };
                        // A field whose core `#[serde(default = "path")]` names a private,
                        // unresolvable free function (e.g. `default_true`), or whose folded
                        // default is a resolved core function on an `Option<T>` field, cannot
                        // have that path mirrored verbatim -- `serde_default_field_attr`'s
                        // fallback in `codegen::generators::structs` correctly declines it and
                        // would leave the field required. Synthesize our own named function from
                        // the same folded `Default` value the extractor already proved for this
                        // field instead. Pushed here, before that fallback runs inside
                        // `gen_struct_with_rename`, whose `already_emitted_attrs` guard skips a
                        // field that already carries a `serde(default...)` attribute. ~keep
                        if !attrs.iter().any(|a| a.starts_with("serde(default"))
                            && let Some(fn_name) = serde_defaults::serde_default_fn_name(typ, field, &mirrored_structs)
                        {
                            attrs.push(format!("serde(default = \"crate::serde_defaults::{fn_name}\")"));
                        }
                        attrs
                    },
                    |field| {
                        config_ref.resolve_field_name(crate::core::config::Language::Python, &type_name, &field.name)
                    },
                );
                builder.add_item(&host_getters::rewrite_struct(&struct_code, &getters));
                let py_field_renames: std::collections::HashMap<String, String> = typ
                    .fields
                    .iter()
                    .filter_map(|field| {
                        config_ref
                            .resolve_field_name(crate::core::config::Language::Python, &type_name, &field.name)
                            .map(|renamed| (field.name.clone(), renamed))
                    })
                    .collect();
                let renames_ref = if py_field_renames.is_empty() {
                    None
                } else {
                    Some(&py_field_renames)
                };

                // A `#[pyo3(get)]` field getter and a `#[pymethods]` wrapper with the same
                // Python name both bind that name on the class; pyo3 registers the method last,
                // which silently kills the getter and makes the attribute a bound method. Drop
                // the wrapper so the field stays readable, matching every other backend. ~keep
                let py_visible_field_names: std::collections::HashSet<&str> =
                    crate::codegen::shared::binding_fields(&typ.fields)
                        .filter(|field| !crate::codegen::private_accessors::is_private_accessor_field(typ, field))
                        .map(|field| {
                            py_field_renames
                                .get(&field.name)
                                .map_or(field.name.as_str(), String::as_str)
                        })
                        .collect();
                let typ_without_field_collisions;
                let impl_typ = if typ
                    .methods
                    .iter()
                    .any(|method| !method.is_static && py_visible_field_names.contains(method.name.as_str()))
                {
                    let mut filtered = typ.clone();
                    filtered
                        .methods
                        .retain(|method| method.is_static || !py_visible_field_names.contains(method.name.as_str()));
                    typ_without_field_collisions = filtered;
                    &typ_without_field_collisions
                } else {
                    typ
                };

                let scoped = scoped_contexts.get(&typ.name);
                let scoped_typ;
                let impl_typ = if let Some(accessor) = scoped {
                    let mut filtered = impl_typ.clone();
                    filtered.methods.retain(|method| method.name != accessor.method());
                    scoped_typ = filtered;
                    &scoped_typ
                } else {
                    impl_typ
                };
                let mut impl_block = generators::gen_impl_block_with_renames(
                    impl_typ,
                    &mapper,
                    methods_type_cfg,
                    &adapter_bodies,
                    &opaque_types,
                    renames_ref,
                );
                // Delegated `&self`/`&mut self` methods rebuild the core value from `self` through
                // the lossy helper, which formats an unknown map value as `v`. `AlefPyBytes` must
                // be decoded like a scalar byte field (#1073). ~keep
                impl_block = transparent_strings::rewrite_lossy_self_bytes_fields(impl_block, typ);

                impl_block = constructors::replace_constructor_with_serde_rename(
                    &impl_block,
                    typ,
                    &mapper,
                    type_cfg,
                    renames_ref,
                    &active_trait_bridges,
                    type_cfg.never_skip_cfg_field_names,
                    api,
                    &public_dataclasses,
                );
                if constructors::has_field_constructor_beside_new(typ, api, config) {
                    let mut fields_only = typ.clone();
                    fields_only.methods.clear();
                    let block = generators::gen_impl_block_with_renames(
                        &fields_only,
                        &mapper,
                        methods_type_cfg,
                        &adapter_bodies,
                        &opaque_types,
                        renames_ref,
                    );
                    let block = constructors::replace_constructor_with_serde_rename(
                        &block,
                        &fields_only,
                        &mapper,
                        type_cfg,
                        renames_ref,
                        &active_trait_bridges,
                        type_cfg.never_skip_cfg_field_names,
                        api,
                        &public_dataclasses,
                    );
                    impl_block = constructors::add_beside_static_new(&impl_block, &block);
                }
                // Inject from_json staticmethod into the existing #[pymethods] block when serde
                if types::type_has_from_json(typ, api, has_serde) {
                    let core_type_path = crate::codegen::conversions::core_type_path(typ, &core_import);
                    let from_json_method = crate::backends::pyo3::template_env::render(
                        "from_json_method.jinja",
                        crate::alef_context! {
                            core_type_path => core_type_path,
                            has_lifetime_params => typ.has_lifetime_params,
                        },
                    );
                    let from_json_method = if to_json_types.contains(&typ.name) {
                        let to_json_method = crate::backends::pyo3::template_env::render(
                            "to_json_method.jinja",
                            crate::alef_context! { core_type_path => core_type_path },
                        );
                        format!("{from_json_method}\n{to_json_method}")
                    } else {
                        from_json_method
                    };
                    if impl_block.is_empty() {
                        let type_name = &typ.name;
                        impl_block = format!("#[pymethods]\nimpl {type_name} {{\n{from_json_method}\n}}");
                    } else {
                        if let Some(close_pos) = impl_block.rfind('}') {
                            impl_block.insert_str(close_pos, &format!("\n{from_json_method}\n"));
                        }
                    }
                }
                if let Some(accessor) = scoped {
                    let core_path = crate::codegen::conversions::core_type_path(typ, &core_import);
                    let method = accessor.method_source(&core_path);
                    if let Some(end) = impl_block.rfind('}') {
                        impl_block.insert_str(end, &method);
                    } else {
                        impl_block = format!("#[pymethods]\nimpl {} {{ {method} }}", typ.name);
                    }
                    builder.add_item(&accessor.declaration(&core_path));
                }
                // The cached field getters replace the `#[pyo3(get)]` attributes stripped from the
                // struct declaration above; their Python names are exactly the ones the field
                // getter used to bind. ~keep
                impl_block = host_getters::inject_into_impl(impl_block, &typ.name, &getters);
                impl_block = value_members::add_type_comparisons(impl_block, typ, api, config, &convertible);
                if !impl_block.is_empty() {
                    builder.add_item(&impl_block);
                }
            }
        }
        config_opaque::emit_wrappers(
            &mut builder,
            config,
            &capsule_types,
            &emitted_pyclass_names,
            &error_type_names,
            opaque_types.is_empty(),
        );

        // Referenced by #[serde(default = "crate::serde_defaults::...")] on struct fields.
        if has_serde && let Some(serde_module) = serde_defaults::gen_serde_defaults_module(api, &mirrored_structs) {
            builder.add_item(&serde_module);
        }

        // `@dataclass`/`dict`, not the compiled `#[pyclass]`) so enum-variant payloads of those
        let coercible_dto_names = wire_schema::coercible_dto_names(api, config);
        // A data-enum getter borrows its payload, so a unit enum that is not `Clone` needs a
        // conversion from a reference. ~keep
        let borrowed_payload_enums: AHashSet<&str> = api
            .enums
            .iter()
            .filter(|e| is_borrowed_payload_enum(e))
            .map(|e| e.name.as_str())
            .collect();
        let trait_return_dtos: AHashSet<String> = if has_serde {
            active_trait_bridges
                .iter()
                .filter_map(|bridge_cfg| {
                    let trait_type = crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge_cfg, api)?;
                    (!crate::backends::pyo3::trait_bridge::is_visitor_bridge(trait_type, bridge_cfg))
                        .then(|| wire_schema::trait_wire_schema_dto_type_names(trait_type, api))
                })
                .flatten()
                .collect()
        } else {
            AHashSet::new()
        };
        let coercion_section = wire_schema::emit_dto_coercion_section(
            api,
            has_serde,
            &coercible_dto_names,
            &trait_return_dtos,
            &core_import,
        );
        if !coercion_section.is_empty() {
            builder.add_item(&coercion_section);
        }

        for e in &api.enums {
            value_members::warn_unbound_enum_members(e, api, config);
            let env = value_members::MethodEnv {
                api,
                config,
                mapper: &mapper,
                cfg: &methods_cfg,
                opaque_types: &opaque_types,
                mutex_types: &mutex_types,
            };
            let core_path = crate::codegen::conversions::core_enum_path(e, &core_import);
            if generators::enum_has_data_variants(e) {
                // Emit a `#[staticmethod]` constructor for each data-carrying struct variant
                // magic `type="..."` string. The `#[new]` dict/kwargs/string constructor stays as-is
                let data_enum_code = generators::gen_pyo3_data_enum_with_coercion(
                    e,
                    &core_import,
                    Some(&mapper),
                    &coercible_dto_names,
                    &borrowed_payload_enums,
                );
                let is_host_enum = crate::codegen::cfg::is_host_owned_rust_path(&core_import, &e.rust_path);
                let data_enum_code =
                    transparent_strings::rewrite_data_enum_root_optional_fields(data_enum_code, e, is_host_enum);
                // in `default_required_types`) but the core `impl Default` is `#[alef(skip)]`'d
                let needs_default = default_required_types.contains(e.name.as_str())
                    && !data_enum_code.contains(&format!("impl Default for {}", e.name));
                let data_enum_code = value_members::add_enum_members(data_enum_code, e, &core_path, &env);
                builder.add_item(&data_enum_code);
                if needs_default {
                    builder.add_item(&opaque_helpers::emit_inner_default_impl(&e.name));
                }
            } else {
                let code = generators::gen_enum(e, &cfg, Some(enabled_features.as_slice()));
                builder.add_item(&value_members::add_enum_members(code, e, &core_path, &env));
            }
        }
        for f in &api.functions {
            if py_exclude_functions.contains(&f.name) {
                continue;
            }
            if bridge_duck_register_fns.contains(f.name.as_str()) {
                continue;
            }
            crate::codegen::mut_writeback::reject_unsupported_writeback(
                &f.name,
                &f.params,
                &f.return_type,
                &opaque_types,
            )?;
            crate::codegen::mut_writeback::reject_mut_dto_params(
                &f.name,
                &f.params,
                &opaque_types,
                crate::codegen::mut_writeback::is_unwritable_mut_dto_param,
            )?;
            let bridge_param = crate::backends::pyo3::trait_bridge::find_bridge_param(f, &active_trait_bridges);
            let bridge_field =
                crate::codegen::generators::trait_bridge::find_bridge_field(f, &api.types, &active_trait_bridges);
            if let Some((param_idx, bridge_cfg)) = bridge_param {
                let item = crate::backends::pyo3::trait_bridge::gen_bridge_function(
                    api,
                    f,
                    param_idx,
                    bridge_cfg,
                    &mapper,
                    &methods_cfg,
                    &adapter_bodies,
                    &opaque_types,
                    &core_import,
                    &error_converters,
                );
                builder.add_item(&crate::codegen::handle_locks::lock_bridge_function(
                    item,
                    &crate::codegen::handle_locks::core_function_path(f, &core_import),
                    f,
                    param_idx,
                    &mutex_types,
                    &tokio_mutex_types,
                )?);
            } else if let Some(ref bm) = bridge_field {
                let item = crate::backends::pyo3::trait_bridge::gen_bridge_field_function(
                    api,
                    f,
                    bm,
                    bm.bridge,
                    &mapper,
                    &methods_cfg,
                    &opaque_types,
                    &core_import,
                    &error_converters,
                );
                builder.add_item(&crate::codegen::handle_locks::lock_bridge_function(
                    item,
                    &crate::codegen::handle_locks::core_function_path(f, &core_import),
                    f,
                    bm.param_index,
                    &mutex_types,
                    &tokio_mutex_types,
                )?);
            } else if !capsule_types.is_empty() && capsule::function_involves_capsule(f, &capsule_types) {
                builder.add_item(&gen_capsule_function(
                    f,
                    &capsule_types,
                    &core_import,
                    &error_converters,
                    release_gil,
                ));
            } else {
                let mut fn_code =
                    generators::gen_function_with_mutex(f, &mapper, &cfg, &adapter_bodies, &opaque_types, &mutex_types);
                if !tokio_mutex_types.is_empty()
                    && fn_code.contains("Arc::new(std::sync::Mutex::new(")
                    && mutex::returns_tokio_mutex_type(f, &tokio_mutex_types)
                {
                    fn_code = fn_code.replace("Arc::new(std::sync::Mutex::new(", "Arc::new(tokio::sync::Mutex::new(");
                }
                if !adapter_bodies.contains_key(&f.name)
                    && generators::can_auto_delegate_function_with_named_let_bindings(f, &opaque_types)
                {
                    fn_code = transparent_strings::rewrite_function_root_optional_params(fn_code, f);
                }
                builder.add_item(&fn_code);
            }
        }

        // Trait marker classes — emit empty #[pyclass] structs for plugin traits so they can be
        for bridge_cfg in &active_trait_bridges {
            if crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge_cfg, api).is_none() {
                continue;
            }
            let trait_name = &bridge_cfg.trait_name;
            if !emitted_pyclass_names.insert(trait_name) {
                continue;
            }
            let marker_class = format!("#[pyclass(name = \"{trait_name}\")]\npub struct Py{trait_name}Marker;\n");
            builder.add_item(&marker_class);
        }

        if !scoped_contexts.is_empty() {
            builder.add_item(&format!("mod alef_visitor_scope {{\n{RUNTIME}\n}}"));
        }
        if !active_trait_bridges.is_empty() {
            let needs_async_trait = active_trait_bridges.iter().any(|bridge_cfg| {
                api.types
                    .iter()
                    .find(|t| t.is_trait && t.name == bridge_cfg.trait_name)
                    .is_some_and(|trait_type| trait_type.methods.iter().any(|m| m.is_async))
            });
            if needs_async_trait {
                builder.add_import("async_trait::async_trait");
            }
            if opaque_types.is_empty() {
                builder.add_import("std::sync::Arc");
            }
            let reexported_types = config
                .python
                .as_ref()
                .map(|c| c.reexported_types.clone())
                .unwrap_or_default();
            let bridge_pyclass_absent_types =
                binding_exclusions::pyclass_absent_type_names(config, &api.types, &api.errors);
            // Precomputed once for this trait-bridge loop rather than inside
            // `context_binding_class` per bridge -- the fixpoint is transitive over every type and
            // field in `api`, so a per-bridge recompute scales as bridges x fixpoint instead of
            // once. ~keep
            let bridge_core_to_binding_convertible_types =
                crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
            builder.add_item(&crate::backends::pyo3::template_env::render(
                "trait_bridge/options_from_native_helper.jinja",
                crate::alef_context! {
                    package => public_files::python_package_name(config),
                    py_to_json_helper => crate::codegen::generators::dto_coercion::PYO3_PY_TO_JSON_HELPER,
                },
            ));
            for bridge_cfg in &active_trait_bridges {
                if let Some(trait_type) = crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge_cfg, api) {
                    let bridge = crate::backends::pyo3::trait_bridge::gen_trait_bridge_with_host_aliases(
                        trait_type,
                        bridge_cfg,
                        &core_import,
                        &config.error_type_name(),
                        &config.trait_bridge_error_constructor_expr(&bridge_cfg.trait_name, Some(Language::Python)),
                        api,
                        &reexported_types,
                        &bridge_pyclass_absent_types,
                        &bridge_core_to_binding_convertible_types,
                        &self.host_aliases.for_trait(trait_type),
                        bridge_cfg
                            .context_type
                            .as_ref()
                            .and_then(|name| scoped_contexts.get(name)),
                        has_serde,
                    )?;
                    for imp in &bridge.imports {
                        builder.add_import(imp);
                    }
                    builder.add_item(&bridge.code);
                }
            }
        }

        let module_name = config.python_module_name();
        let mut seen_exceptions = AHashSet::new();
        for family in
            crate::codegen::error_gen::exception_families(api, crate::codegen::error_gen::ExceptionNaming::Python)?
        {
            builder.add_item(&crate::codegen::error_gen::gen_pyo3_error_types_with_parent(
                &family.error,
                &module_name,
                &mut seen_exceptions,
                family.parent.as_deref(),
            ));
        }
        support_items::add_error_converters(
            &mut builder,
            &api.errors,
            &core_import,
            config.trait_bridge_preserves_error_source(Language::Python) && !active_trait_bridges.is_empty(),
            crate::backends::pyo3::trait_bridge::has_registry_wrappers(&active_trait_bridges, api),
        );

        let binding_to_core = crate::codegen::conversions::convertible_types(api);
        let core_to_binding = crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
        // `to_json` converts its type back to core, so those types need the conversion even when
        // no signature takes them. ~keep
        let mut input_types = crate::codegen::conversions::input_type_names(api);
        input_types.extend(to_json_types.iter().cloned());
        input_types.extend(
            api.types
                .iter()
                .filter(|typ| {
                    crate::backends::pyo3::value_traits::type_comparisons(typ, api, config, &convertible)
                        .is_some_and(|c| c.value != crate::backends::pyo3::value_traits::CoreValue::Inner)
                })
                .map(|typ| typ.name.clone()),
        );
        input_types.extend(crate::backends::pyo3::enum_methods::conversion_inputs(api, config));
        crate::codegen::conversions::close_over_field_types(api, &mut input_types);
        let py_field_renames = cfg_fields::py_field_renames(api, config);
        let pyo3_conversion_cfg = crate::codegen::conversions::ConversionConfig {
            option_duration_on_defaults: true,
            bytes_fields_are_owned_vec: true,
            binding_field_renames: if py_field_renames.is_empty() {
                None
            } else {
                Some(&py_field_renames)
            },
            opaque_types: Some(&conversion_opaque_set),
            never_skip_cfg_field_names: &never_skip_cfg_field_names,
            configured_features: Some(enabled_features.as_slice()),
            // `generators::gen_enum` (the fieldless-enum wrapper declaration below) now drops a
            // FOREIGN cfg-gated variant this binding's own feature set proves unreachable, so the
            // binding->core catch-all decision must know the declaration can leave a gap-free
            // match on its own -- mirroring NAPI, the only other backend that sets this. Scoped
            // correctly: this flag only affects `gen_enum_from_binding_to_core_cfg`, and pyo3
            // reaches that only for the same fieldless enums `generators::gen_enum` declares (data
            // enums use the struct-wrapper path below instead, which never calls either function).
            // ~keep
            declaration_drops_unreachable_foreign_variants: true,
            ..Default::default()
        };
        for typ in api
            .types
            .iter()
            .filter(|typ| !typ.is_trait && !py_exclude_types.contains(&typ.name))
        {
            if input_types.contains(&typ.name)
                && crate::codegen::conversions::can_generate_conversion(typ, &binding_to_core)
            {
                let conversion =
                    crate::codegen::conversions::gen_from_binding_to_core_cfg(typ, &core_import, &pyo3_conversion_cfg);
                builder.add_item(&transparent_strings::rewrite_binding_to_core_fields(
                    conversion,
                    typ,
                    &pyo3_conversion_cfg,
                    false,
                ));
            }
            if pyref_types.contains(&typ.name)
                && crate::codegen::conversions::can_generate_conversion(typ, &binding_to_core)
                && let Some(conversion) = crate::codegen::conversions::gen_from_binding_ref_to_core_cfg(
                    typ,
                    &core_import,
                    &pyo3_conversion_cfg,
                )
            {
                builder.add_item(&transparent_strings::rewrite_binding_to_core_fields(
                    conversion,
                    typ,
                    &pyo3_conversion_cfg,
                    true,
                ));
            }
            if crate::codegen::conversions::core_to_binding_from_impl_emitted(typ, &core_to_binding) {
                let conversion = crate::codegen::conversions::gen_from_core_to_binding_cfg(
                    typ,
                    &core_import,
                    &conversion_opaque_set,
                    &pyo3_conversion_cfg,
                );
                builder.add_item(&transparent_strings::rewrite_core_to_binding_fields(
                    conversion,
                    typ,
                    &pyo3_conversion_cfg,
                ));
            }
        }
        // Fieldless enums only: a data-carrying enum (`enum_has_data_variants`) never reaches a
        // `From<core::Enum> for BindingEnum>` match at all in PyO3 -- it is represented as a
        // per-variant `#[pyclass]` union instead, so there is no catch-all arm for
        // `configured_features` to prune here. `_cfg` variants (not the plain
        // `gen_enum_from_binding_to_core`/`gen_enum_from_core_to_binding`, which default
        // `configured_features` to `None`) are required so a foreign cfg-gated fieldless variant
        // this binding's own feature set proves unreachable does not leave behind an unreachable
        // `_ => Default::default()` catch-all under `-D warnings` (alef #544). Reusing
        // `pyo3_conversion_cfg` is safe here: every field it sets besides `configured_features`
        // (`option_duration_on_defaults`, `binding_field_renames`, `opaque_types`,
        // `never_skip_cfg_field_names`) is unread by the enum conversion path. ~keep
        for e in &api.enums {
            if generators::enum_has_data_variants(e) {
                continue;
            }
            if input_types.contains(&e.name) && crate::codegen::conversions::can_generate_enum_conversion(e) {
                builder.add_item(&crate::codegen::conversions::gen_enum_from_binding_to_core_cfg(
                    e,
                    &core_import,
                    &pyo3_conversion_cfg,
                ));
            }
            if crate::codegen::conversions::can_generate_enum_conversion_from_core(e) {
                builder.add_item(&crate::codegen::conversions::gen_enum_from_core_to_binding_cfg(
                    e,
                    &core_import,
                    &pyo3_conversion_cfg,
                ));
            }
            if is_borrowed_payload_enum(e) {
                builder.add_item(&gen_enum_from_core_reference(e, &core_import));
            }
        }

        if has_async {
            builder.add_item(&methods::gen_async_runtime_init());
        }

        builder.add_item(&methods::gen_module_init(&config.python_module_name(), api, config));

        let mut content = builder.build();
        postprocess::clear_bridge_builder_opaque_params(&mut content, config);
        postprocess::wrap_optional_default_args(&mut content, api, config);
        if content.contains("alef_hold_across_await(") {
            content.push_str(&crate::codegen::handle_locks::hold_across_await_helper());
        }
        if has_async {
            managed_runtime::apply(&mut content, config);
            content.push_str(&managed_runtime::support(config));
        }
        crate::codegen::core_cancellation::apply(&mut content, &api.functions, config, |name| {
            py_exclude_functions.contains(name)
        })?;

        Ok(vec![GeneratedFile {
            path: PathBuf::from(&output_dir).join("lib.rs"),
            content: crate::codegen::mandatory_features::widen_feature_gates(&content, config, Language::Python),
            generated_header: false,
        }])
    }

    fn generate_type_stubs(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        let _class_names = crate::codegen::error_gen::reserve_python_class_names(config, &api.types, &api.enums);
        // Rust binding does — Python has no `#[cfg]`, so two same-named defs in the `.pyi`
        let sorted_api = crate::backends::ir_order::with_sorted_items(api).with_deduped_functions();
        let sorted_api = rename_keyword_parameters(&sorted_api);
        let deduped_api = with_private_accessor_methods(&sorted_api, lazy_readers(config));
        public_files::generate_type_stubs(&deduped_api, config)
    }

    fn generate_public_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        let _class_names = crate::codegen::error_gen::reserve_python_class_names(config, &api.types, &api.enums);
        let sorted_api = crate::backends::ir_order::with_sorted_items(api).with_deduped_functions();
        let sorted_api = rename_keyword_parameters(&sorted_api);
        let deduped_api = with_private_accessor_methods(&sorted_api, lazy_readers(config));
        public_files::generate_public_api(&deduped_api, config)
    }

    fn generate_service_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        let sorted_api = crate::backends::ir_order::with_sorted_items(api);
        let mut files = service_api::generate(&rename_keyword_parameters(&sorted_api), config)?;
        if managed_runtime::has_async(api) {
            for file in files
                .iter_mut()
                .filter(|file| file.path.extension().is_some_and(|ext| ext == "rs"))
            {
                managed_runtime::apply(&mut file.content, config);
            }
        }
        Ok(files)
    }

    fn build_config(&self) -> Option<BuildConfig> {
        Some(BuildConfig {
            tool: "maturin",
            crate_suffix: "-py",
            build_dep: BuildDependency::None,
            post_build: vec![],
        })
    }

    fn trait_bridge_registration_surface(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> Vec<crate::core::backend::TraitBridgeRegistrationSurface> {
        config
            .trait_bridges_for(Language::Python)
            .filter_map(|bridge| {
                crate::backends::pyo3::trait_bridge::active_bridge_trait(bridge, api)?;
                let surface = crate::core::backend::TraitBridgeRegistrationSurface {
                    trait_name: bridge.trait_name.clone(),
                    register_symbol: crate::codegen::generators::trait_bridge::bridge_register_symbol(bridge)
                        .map(str::to_owned),
                    unregister_symbol: bridge.unregister_fn.clone(),
                    clear_symbol: bridge.clear_fn.clone(),
                };
                let emits_nothing = surface.register_symbol.is_none()
                    && surface.unregister_symbol.is_none()
                    && surface.clear_symbol.is_none();
                (!emits_nothing).then_some(surface)
            })
            .collect()
    }
}

/// Whether any field, free-function parameter or return value carries a `Bytes` payload, so the
/// generated module needs the `AlefPyBytes` wrapper.
fn api_uses_bytes(api: &ApiSurface) -> bool {
    fn ty_has_bytes(ty: &crate::core::ir::TypeRef) -> bool {
        use crate::core::ir::TypeRef;
        match ty {
            TypeRef::Bytes => true,
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => ty_has_bytes(inner),
            TypeRef::Map(key, value) => ty_has_bytes(key) || ty_has_bytes(value),
            _ => false,
        }
    }
    api.types
        .iter()
        .any(|typ| typ.fields.iter().any(|field| ty_has_bytes(&field.ty)))
        || api
            .functions
            .iter()
            .any(|func| func.params.iter().any(|param| ty_has_bytes(&param.ty)) || ty_has_bytes(&func.return_type))
}

/// Type names of non-opaque `Named` parameters the core takes by reference and for which a
/// borrowed `From<&T>` conversion can be emitted. These are accepted as `PyRef` by free functions.
fn pyo3_pyref_param_type_names(api: &ApiSurface, opaque_types: &AHashSet<String>) -> AHashSet<String> {
    let convertible = crate::codegen::conversions::convertible_types(api);
    let mut names = AHashSet::new();
    for param in api.functions.iter().flat_map(|func| func.params.iter()) {
        if !param.is_ref || param.optional || param.is_mut {
            continue;
        }
        let crate::core::ir::TypeRef::Named(name) = &param.ty else {
            continue;
        };
        if opaque_types.contains(name.as_str()) || names.contains(name.as_str()) {
            continue;
        }
        let Some(typ) = api.types.iter().find(|typ| &typ.name == name) else {
            continue;
        };
        if crate::codegen::conversions::can_generate_conversion(typ, &convertible)
            && crate::codegen::conversions::can_generate_ref_conversion(typ)
        {
            names.insert(name.clone());
        }
    }
    names
}
