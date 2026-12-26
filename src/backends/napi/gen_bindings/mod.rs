//! NAPI-RS (Node.js) backend: orchestration and `Backend` trait implementation.

mod async_variants;
mod cancellation;
pub mod capsule;
#[cfg(test)]
mod cfg_variant_e2e_tests;
#[cfg(test)]
mod compatible_regression_tests;
mod components;
mod config_opaque;
mod constructors;
pub(super) mod containers;
#[cfg(test)]
mod conversion_tests;
pub mod enums;
pub mod errors;
pub mod functions;
pub(super) mod inputs;
#[cfg(test)]
mod integer_validation_tests;
mod locked_handles;
pub mod methods;
#[cfg(test)]
mod native_wrapper_regression_tests;
pub mod service_api;
mod static_members;
mod support;
#[cfg(test)]
mod tests;
mod transparent_newtypes;
#[cfg(test)]
mod ts_surface_cfg_variant_tests;
mod type_stubs;
pub mod types;
mod wire_types;

use crate::backends::napi::type_map::NapiMapper;
use crate::codegen::builder::RustFileBuilder;
use crate::codegen::generators::{self, AsyncPattern, RustBindingConfig};
use crate::core::backend::{
    Backend, BuildConfig, BuildDependency, Capabilities, GeneratedFile, PostBuildStep, TraitBridgeRegistrationSurface,
};
use crate::core::config::{Language, NodeCapsuleTypeConfig, ResolvedCrateConfig, resolve_output_dir};
use crate::core::ir::{ApiSurface, TypeRef};
use ahash::AHashSet;
use constructors::{napi_default_constructor, napi_variant_wrapper_constructor};
use std::collections::HashMap;
use std::path::PathBuf;

pub struct NapiBackend;

impl NapiBackend {
    fn binding_config<'a>(core_import: &'a str, prefix: &'a str, has_serde: bool) -> RustBindingConfig<'a> {
        RustBindingConfig {
            struct_attrs: &["napi"],
            field_attrs: &[],
            struct_derives: &["Clone"],
            method_block_attr: Some("napi"),
            constructor_attr: "#[napi(constructor)]",
            static_attr: None,
            function_attr: "#[napi]",
            enum_attrs: &["napi(string_enum)"],
            enum_derives: &["Clone"],
            needs_signature: false,
            signature_prefix: "",
            signature_suffix: "",
            core_import,
            async_pattern: AsyncPattern::NapiNativeAsync,
            has_serde,
            type_name_prefix: prefix,
            option_duration_on_defaults: true,
            opaque_type_names: &[],
            skip_impl_constructor: false,
            cast_uints_to_i32: false,
            cast_large_ints_to_f64: false,
            named_non_opaque_params_by_ref: false,
            lossy_skip_types: &[],
            serializable_opaque_type_names: &[],
            never_skip_cfg_field_names: &[],
            emit_delegating_default_impl: false,
            skip_methods_when_not_delegatable: false,
            source_crate_remaps: &[],
            emit_delegating_default_for_types: None,
            delegate_deserialize_to_core_for_types: None,
            error_converters: None,
            type_paths: None,
            bytes_type_override: None,
            pyref_named_params: false,
            pyref_param_type_names: None,
        }
    }
}

impl Backend for NapiBackend {
    fn name(&self) -> &str {
        "napi"
    }

    fn language(&self) -> Language {
        Language::Node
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
        crate::codegen::config_gen::validate_rust_default_functions(api)?;
        // Collapse same-named cfg-variant functions into one canonical entry. The napi `#[napi]`
        // wrapper delegates to the core crate (which resolves the cfg) and emits no `#[cfg]` gate,
        // so two same-named entries would otherwise produce duplicate `#[napi]` fn definitions.
        let deduped_api = crate::backends::ir_order::with_sorted_items(api)
            .with_deduped_functions()
            .with_private_accessor_fields();
        let locked_api = service_api::lock_service_owners(&deduped_api, config);
        let api = &locked_api;
        let active_trait_bridges: Vec<_> = config.trait_bridges_for(Language::Node).cloned().collect();
        // DTOs whose fields carry a JS-backed bridge handle (`Object`, a visitor callback) are
        // tied to the JS thread; their values cannot move into a libuv task.
        let function_js_names: AHashSet<String> = api
            .functions
            .iter()
            .map(|func| crate::codegen::naming::to_node_name(&func.name))
            .collect();
        let env_bound_types: AHashSet<String> = api
            .types
            .iter()
            .filter(|typ| {
                typ.fields.iter().any(|field| {
                    crate::codegen::generators::trait_bridge::is_bridge_handle_type_ref(
                        &field.ty,
                        &active_trait_bridges,
                    )
                })
            })
            .map(|typ| typ.name.clone())
            .collect();
        let visitor_accessors =
            crate::backends::napi::trait_bridge::visitor_accessors(config, api, &active_trait_bridges)?;

        let prefix = config.node_type_prefix();
        let trait_type_names: AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_trait)
            .map(|t| t.name.clone())
            .collect();
        let capsule_type_names_for_mapper: AHashSet<String> = config
            .node
            .as_ref()
            .map(|c| c.capsule_types.keys().cloned().collect())
            .unwrap_or_default();
        let mapper =
            NapiMapper::with_traits_and_capsules(prefix.clone(), trait_type_names, capsule_type_names_for_mapper);
        let core_import = config.core_import_name();
        // This binding's own configured feature set (already expanded through the core crate's
        // `[features]` graph), used to decide whether a FOREIGN-owned cfg-gated enum variant is
        // provably unreachable for this binding -- see `codegen::conversions::enum_variant_declaration`.
        let enabled_features = crate::codegen::cfg::enabled_features_for_language(config, Language::Node);
        let configured_features_set: std::collections::HashSet<&str> =
            enabled_features.iter().map(String::as_str).collect();

        let output_dir = resolve_output_dir(config.output_paths.get("node"), &config.name, "crates/{name}-node/src/");
        let has_serde = crate::core::config::detect_serde_available(&output_dir);
        let type_paths = crate::codegen::generators::type_paths::build_type_path_lookup(api);
        let mut cfg = Self::binding_config(&core_import, &prefix, has_serde);
        cfg.type_paths = Some(&type_paths);
        let never_skip_cfg_field_names: Vec<String> = active_trait_bridges
            .iter()
            .filter_map(|b| {
                if b.bind_via == crate::core::config::BridgeBinding::OptionsField {
                    b.resolved_options_field().map(|s| s.to_string())
                } else {
                    None
                }
            })
            .collect();
        cfg.never_skip_cfg_field_names = &never_skip_cfg_field_names;

        let mut builder = RustFileBuilder::new().with_generated_header();
        builder.add_inner_attribute("allow(dead_code, unused_imports, unused_variables)");
        builder.add_inner_attribute("allow(unsafe_code)");
        builder.add_inner_attribute("allow(missing_docs)");
        builder.add_inner_attribute("allow(clippy::too_many_arguments, clippy::let_unit_value, clippy::needless_borrow, clippy::map_identity, clippy::just_underscores_and_digits, clippy::unnecessary_cast, clippy::unused_unit, clippy::unwrap_or_default, clippy::derivable_impls, clippy::redundant_field_names, clippy::needless_borrows_for_generic_args, clippy::unnecessary_fallible_conversions, clippy::arc_with_non_send_sync, clippy::collapsible_if, clippy::clone_on_copy, clippy::should_implement_trait, clippy::let_and_return)");
        builder.add_inner_attribute(
            "allow(clippy::cast_possible_wrap, clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::default_trait_access, clippy::useless_conversion, clippy::unsafe_derive_deserialize, clippy::must_use_candidate, clippy::return_self_not_must_use, clippy::use_self, clippy::missing_const_for_fn, clippy::missing_errors_doc, clippy::needless_pass_by_value, clippy::doc_markdown, clippy::derive_partial_eq_without_eq, clippy::uninlined_format_args, clippy::redundant_clone, clippy::implicit_clone, clippy::redundant_closure_for_method_calls, clippy::wildcard_imports, clippy::option_if_let_else, clippy::too_many_lines)",
        );
        if let Some(extra_attr) = crate::codegen::shared::format_extra_clippy_allows(
            &config.extra_clippy_allows,
            builder.inner_attributes_text(),
        ) {
            builder.add_inner_attribute(&extra_attr);
        }
        for attribute in crate::codegen::shared::format_crate_attributes(&config.crate_attributes) {
            builder.add_inner_attribute(&attribute);
        }
        builder.add_import("napi::*");
        builder.add_import("napi_derive::napi");

        builder.add_import("serde_json");

        for trait_path in generators::collect_trait_imports(api) {
            builder.add_import(&trait_path);
        }

        if support::needs_map_import(api) {
            builder.add_import("std::collections::HashMap");
        }

        let has_async =
            api.functions.iter().any(|f| f.is_async) || api.types.iter().any(|t| t.methods.iter().any(|m| m.is_async));

        if has_async || !config.adapters.is_empty() || !api.services.is_empty() {
            builder.add_item(&functions::gen_async_runtime_init());
        }
        // Shared by every generated `*Async` entry point; dead only when none is eligible.
        builder.add_item(&async_variants::gen_task_runtime());

        // Extract capsule_types from NodeConfig. Types listed here skip #[napi] opaque-class
        let capsule_types: HashMap<String, NodeCapsuleTypeConfig> = config
            .node
            .as_ref()
            .map(|c| c.capsule_types.clone())
            .unwrap_or_default();

        if !capsule_types.is_empty() {
            builder.add_import("napi::bindgen_prelude::JsObjectValue");
            let constants = capsule::gen_type_tag_constants(&capsule_types);
            if !constants.is_empty() {
                builder.add_item(&constants);
            }
        }

        let opaque_types = config_opaque::collect_opaque_types(api, config, &capsule_types);
        // Same convertible set that gates `gen_from_core_to_binding_cfg` below (see
        // `core_to_binding` further down) -- reusing it here guarantees the `From<core::Type>`
        // a delegating `Deserialize` needs is always emitted for any type this set names. ~keep
        let core_to_binding_for_deserialize = crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
        let mutex_types: AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_opaque && generators::type_needs_mutex(t))
            .map(|t| t.name.clone())
            .collect();
        if !mutex_types.is_empty() {
            builder.add_item(&crate::codegen::handle_locks::each_lock_helpers());
        }
        let has_traits = api.types.iter().any(|t| t.is_trait);
        if !opaque_types.is_empty() || has_traits {
            builder.add_import("std::sync::Arc");
        }
        if !mutex_types.is_empty() {
            builder.add_import("std::sync::Mutex");
        }

        let mut exclude_types: ahash::AHashSet<String> = config
            .node
            .as_ref()
            .map(|c| c.exclude_types.iter().cloned().collect())
            .unwrap_or_default();
        config_opaque::exclude_capsule_opaque_types(&mut exclude_types, config, &capsule_types);

        let mut adapter_bodies = crate::adapters::build_adapter_bodies(config, Language::Node)?;
        let async_held =
            locked_handles::add_mutex_support(&mut builder, &mut adapter_bodies, api, config, &mutex_types)?;

        let streaming_item_types: ahash::AHashMap<String, String> = config
            .adapters
            .iter()
            .filter(|a| matches!(a.pattern, crate::core::config::AdapterPattern::Streaming))
            .filter_map(|a| {
                let owner = a.owner_type.as_deref()?;
                let item = a.item_type.as_deref()?;
                Some((format!("{owner}.{}", a.name), item.to_string()))
            })
            .collect();

        builder.add_item(support::js_bytes_def());
        builder.add_item(support::js_float32_array_serde_def());

        if crate::backends::napi::wide_ints::needs_integer_support(api) {
            builder.add_item(&crate::backends::napi::wide_ints::integer_support_def(config));
        }

        if has_traits {
            builder.add_item(support::js_visitor_ref_def());
        }

        let has_plugin_bridges = crate::backends::napi::trait_bridge::has_non_visitor_trait_bridges(config, api);
        if has_plugin_bridges {
            builder.add_item(support::trait_bridge_runtime_def());
            builder.add_item(&crate::codegen::worker_offload::helper_source());
        }

        for adapter in &config.adapters {
            match adapter.pattern {
                crate::core::config::AdapterPattern::Streaming => {
                    let key = crate::adapters::stream_struct_key(adapter);
                    if let Some(struct_code) = adapter_bodies.get(&key) {
                        builder.add_item(struct_code);
                    }
                }
                crate::core::config::AdapterPattern::CallbackBridge => {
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

        let containers = containers::ContainerContext::new(api, &core_import);
        for typ in api
            .types
            .iter()
            .filter(|typ| !typ.is_trait && !exclude_types.contains(&typ.name))
        {
            // Capsule types bypass #[napi] class emission entirely — they are exposed
            if capsule_types.contains_key(&typ.name) {
                continue;
            }
            if typ.is_opaque {
                // gen_opaque_struct_prefixed emits `#[napi]` from cfg.struct_attrs.
                // Replace with `#[napi(js_name = "Foo")]` so NAPI-RS exports the
                let opaque_struct_code = {
                    let raw = crate::codegen::generators::gen_opaque_struct_prefixed(typ, &cfg, &prefix);
                    let struct_name = format!("{prefix}{}", typ.name);
                    let body = raw.replace(
                        &format!("#[napi]pub struct {struct_name}"),
                        &format!("#[napi(js_name = \"{}\")]pub struct {struct_name}", typ.name),
                    );
                    let mut out = String::new();
                    let sanitized_doc = crate::codegen::doc_emission::sanitize_rust_idioms(
                        &typ.doc,
                        crate::codegen::doc_emission::DocTarget::TsDoc,
                    );
                    crate::codegen::doc_emission::emit_rustdoc(&mut out, &sanitized_doc, "");
                    out.push_str(&body);
                    out
                };
                builder.add_item(&opaque_struct_code);
                let capsule_type_names: AHashSet<String> = capsule_types.keys().cloned().collect();
                let mut unserved = typ.clone();
                let served = service_api::service_method_names(api, &typ.name);
                unserved.methods.retain(|method| !served.contains(method.name.as_str()));
                builder.add_item(&types::gen_opaque_struct_methods(
                    &unserved,
                    &mapper,
                    &cfg,
                    &opaque_types,
                    &prefix,
                    &adapter_bodies,
                    &streaming_item_types,
                    &capsule_type_names,
                    (&mutex_types, &async_held),
                    &capsule_types,
                    &env_bound_types,
                    Some(&containers),
                ));
                // Client constructor — emit a #[napi(constructor)] impl
                if let Some(ctor) = config.client_constructors.get(&typ.name) {
                    let struct_name = format!("{prefix}{}", typ.name);
                    let ctor_body = crate::codegen::generators::gen_opaque_constructor(
                        ctor,
                        &typ.name,
                        &core_import,
                        "#[napi(constructor)]",
                    );
                    let ctor_impl = format!("#[napi]\nimpl {struct_name} {{\n{}}}", ctor_body);
                    builder.add_item(&ctor_impl);
                }
                // Constructors for opaque types: emit #[napi(constructor)] for default-constructors
                // `new` into a `#[napi(constructor)]` so napi-rs exposes it as `new Class()`.
                // a duplicate-`fn new` conflict with the static `#[napi]` method already emitted
                else if !config.client_constructors.contains_key(&typ.name) {
                    if typ.is_variant_wrapper {
                        if let Some(ctor) =
                            napi_variant_wrapper_constructor(typ, &mapper, &core_import, &prefix, Some(&containers))
                        {
                            builder.add_item(&ctor);
                        }
                    } else if typ.has_default
                        && let Some(ctor) = napi_default_constructor(typ, &mapper, &core_import, &prefix)
                    {
                        builder.add_item(&ctor);
                    }
                }
                if typ.has_default
                    && typ
                        .methods
                        .iter()
                        .any(|m| m.name == "new" && m.receiver.is_none() && m.params.is_empty())
                {
                    let struct_name = format!("{prefix}{}", typ.name);
                    let default_impl = format!(
                        "impl Default for {struct_name} {{\n    fn default() -> Self {{\n        Self::new()\n    }}\n}}\n"
                    );
                    builder.add_item(&default_impl);
                }
            } else {
                // Non-opaque structs use #[napi(object)] — plain JS objects without methods.
                // napi(object) structs cannot have #[napi] impl blocks.
                let binding_type = containers.binding_type(typ);
                builder.add_item(&types::gen_struct(
                    &binding_type,
                    &mapper,
                    &prefix,
                    has_serde,
                    &opaque_types,
                    &never_skip_cfg_field_names,
                    &api.enums,
                    &core_import,
                    &core_to_binding_for_deserialize,
                    Some(&configured_features_set),
                    &api.types,
                ));
                // Emit impl methods as standalone #[napi] free functions.
                // #[napi(object)] structs cannot have impl blocks, so each method becomes a
                let dto_fns = types::gen_dto_method_fns(typ, &mapper, &cfg, &opaque_types, &prefix, &mutex_types, api);
                if !dto_fns.is_empty() {
                    builder.add_item(&dto_fns);
                }
            }
        }
        config_opaque::emit_wrappers(&mut builder, api, config, &capsule_types, &prefix);

        let struct_names: ahash::AHashSet<String> = api.types.iter().map(|t| t.name.clone()).collect();

        let default_types: ahash::AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.has_default)
            .map(|t| t.name.clone())
            .collect();

        let binding_types: Vec<_> = api.types.iter().map(|typ| containers.binding_type(typ)).collect();
        for enum_def in &api.enums {
            let binding_enum = containers.binding_enum(enum_def);
            builder.add_item(&enums::gen_enum(
                &binding_enum,
                &prefix,
                has_serde,
                &core_import,
                Some(&configured_features_set),
                &binding_types,
            ));
        }

        let exclude_functions: ahash::AHashSet<String> = config
            .node
            .as_ref()
            .map(|c| c.exclude_functions.iter().cloned().collect())
            .unwrap_or_default();
        crate::codegen::handle_locks::reject_unsupported_mut_handles(
            api.functions.iter().filter(|f| !exclude_functions.contains(&f.name)),
            api.types.iter().filter(|t| !t.binding_excluded),
            &opaque_types,
            &mutex_types,
            false,
        )?;

        for func in &api.functions {
            if exclude_functions.contains(&func.name) {
                continue;
            }
            if config.trait_bridge_manages_function(&func.name) {
                continue;
            }
            crate::codegen::mut_writeback::reject_unsupported_writeback(
                &func.name,
                &func.params,
                &func.return_type,
                &opaque_types,
            )?;
            let bridge_param = crate::backends::napi::trait_bridge::find_bridge_param(func, &active_trait_bridges);
            let options_field_bridge = crate::backends::napi::trait_bridge::find_options_field_binding(func, &active_trait_bridges)
                // into the binding struct. If the core field is `#[cfg(...)]`-gated, the
                .filter(|(_, bridge_cfg)| {
                    let Some(field_name) = bridge_cfg.resolved_options_field() else { return false; };
                    let Some(options_type) = bridge_cfg.options_type.as_deref() else { return false; };
                    api.types
                        .iter()
                        .filter(|t| t.name == options_type)
                        .flat_map(|t| t.fields.iter())
                        .any(|f| f.name == field_name && (f.cfg.is_none() || never_skip_cfg_field_names.iter().any(|n| n == field_name)))
                });
            if func.sanitized && bridge_param.is_none() && options_field_bridge.is_none() {
                continue;
            }
            if let Some((param_idx, bridge_cfg)) = options_field_bridge {
                let item = crate::backends::napi::trait_bridge::gen_options_field_bridge_function(
                    api,
                    func,
                    param_idx,
                    bridge_cfg,
                    &mapper,
                    &cfg,
                    &opaque_types,
                    &core_import,
                );
                let item = crate::codegen::handle_locks::lock_bridge_function(
                    item,
                    &crate::codegen::handle_locks::core_function_path(func, &core_import),
                    func,
                    param_idx,
                    &mutex_types,
                    &Default::default(),
                )?;
                let item = support::prepend_cfg(func.cfg.as_deref(), item);
                builder.add_item(&item);
            } else if let Some((param_idx, bridge_cfg)) = bridge_param {
                let item = crate::backends::napi::trait_bridge::gen_bridge_function(
                    api,
                    func,
                    param_idx,
                    bridge_cfg,
                    &mapper,
                    &cfg,
                    &Default::default(),
                    &opaque_types,
                    &core_import,
                );
                let item = crate::codegen::handle_locks::lock_bridge_function(
                    item,
                    &crate::codegen::handle_locks::core_function_path(func, &core_import),
                    func,
                    param_idx,
                    &mutex_types,
                    &Default::default(),
                )?;
                let item = support::prepend_cfg(func.cfg.as_deref(), item);
                builder.add_item(&item);
            } else if !capsule_types.is_empty() && capsule::function_involves_capsule(func, &capsule_types) {
                let item = capsule::gen_capsule_function(func, &capsule_types, &core_import);
                let item = support::prepend_cfg(func.cfg.as_deref(), item);
                builder.add_item(&item);
            } else {
                let item = functions::gen_function(
                    func,
                    &mapper,
                    &cfg,
                    &opaque_types,
                    &default_types,
                    &prefix,
                    &capsule_types,
                    (&mutex_types, &async_held),
                    &env_bound_types,
                    &function_js_names,
                    Some(&containers),
                );
                let item = support::prepend_cfg(func.cfg.as_deref(), item);
                builder.add_item(&item);
            }
        }

        for adapter in &config.adapters {
            builder.add_item(&functions::gen_adapter_wrapper(
                adapter,
                &core_import,
                &api.types,
                &api.enums,
                Some(&containers),
            )?);
        }

        // `#[napi]` entrypoints (e.g. `app_run`) are compiled and exported.
        if !api.services.is_empty() {
            builder.add_item("pub mod service;");
        }

        if !config.components.is_empty() {
            builder.add_item(&components::generate(config));
        }

        for bridge_cfg in &active_trait_bridges {
            if let Some(trait_type) = crate::backends::napi::trait_bridge::active_bridge_trait(bridge_cfg, api) {
                let bridge = crate::backends::napi::trait_bridge::gen_trait_bridge_with_accessor(
                    trait_type,
                    bridge_cfg,
                    &core_import,
                    &config.error_type_name(),
                    &config.trait_bridge_error_constructor_expr(&bridge_cfg.trait_name, Some(Language::Node)),
                    api,
                    bridge_cfg
                        .context_type
                        .as_deref()
                        .and_then(|context| visitor_accessors.get(context)),
                )?;
                for imp in &bridge.imports {
                    builder.add_import(imp);
                }
                builder.add_item(&bridge.code);
            }
        }

        let binding_to_core = crate::codegen::conversions::convertible_types(api);
        let core_to_binding = crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
        let mut input_types = crate::codegen::conversions::input_type_names(api);
        // `input_type_names` walks `!typ.is_trait` types' own methods, so a type that appears
        // ONLY as a trait-bridge method's return type is never discovered as needing a
        // `From<Js{T}> for core::T` impl -- the trait bridge's own decode path
        // (`NapiBridgeGenerator::plan_return_decode`'s `Named`/`Optional`/`VecNamed` cases)
        // needs exactly that impl to exist. Seed those return types in here rather than
        // widening the shared cross-backend `input_type_names` (every other backend's trait
        // bridge return path goes through a JSON/FFI boundary uniformly and has no equivalent
        // need).
        for bridge_cfg in &active_trait_bridges {
            let Some(trait_type) = crate::backends::napi::trait_bridge::active_bridge_trait(bridge_cfg, api) else {
                continue;
            };
            // A visitor bridge's methods have no `ReturnDecode`/`Js{T}` decode path at all (see
            // `is_visitor_bridge`'s doc) -- seeding its return types here would ask for a
            // `From<Js{T}> for core::T` impl (or, for an enum return, an unwanted extra
            // binding_to_core enum conversion) that nothing generates or needs.
            if crate::backends::napi::trait_bridge::is_visitor_bridge(trait_type, bridge_cfg) {
                continue;
            }
            for method in bridge_cfg.resolve_methods(api) {
                collect_named_leaf_types(&method.return_type, &mut input_types);
            }
        }
        // NOTE: NAPI does NOT populate `trait_bridge_arc_wrapper_field_names`. Unlike
        let napi_conv_config = crate::codegen::conversions::ConversionConfig {
            type_name_prefix: &prefix,
            cast_large_ints_to_i64: true,
            cast_f32_to_f64: true,
            vec_f32_as_float32_array: true,
            // `JsBytes` owns its `Vec<u8>` and converts into one by move, so a binding-to-core
            // conversion must not copy the payload a second time with `to_vec()`. ~keep
            bytes_fields_are_owned_vec: true,
            optionalize_defaults: true,
            optionalize_serde_defaults: true,
            serde_default_enums: &api.enums,
            option_duration_on_defaults: true,
            include_cfg_metadata: true,
            opaque_types: Some(&opaque_types),
            json_as_value: true,
            never_skip_cfg_field_names: &never_skip_cfg_field_names,
            configured_features: Some(enabled_features.as_slice()),
            // NAPI's own enum declaration (`enums::gen_enum`, below) threads `configured_features`
            // into `enum_variant_declaration` and genuinely drops a foreign cfg-gated variant it
            // proves unreachable -- the only backend that does. See
            // `ConversionConfig::declaration_drops_unreachable_foreign_variants`'s doc comment. ~keep
            declaration_drops_unreachable_foreign_variants: true,
            ..Default::default()
        };
        // Enum variant fields still declare `Vec<f64>` (their declarations and bespoke tagged
        // conversions are untouched), so their shared conversions must not promote `Vec<f32>` to
        // the struct-field `Float32Array` representation. ~keep
        let napi_enum_conv_config = crate::codegen::conversions::ConversionConfig {
            vec_f32_as_float32_array: false,
            ..napi_conv_config.clone()
        };
        for typ in api
            .types
            .iter()
            .filter(|typ| !typ.is_trait)
            .filter(|typ| !typ.name.ends_with("Builder") && !typ.name.ends_with("Update"))
        {
            if input_types.contains(&typ.name)
                && crate::codegen::conversions::can_generate_conversion(typ, &binding_to_core)
            {
                builder.add_item(&containers.gen_from_binding_to_core(typ, &core_import, &napi_conv_config));
            }
            if crate::codegen::conversions::can_generate_conversion(typ, &core_to_binding) {
                builder.add_item(&containers.gen_from_core_to_binding(
                    typ,
                    &core_import,
                    &opaque_types,
                    &napi_conv_config,
                ));
            }
        }
        let mut emitted_enum_binding_to_core: AHashSet<String> = AHashSet::new();
        // ~keep A fully flattened internally tagged enum crosses the boundary as raw serde JSON,
        // which would hand JavaScript snake_case field names -- the one shape in this binding with
        // no napi struct left to carry `js_name` renames. These wire types re-case it (and only
        // it) on the way through, so the passthrough still presents the host idiom.
        let mut wire_types = crate::codegen::json_wire_types::JsonWireTypes::new(api, &prefix);
        for e in &api.enums {
            // Asks `enums::is_tagged_data_enum`/`is_untagged_data_enum`/
            // `is_variant_untagged_string_enum` -- the same authority `enums::gen_enum` routes
            // through -- so the binding<->core conversion always matches whichever shape the
            // compiled `#[napi]` type actually is. The container-level and variant-level untagged
            // predicates share one conversion branch: both route `gen_enum` to the same
            // `serde_json::Value` wrapper struct, and the `serde_json::to_value`/`from_value`
            // conversion below is generic over the payload shape either one produces. ~keep
            let is_tagged_data_enum = enums::is_tagged_data_enum(e, &api.types);
            let is_json_passthrough_data_enum = enums::is_json_passthrough_data_enum(e, &api.types);
            if is_tagged_data_enum {
                builder.add_item(&methods::gen_tagged_enum_binding_to_core(
                    e,
                    &core_import,
                    &prefix,
                    &struct_names,
                    &api.types,
                    Some(&containers),
                    &crate::codegen::conversions::unit_enum_stand_ins(&api.enums, &core_import),
                ));
                builder.add_item(&methods::gen_tagged_enum_core_to_binding(
                    e,
                    &core_import,
                    &prefix,
                    &struct_names,
                    Some(enabled_features.as_slice()),
                    (&api.types, Some(&containers)),
                ));
            } else if is_json_passthrough_data_enum {
                let binding_name = format!("{prefix}{}", e.name);
                let core_path = crate::codegen::conversions::core_enum_path_remapped(
                    e,
                    &core_import,
                    napi_conv_config.source_crate_remaps,
                );
                // ~keep Only the fully-flattened internally tagged shape is re-cased. An
                // untagged passthrough enum has no discriminant to rename and its payload is a
                // bare value rather than a named field set, so it keeps serde's own output.
                if enums::is_fully_flattened_internal_enum(e, &api.types) {
                    wire_types.register_enum(e);
                    let to_core = wire_types.js_value_to_core_result_expr(e, "val.0", &core_path);
                    let to_js = wire_types.core_to_js_value_expr(e, "val");
                    builder.add_item(&inputs::serde_try_from_impl(&binding_name, &core_path, &to_core));
                    builder.add_item(&format!(
                        "impl From<{core_path}> for {binding_name} {{\n    \
                             fn from(val: {core_path}) -> Self {{\n        \
                                 Self({to_js})\n    \
                             }}\n\
                         }}\n"
                    ));
                } else {
                    builder.add_item(&inputs::serde_try_from_impl(
                        &binding_name,
                        &core_path,
                        "serde_json::from_value(val.0)",
                    ));
                    builder.add_item(&format!(
                        "impl From<{core_path}> for {binding_name} {{\n    \
                             fn from(val: {core_path}) -> Self {{\n        \
                                 Self(serde_json::to_value(val).expect(\"serializing {core_path} to JSON failed\"))\n    \
                             }}\n\
                         }}\n"
                    ));
                }
            } else {
                if input_types.contains(&e.name) && crate::codegen::conversions::can_generate_enum_conversion(e) {
                    builder.add_item(&crate::codegen::conversions::gen_enum_from_binding_to_core_cfg(
                        e,
                        &core_import,
                        &napi_enum_conv_config,
                    ));
                    emitted_enum_binding_to_core.insert(e.name.clone());
                }
                if crate::codegen::conversions::can_generate_enum_conversion_from_core(e) {
                    builder.add_item(&crate::codegen::conversions::gen_enum_from_core_to_binding_cfg(
                        e,
                        &core_import,
                        &napi_enum_conv_config,
                    ));
                }
            }
        }
        // ~keep Emitted after the loop so every registered enum's reachable types are present,
        // and in the emitter's own deterministic (sorted) order rather than enum-iteration order.
        for declaration in wire_types.declarations() {
            builder.add_item(&format!("{declaration}\n"));
        }

        let mut emitted_binding_to_core: AHashSet<String> = api
            .types
            .iter()
            .filter(|typ| !typ.is_trait && input_types.contains(&typ.name))
            .filter(|typ| !typ.name.ends_with("Builder") && !typ.name.ends_with("Update"))
            .filter(|typ| crate::codegen::conversions::can_generate_conversion(typ, &binding_to_core))
            .map(|typ| typ.name.clone())
            .collect();
        for enum_def in api.enums.iter() {
            // Asks `enums::is_tagged_data_enum` -- the same authority `enums::gen_enum` routes
            // through. (~keep)
            if !enums::is_tagged_data_enum(enum_def, &api.types) {
                continue;
            }
            for variant in &enum_def.variants {
                for field in &variant.fields {
                    if let TypeRef::Named(type_name) = &field.ty
                        && let Some(typ) = api.types.iter().find(|t| &t.name == type_name)
                    {
                        if emitted_binding_to_core.contains(&typ.name) {
                            continue;
                        }
                        if crate::codegen::conversions::can_generate_conversion(typ, &binding_to_core) {
                            builder.add_item(&containers.gen_from_binding_to_core(
                                typ,
                                &core_import,
                                &napi_conv_config,
                            ));
                            emitted_binding_to_core.insert(typ.name.clone());
                        }
                    }
                }
            }
        }

        for typ in api
            .types
            .iter()
            .filter(|t| !t.is_trait)
            .filter(|t| !t.name.ends_with("Builder") && !t.name.ends_with("Update"))
        {
            if !emitted_binding_to_core.contains(&typ.name)
                && crate::codegen::conversions::can_generate_conversion(typ, &binding_to_core)
            {
                builder.add_item(&containers.gen_from_binding_to_core(typ, &core_import, &napi_conv_config));
                emitted_binding_to_core.insert(typ.name.clone());
            }
        }

        for typ in api
            .types
            .iter()
            .filter(|t| !t.is_trait && emitted_binding_to_core.contains(&t.name))
        {
            for field in &typ.fields {
                fn collect_enum_names(ty: &TypeRef, enums: &mut AHashSet<String>) {
                    match ty {
                        TypeRef::Named(name) => {
                            enums.insert(name.clone());
                        }
                        TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect_enum_names(inner, enums),
                        TypeRef::Map(_k, v) => collect_enum_names(v, enums),
                        _ => {}
                    }
                }
                let mut field_enums = AHashSet::new();
                collect_enum_names(&field.ty, &mut field_enums);
                for enum_name in field_enums {
                    if let Some(enum_def) = api.enums.iter().find(|e| e.name == enum_name) {
                        // Asks `enums::is_tagged_data_enum`/`enums::is_json_passthrough_data_enum`
                        // -- the same authority `enums::gen_enum` routes through. (~keep)
                        if enums::is_tagged_data_enum(enum_def, &api.types)
                            || enums::is_json_passthrough_data_enum(enum_def, &api.types)
                        {
                            continue;
                        }
                        if !emitted_enum_binding_to_core.contains(&enum_def.name)
                            && crate::codegen::conversions::can_generate_enum_conversion(enum_def)
                        {
                            builder.add_item(&crate::codegen::conversions::gen_enum_from_binding_to_core_cfg(
                                enum_def,
                                &core_import,
                                &napi_conv_config,
                            ));
                            emitted_enum_binding_to_core.insert(enum_def.name.clone());
                        }
                    }
                }
            }
        }

        support::add_error_bindings(&mut builder, api, &core_import, config, has_plugin_bridges);

        let mut content = builder.build();

        for bridge in &active_trait_bridges {
            if bridge.bind_via != crate::core::config::BridgeBinding::OptionsField {
                continue;
            }
            if let Some(field_name) = bridge.resolved_options_field() {
                // cfg-gated fields in the binding (decorated with `#[cfg(...)]`) when their
                let Some(options_type) = bridge.options_type.as_deref() else {
                    continue;
                };
                let field_in_binding = api
                    .types
                    .iter()
                    .filter(|t| t.name == options_type)
                    .flat_map(|t| t.fields.iter())
                    .any(|f| {
                        f.name == field_name
                            && (f.cfg.is_none() || never_skip_cfg_field_names.iter().any(|n| n == field_name))
                    });
                if !field_in_binding {
                    continue;
                }

                let prefix = config.node_type_prefix();
                let js_type_name = format!("{prefix}{options_type}");
                let impl_marker = format!("impl From<{js_type_name}> for {core_import}");

                if let Some(impl_start) = content.find(&impl_marker) {
                    let from_impl_start = impl_start;
                    let impl_body = &content[from_impl_start..];

                    let mut brace_depth = 0;
                    let mut impl_end = 0;
                    let mut found_fn_from = false;
                    for (i, ch) in impl_body.char_indices() {
                        if ch == '{' {
                            brace_depth += 1;
                            if impl_body[..i].contains("fn from") {
                                found_fn_from = true;
                            }
                        } else if ch == '}' {
                            brace_depth -= 1;
                            if brace_depth == 0 && found_fn_from {
                                impl_end = i;
                                break;
                            }
                        }
                    }

                    if impl_end > 0 {
                        let impl_block = &impl_body[..impl_end];
                        let pattern = format!("__result.{field_name} = Default::default();");

                        if let Some(rel_pos) = impl_block.find(&pattern) {
                            let pos = from_impl_start + rel_pos;
                            let before = &content[..pos];
                            let after = &content[pos + pattern.len()..];

                            let handle_path =
                                crate::codegen::generators::trait_bridge::bridge_handle_path(api, bridge, &core_import);
                            let struct_name =
                                crate::codegen::generators::trait_bridge::bridge_wrapper_name("Js", bridge);
                            let replacement = format!(
                                "__result.{field_name} = val.{field_name}.and_then(|obj| {{\n            \
                                    {struct_name}::new(obj).ok().map(|bridge| {{\n                \
                                        std::sync::Arc::new(std::sync::Mutex::new(bridge)) as {handle_path}\n            \
                                    }})\n        \
                                }});"
                            );

                            content = format!("{}{}{}", before, replacement, after);
                        }
                    }
                }
            }
        }

        crate::backends::napi::exact_checks::append_impls(&mut content, api, &active_trait_bridges)?;
        // The service module's run functions are `async` whether or not the entry point is. ~keep
        let serves_async = api.services.iter().any(|service| !service.entrypoints.is_empty());
        cancellation::append_exports(&mut content, &config.adapters, &config.node_type_prefix(), serves_async)?;
        static_members::make_configurable(&mut content)?;
        let output_dir = resolve_output_dir(config.output_paths.get("node"), &config.name, "crates/{name}-node/src/");
        Ok(vec![GeneratedFile {
            path: PathBuf::from(&output_dir).join("lib.rs"),
            content,
            generated_header: false,
        }])
    }

    fn generate_type_stubs(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        type_stubs::generate(
            &crate::backends::ir_order::with_sorted_items(api).with_private_accessor_fields(),
            config,
        )
    }

    fn generate_service_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        service_api::generate(&crate::backends::ir_order::with_sorted_items(api), config)
    }

    /// The JS names of the registration functions.
    ///
    /// `unregistration_fn.jinja` and `clear_fn.jinja` stamp an explicit
    /// `#[napi(js_name = to_camel_case(...))]`; `registration_fn.jinja` does not, because the
    /// Rust item already carries the configured name and napi-rs applies the same snake-to-camel
    /// conversion itself. Routing all three through `to_camel_case` therefore reports what the
    /// module actually exports in every case. ~keep
    ///
    /// `active_bridge_trait` is the same gate `generate_bindings` applies before calling
    /// `gen_trait_bridge`, so an `exclude_languages`-suppressed bridge is absent from both. ~keep
    fn trait_bridge_registration_surface(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> Vec<TraitBridgeRegistrationSurface> {
        use crate::codegen::generators::trait_bridge::to_camel_case;
        config
            .trait_bridges_for(Language::Node)
            .filter_map(|bridge| {
                let trait_def = crate::backends::napi::trait_bridge::active_bridge_trait(bridge, api)?;
                // A visitor bridge takes `gen_visitor_bridge`, which emits no registry API. ~keep
                let is_visitor_bridge = bridge.type_alias.is_some()
                    && bridge.register_fn.is_none()
                    && bridge.super_trait.is_none()
                    && trait_def.methods.iter().all(|method| method.has_default_impl);
                if is_visitor_bridge {
                    return None;
                }
                let surface = TraitBridgeRegistrationSurface {
                    trait_name: trait_def.name.clone(),
                    register_symbol: bridge
                        .register_fn
                        .as_deref()
                        .filter(|_| bridge.registry_getter.is_some())
                        .map(to_camel_case),
                    unregister_symbol: bridge.unregister_fn.as_deref().map(to_camel_case),
                    clear_symbol: bridge.clear_fn.as_deref().map(to_camel_case),
                };
                let emits_nothing = surface.register_symbol.is_none()
                    && surface.unregister_symbol.is_none()
                    && surface.clear_symbol.is_none();
                (!emits_nothing).then_some(surface)
            })
            .collect()
    }

    fn build_config(&self) -> Option<BuildConfig> {
        Some(BuildConfig {
            tool: "napi",
            crate_suffix: "-node",
            build_dep: BuildDependency::None,
            post_build: vec![PostBuildStep::PatchFile {
                path: "index.d.ts",
                find: "export declare const enum",
                replace: "export declare enum",
            }],
        })
    }
}

/// Collect every `Named` leaf reachable from `ty` through `Optional`/`Vec`/`Map`, for seeding
/// `input_types` with a trait-bridge method's return type (see the `gen_bindings` fn above).
/// Deliberately local rather than reusing `type_discovery`'s private `collect_named_types`: this
/// caller only needs a shallow reachability seed, not that function's full transitive-closure
/// contract, and every other backend's trait-bridge return path has no equivalent need.
fn collect_named_leaf_types(ty: &crate::core::ir::TypeRef, out: &mut AHashSet<String>) {
    use crate::core::ir::TypeRef;
    match ty {
        TypeRef::Named(n) => {
            out.insert(n.clone());
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect_named_leaf_types(inner, out),
        TypeRef::Map(k, v) => {
            collect_named_leaf_types(k, out);
            collect_named_leaf_types(v, out);
        }
        _ => {}
    }
}
