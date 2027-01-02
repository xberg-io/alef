//! WASM (wasm-bindgen) backend: orchestration and `Backend` trait implementation.

pub(crate) mod adapters;
mod bytes_map;
mod cfg;
mod components;
pub mod enums;
pub mod errors;
mod exclusions;
pub mod functions;
pub mod methods;
mod numbered_keys;
pub mod service_api;
mod ts_union;
pub(crate) use exclusions::{EffectiveWasmSurface, effective_wasm_surface};
pub(crate) use ts_union::{docs_ts_type_for_untagged_enum, is_bigint_primitive};
pub mod types;

mod cargo;
mod conversions_entry;
mod cow;
mod helpers;
mod trait_bridge_docs;

use crate::backends::wasm::type_map::WasmMapper;
use crate::codegen::builder::RustFileBuilder;
use crate::codegen::{cfg::enabled_features_for_language, generators};
use crate::core::backend::{Backend, BuildConfig, BuildDependency, Capabilities, GeneratedFile, PostBuildStep};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, TypeRef};
use ahash::AHashSet;
use std::path::PathBuf;

use cargo::gen_cargo_toml_for_source;
use trait_bridge_docs::forward_trait_bridge_builder_fields;

#[cfg(test)]
pub(crate) use helpers::wasm_callability;
pub(crate) use helpers::{WasmCallability, wasm_callability_with_excluded_types};
use helpers::{
    fix_dropped_payload_enum_option_fields, function_signature_references_excluded_type, prepend_cfg,
    prepend_unknown_type_omission_marker, types_needing_self_delegation_reverse_impl, validate_transfer_copy_name,
    wasm_output_layout,
};
// Only `trait_bridge_tests` (via `super::function_is_exported`) calls this directly; production
// code reaches the same check through `function_is_callable`. ~keep
use cfg::{
    cfg_condition_enabled, collect_cfg_features, field_references_excluded_type, is_gated_behind_disabled_feature,
};
use enums::gen_enum;
use errors::{gen_error_converter, gen_error_dispatch, gen_error_methods};
use functions::gen_env_shims;
#[cfg(test)]
use helpers::function_is_exported;
use types::{gen_opaque_struct, gen_opaque_struct_methods, gen_struct, gen_struct_methods};

pub struct WasmBackend;

impl Backend for WasmBackend {
    fn name(&self) -> &str {
        "wasm"
    }

    fn language(&self) -> Language {
        Language::Wasm
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            supports_async: true,
            supports_classes: true,
            supports_enums: true,
            supports_option: true,
            supports_result: true,
            ..Capabilities::default()
        }
    }

    fn generate_bindings(&self, api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        crate::codegen::config_gen::validate_rust_default_functions(api)?;
        // Must run before dedup -- see `cfg::drop_cfg_disabled_functions`. ~keep
        let enabled_features = enabled_features_for_language(config, Language::Wasm);
        let sorted = crate::backends::ir_order::with_sorted_items(api).with_private_accessor_fields();
        let api = &cfg::drop_cfg_disabled_functions(sorted, &enabled_features).with_deduped_functions();

        let wasm_config = config.wasm.as_ref();
        let mut exclude_functions = wasm_config.map(|c| c.exclude_functions.clone()).unwrap_or_default();
        let text_field_enum_names: AHashSet<String> = config.untagged_union_text_types.iter().cloned().collect();
        let mut type_overrides = wasm_config.map(|c| c.type_overrides.clone()).unwrap_or_default();
        for name in &text_field_enum_names {
            type_overrides
                .entry(name.clone())
                .or_insert_with(|| "String".to_string());
        }
        // See `enums::register_untagged_data_enum_overrides` for why. ~keep
        let untagged_data_enum_names = enums::register_untagged_data_enum_overrides(api, &mut type_overrides);
        let env_shims = wasm_config.map(|c| c.env_shims.clone()).unwrap_or_default();
        let prefix = config.wasm_type_prefix();
        let effective_surface = effective_wasm_surface(api, config);
        let exclude_types = effective_surface.exclude_types;
        let unknown_type_omissions = effective_surface.unknown_type_omissions;
        let api = &effective_surface.api;
        crate::codegen::mut_writeback::reject::WASM.reject_dropped_writes(
            api,
            config,
            |name| exclude_functions.iter().any(|excluded| excluded.as_str() == name),
            |name| exclude_types.iter().any(|excluded| excluded.as_str() == name),
        )?;

        validate_transfer_copy_name(api, &exclude_types)?;

        for (struct_name, omissions) in &unknown_type_omissions {
            for (field_name, referenced_type) in omissions {
                tracing::warn!(
                    struct_name,
                    field_name,
                    referenced_type,
                    "wasm backend: field references a type with no generated wasm binding; omitting field"
                );
            }
        }

        for func in &api.functions {
            if is_gated_behind_disabled_feature(&func.cfg, &enabled_features) {
                exclude_functions.push(func.name.clone());
            }
        }

        // ~keep The e2e generator asks the same question through `FieldResolver::wasm_text_value_accessor`,
        // which reads the same `text_value_enum_names` and `text_value_companion` functions.
        let text_value_enum_names = crate::codegen::conversions::helpers::text_value_enum_names(
            &api.enums,
            &text_field_enum_names,
            &exclude_types,
        );
        let mapper = WasmMapper::new(type_overrides, prefix.clone())
            .with_text_value_enums(text_value_enum_names.clone())
            .with_enums(api.enums.clone())
            .with_class_types(helpers::class_type_names(api, &exclude_types))
            .with_options_constructors(wasm_config.is_some_and(|c| c.options_constructors));
        let core_import = config.core_import_for_language(Language::Wasm);
        // See `enums::gen_enum`'s doc comment: wasm-bindgen cannot express a per-variant cfg
        // guard, so its declaration is decided at generation time. ~keep
        let configured_features_set: std::collections::HashSet<&str> =
            enabled_features.iter().map(String::as_str).collect();

        let source_remap_pairs: Vec<(String, String)> = wasm_config
            .map(|c| c.source_crate_remaps.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|orig| (orig.replace('-', "_"), core_import.clone()))
            .collect();
        let source_remaps_borrowed: Vec<(&str, &str)> = source_remap_pairs
            .iter()
            .map(|(o, n)| (o.as_str(), n.as_str()))
            .collect();
        let wasm_type_paths = functions::wasm_type_path_map(api, &core_import, &source_remaps_borrowed);
        let dropped_crates: AHashSet<String> = wasm_config
            .map(|c| c.exclude_extra_dependencies.clone())
            .unwrap_or_default()
            .into_iter()
            .map(|name| name.replace('-', "_"))
            .filter(|underscored| {
                underscored != &core_import && !source_remap_pairs.iter().any(|(orig, _)| orig == underscored)
            })
            .collect();
        for func in &api.functions {
            let crate_seg = func.rust_path.split("::").next().unwrap_or("").replace('-', "_");
            if dropped_crates.contains(&crate_seg) && !exclude_functions.contains(&func.name) {
                exclude_functions.push(func.name.clone());
            }
        }
        let mut builder = RustFileBuilder::new().with_generated_header();
        builder.add_inner_attribute(
            "allow(dead_code, unused_imports, unused_variables, unreachable_patterns, missing_docs)",
        );
        builder.add_inner_attribute("allow(clippy::too_many_arguments, clippy::let_unit_value, clippy::needless_borrow, clippy::map_identity, clippy::just_underscores_and_digits, clippy::unused_unit, clippy::unnecessary_cast, clippy::unwrap_or_default, clippy::derivable_impls, clippy::redundant_field_names, clippy::needless_borrows_for_generic_args, clippy::unnecessary_fallible_conversions, clippy::useless_conversion, clippy::arc_with_non_send_sync, clippy::collapsible_if, clippy::clone_on_copy, clippy::should_implement_trait, clippy::await_holding_refcell_ref, clippy::new_without_default)");
        if let Some(extra_attr) = crate::codegen::shared::format_extra_clippy_allows(
            &config.extra_clippy_allows,
            builder.inner_attributes_text(),
        ) {
            builder.add_inner_attribute(&extra_attr);
        }
        for attribute in crate::codegen::shared::format_crate_attributes(&config.crate_attributes) {
            builder.add_inner_attribute(&attribute);
        }
        builder.add_import("wasm_bindgen::prelude::*");

        if let Some(modules) = wasm_config.map(|c| c.custom_rust_modules.as_slice()) {
            for module in modules {
                builder.add_item(&format!("pub mod {module};"));
                builder.add_item(&format!("pub use {module}::*;"));
            }
        }

        // so no explicit `use js_sys;` import is needed (clippy::single_component_path_imports).

        for trait_path in generators::collect_trait_imports(api) {
            builder.add_import(&trait_path);
        }

        if !env_shims.is_empty() {
            builder.add_item(&gen_env_shims(&env_shims));
        }

        bytes_map::add_helper_if_needed(&mut builder, api);
        let opaque_types: AHashSet<String> = ts_union::wasm_opaque_type_names(api, &exclude_types);
        let mutex_types: AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_opaque && !exclude_types.contains(&t.name) && generators::type_needs_mutex(t))
            .map(|t| t.name.clone())
            .collect();
        crate::codegen::handle_locks::reject_unsupported_mut_handles(
            api.functions.iter().filter(|f| !exclude_functions.contains(&f.name)),
            api.types.iter().filter(|t| !t.binding_excluded),
            &opaque_types,
            &mutex_types,
            false,
        )?;
        if !mutex_types.is_empty() {
            builder.add_item(&crate::codegen::handle_locks::each_lock_helpers());
        }
        if !opaque_types.is_empty() {
            builder.add_import("std::sync::Arc");
            if !mutex_types.is_empty() {
                builder.add_import("std::sync::Mutex");
            }
        }

        let bridge_type_aliases: AHashSet<String> = trait_bridge_docs::active_bridges(config)
            .filter_map(|b| b.type_alias.clone())
            .collect();
        let mut opaque_names_vec: Vec<String> = opaque_types.iter().cloned().collect();
        opaque_names_vec.extend(bridge_type_aliases.iter().cloned());
        let opaque_names_set: AHashSet<String> = opaque_names_vec.iter().cloned().collect();

        let mut adapter_bodies = adapters::build_bodies(config, api, &mapper)?;
        let async_held = adapters::add_mutex_support(&mut builder, &mut adapter_bodies, api, config, &mutex_types)?;

        let streaming_item_types: ahash::AHashMap<String, String> = config
            .adapters
            .iter()
            .filter(|a| matches!(a.pattern, crate::core::config::AdapterPattern::Streaming))
            .filter(|a| !a.skip_languages.iter().any(|l| l == "wasm"))
            .filter_map(|a| {
                let owner = a.owner_type.as_deref()?;
                let item = a.item_type.as_deref()?;
                Some((format!("{owner}.{}", a.name), item.to_string()))
            })
            .collect();

        let wasm_skipped_methods: AHashSet<String> = config
            .adapters
            .iter()
            .filter(|a| matches!(a.pattern, crate::core::config::AdapterPattern::Streaming))
            .filter(|a| a.skip_languages.iter().any(|l| l == "wasm"))
            .filter_map(|a| {
                let owner = a.owner_type.as_deref()?;
                Some(format!("{owner}.{}", a.name))
            })
            .chain(helpers::methods_referencing_excluded_types(&api.types, &exclude_types))
            .collect();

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

        // `#[wasm_bindgen]` entrypoints (e.g. `app_run`) are compiled and exported.
        let has_wasm_services = api.services.iter().any(|svc| {
            !config
                .services
                .iter()
                .any(|sc| sc.owner_type == svc.name && sc.skip_languages.iter().any(|l| l == "wasm"))
        });
        if has_wasm_services {
            builder.add_item("pub mod service;");
        }

        // Names whose fields are stored as `JsValue` and bridged through `serde_wasm_bindgen`,
        // for both `gen_struct` below and `wasm_conv_config`. ~keep
        //
        // `untagged_union_text_types` members are excluded even when they are untagged data
        // enums: that opt-in already pinned their `type_overrides` entry to `String`, which is
        // what the accessor/constructor emitter reads. Leaving them here too would store the
        // field as `JsValue` while the getter and setter still say `String` -- a struct that
        // does not compile. The text opt-in is the more specific signal, so it wins on both
        // sides. ~keep
        let jsvalue_bridged_enum_names: AHashSet<String> = api
            .enums
            .iter()
            .filter(|e| {
                !exclude_types.contains(&e.name)
                    && !text_field_enum_names.contains(&e.name)
                    && (enums::is_tagged_data_enum(e, &api.types)
                        || enums::is_json_passthrough_data_enum(e, &api.types))
            })
            .map(|e| e.name.clone())
            .collect();

        // ~keep A fully-flattened internally-tagged enum's `JsValue` field boundary is bridged
        // through raw `serde_wasm_bindgen` on the CORE type (see `jsvalue_bridged_enum_names`
        // above and `wasm_conv_config.tagged_data_enum_names` below), which is snake_case because
        // that is what the core's own serde derive produces -- the exact same shape napi recases
        // through `codegen::json_wire_types::JsonWireTypes`. This registers the SAME wire-type
        // mirrors for the SAME subset (only enums satisfying `is_fully_flattened_internal_enum`,
        // not every `jsvalue_bridged_enum_names` member -- see
        // `ConversionConfig::wasm_camel_recased_enums`'s doc comment for why the wider set is left
        // alone), so `wasm_conv_config.wasm_camel_recased_enums` can route exactly this subset's
        // field conversions through them too. Guarded on non-empty so a consumer crate with no
        // such enum never gets the two always-present `JsonWireTypes` helper functions emitted
        // with no caller -- `dead_code` under `-D warnings`. ~keep
        let camel_recased_enum_defs: Vec<&crate::core::ir::EnumDef> = api
            .enums
            .iter()
            .filter(|e| {
                jsvalue_bridged_enum_names.contains(&e.name) && enums::is_fully_flattened_internal_enum(e, &api.types)
            })
            .collect();
        // `(enum_name, out_wire_type, in_wire_type, retag_fn_name, core_tag_key, js_tag_key)` --
        // `retag_fn_name` is repeated per row (one shared `JsonWireTypes` instance, so it is the
        // same string every time) rather than threaded separately, so every piece a
        // `WasmCamelRecasedEnum` needs lives in one owned, stable-address collection.
        let camel_recased_pieces: Vec<(String, String, String, String, String, String)> =
            if camel_recased_enum_defs.is_empty() {
                Vec::new()
            } else {
                let mut wasm_wire_types = crate::codegen::json_wire_types::JsonWireTypes::new(api, &prefix);
                let registered: Vec<(String, String, String, String, String)> = camel_recased_enum_defs
                    .iter()
                    .copied()
                    .map(|e| {
                        let (out_name, in_name) = wasm_wire_types.register_enum(e);
                        (
                            e.name.clone(),
                            out_name,
                            in_name,
                            crate::codegen::json_wire_types::core_tag_key(e).to_string(),
                            crate::codegen::json_wire_types::js_tag_key(e),
                        )
                    })
                    .collect();
                for declaration in wasm_wire_types.declarations() {
                    builder.add_item(&format!("{declaration}\n"));
                }
                let retag_fn_name = wasm_wire_types.retag_fn_name().to_string();
                registered
                    .into_iter()
                    .map(|(name, out_name, in_name, core_tag, js_tag)| {
                        (name, out_name, in_name, retag_fn_name.clone(), core_tag, js_tag)
                    })
                    .collect()
            };
        let wasm_camel_recased_enums: std::collections::HashMap<
            String,
            crate::codegen::conversions::WasmCamelRecasedEnum,
        > = camel_recased_pieces
            .iter()
            .map(|(name, out_name, in_name, retag_fn_name, core_tag, js_tag)| {
                (
                    name.clone(),
                    crate::codegen::conversions::WasmCamelRecasedEnum {
                        out_wire_type: out_name.as_str(),
                        in_wire_type: in_name.as_str(),
                        retag_fn_name: retag_fn_name.as_str(),
                        core_tag_key: core_tag.as_str(),
                        js_tag_key: js_tag.as_str(),
                    },
                )
            })
            .collect();

        let methods_enums: Vec<_> = api
            .enums
            .iter()
            .filter(|e| !text_field_enum_names.contains(&e.name) && !untagged_data_enum_names.contains(&e.name))
            .cloned()
            .collect();

        // Built up front (structs are emitted before enums below) so `gen_struct_methods` can
        // type an untagged-enum-typed field's getter/setter as the real structural union instead
        // of bare `JsValue`. `untagged_ts_plan.plans` is consumed later, in the enum loop, to
        // keep emission order (structs, then enums) unchanged. ~keep
        let mut untagged_ts_plan = ts_union::build_untagged_enum_ts_plan_for_api(
            api,
            &exclude_types,
            &opaque_types,
            &text_field_enum_names,
            &prefix,
        );
        if !untagged_ts_plan.custom_section.is_empty() {
            builder.add_item(&untagged_ts_plan.custom_section);
        }
        // Same "no nominal Wasm{Enum} type" treatment as `untagged_ts_plan` above, for a
        // variant-level (rather than container-level) `#[serde(untagged)]` data enum -- see
        // `enums::is_variant_untagged_string_enum`. Merged into `untagged_ts_plan.plans` so the
        // enum loop below only has to consult one map. ~keep
        let variant_untagged_ts_plan = ts_union::build_variant_untagged_string_enum_ts_plan_for_api(
            api,
            &exclude_types,
            &opaque_types,
            &text_field_enum_names,
            &prefix,
        );
        if !variant_untagged_ts_plan.custom_section.is_empty() {
            builder.add_item(&variant_untagged_ts_plan.custom_section);
        }
        untagged_ts_plan.plans.extend(variant_untagged_ts_plan.plans);
        // Same "no nominal Wasm{Enum} type" treatment again, for an internally-tagged data enum
        // every one of whose data variants serde flattens into the tag object -- see
        // `enums::is_fully_flattened_internal_enum`. Merged into `untagged_ts_plan.plans` for the
        // same reason as `variant_untagged_ts_plan` above. ~keep
        let flattened_internal_ts_plan = ts_union::build_flattened_internal_enum_ts_plan_for_api(
            api,
            &exclude_types,
            &opaque_types,
            &text_field_enum_names,
            &prefix,
        );
        if !flattened_internal_ts_plan.custom_section.is_empty() {
            builder.add_item(&flattened_internal_ts_plan.custom_section);
        }
        untagged_ts_plan.plans.extend(flattened_internal_ts_plan.plans);
        let untagged_ts_value_types = ts_union::value_type_names(&untagged_ts_plan);

        let core_to_binding_convertible_for_structs =
            crate::codegen::conversions::core_to_binding_convertible_types(api, &exclude_types);

        for typ in api.types.iter().filter(|typ| !typ.is_trait) {
            if exclude_types.contains(&typ.name) {
                continue;
            }
            if typ.is_opaque {
                builder.add_item(&gen_opaque_struct(typ, &core_import, &prefix, &source_remaps_borrowed));
                builder.add_item(&gen_opaque_struct_methods(
                    typ,
                    &mapper,
                    &opaque_types,
                    &core_import,
                    &source_remaps_borrowed,
                    &wasm_type_paths,
                    &prefix,
                    &adapter_bodies,
                    (&mutex_types, &async_held),
                    &streaming_item_types,
                    &wasm_skipped_methods,
                    &config.trait_bridges_for_vec(Language::Wasm),
                ));
                // Client constructor — emit a #[wasm_bindgen(constructor)] impl
                if let Some(ctor) = config.client_constructors.get(&typ.name) {
                    let struct_name = format!("{prefix}{}", typ.name);
                    let ctor_body = generators::gen_opaque_constructor(
                        ctor,
                        &typ.name,
                        &core_import,
                        "#[wasm_bindgen(constructor)]",
                    );
                    let ctor_impl = format!("#[wasm_bindgen]\nimpl {struct_name} {{\n{}}}", ctor_body);
                    builder.add_item(&ctor_impl);
                }
            } else {
                // A type that dropped a field is NOT core-to-binding convertible: the
                // delegating `Default` impl is `<core::T as Default>::default().into()`, which
                // needs a `From<core::T>` that can carry every field across. The omitted field has
                // no binding representation to carry it into, so the conversion cannot exist and
                // the struct must fall back to `#[derive(Default)]` on the fields that remain.
                let is_core_to_binding_convertible = core_to_binding_convertible_for_structs.contains(&typ.name)
                    && !unknown_type_omissions.contains_key(&typ.name);
                // gen_struct gates #[derive(Default)] and the delegating Default impl on
                let value_name = cow::value_type_name(typ, &prefix, &api.types);
                let struct_code = gen_struct(
                    typ,
                    &mapper,
                    &exclude_types,
                    &core_import,
                    &prefix,
                    &jsvalue_bridged_enum_names,
                    &source_remaps_borrowed,
                    is_core_to_binding_convertible,
                    &value_name,
                    &wasm_type_paths,
                );
                builder.add_item(&prepend_unknown_type_omission_marker(
                    unknown_type_omissions.get(&typ.name),
                    struct_code,
                ));
                builder.add_item(&gen_struct_methods(
                    typ,
                    &mapper,
                    &exclude_types,
                    &core_import,
                    &opaque_types,
                    &methods_enums,
                    &prefix,
                    &mutex_types,
                    &streaming_item_types,
                    &untagged_ts_value_types,
                    &source_remaps_borrowed,
                    &api.types,
                    &value_name,
                    &async_held,
                ));
            }
        }

        for enum_def in &api.enums {
            if exclude_types.contains(&enum_def.name) {
                continue;
            }
            // No `Wasm{Enum}` type for a JSON-passthrough data enum (container- or
            // variant-level untagged) — see `register_untagged_data_enum_overrides`. This check
            // is independent of the plan-map lookup above: a `text_field_enum_names` opt-out
            // removes the plan entry (the field type becomes plain `String` instead) but must
            // NOT fall through to `gen_enum`, which cannot represent a data-carrying variant
            // outside the tagged-object path either way. ~keep
            if let Some(plan) = untagged_ts_plan.plans.remove(&enum_def.name) {
                builder.add_item(&plan.extern_type_declaration);
            } else if !enums::is_json_passthrough_data_enum(enum_def, &api.types) {
                builder.add_item(&gen_enum(
                    enum_def,
                    &mapper,
                    &core_import,
                    &configured_features_set,
                    &api.types,
                    &exclude_types,
                ));
            }
        }

        let mut emitted_input_dtos = AHashSet::new();
        let mut input_dto_code = String::new();

        for func in &api.functions {
            if !exclude_functions.contains(&func.name)
                && !crate::codegen::generators::trait_bridge::is_trait_bridge_managed_fn(
                    &func.name,
                    &config.trait_bridges_for_vec(Language::Wasm),
                )
                && functions::uses_input_dtos(func, &opaque_types)
            {
                let refs_excluded = function_signature_references_excluded_type(func, &exclude_types);
                if !refs_excluded {
                    for p in &func.params {
                        if let TypeRef::Named(name) = &p.ty
                            && !opaque_types.contains(name.as_str())
                            && !emitted_input_dtos.contains(name.as_str())
                            && let Some(type_def) = api.types.iter().find(|t| t.name == name.as_str())
                            && functions::should_have_input_dto(type_def)
                        {
                            let non_deserializable_type_names: std::collections::HashSet<String> = api
                                .types
                                .iter()
                                .filter(|t| !t.has_serde || t.is_trait || t.is_opaque)
                                .map(|t| t.name.clone())
                                .collect();
                            let core_path = wasm_type_paths
                                .get(name)
                                .cloned()
                                .unwrap_or_else(|| format!("{core_import}::{name}"));
                            let (dto_code, _dto_name) = functions::gen_input_dto_for_type_with_cfg_at_path(
                                name.as_str(),
                                type_def,
                                functions::InputDtoConfig {
                                    core_path: &core_path,
                                    core_import: &core_import,
                                    core_type_paths: &wasm_type_paths,
                                    exclude_types: &exclude_types,
                                    enabled_features: &enabled_features,
                                    non_deserializable_type_names: &non_deserializable_type_names,
                                },
                            );
                            if !dto_code.is_empty() {
                                input_dto_code.push_str(&dto_code);
                                input_dto_code.push_str("\n\n");
                                emitted_input_dtos.insert(name.clone());
                            }
                        }
                    }
                }
            }
        }
        if !input_dto_code.is_empty() {
            builder.add_item(&input_dto_code);
        }

        let active_trait_bridges = config.trait_bridges_for_vec(Language::Wasm);
        for func in &api.functions {
            if !exclude_functions.contains(&func.name) {
                if config.trait_bridge_manages_function(&func.name) {
                    continue;
                }
                let refs_excluded = function_signature_references_excluded_type(func, &exclude_types);
                if refs_excluded {
                    continue;
                }
                let bridge_param = crate::backends::wasm::trait_bridge::find_bridge_param(func, &active_trait_bridges)
                    .filter(|(_, bridge_cfg)| trait_bridge_docs::targets_wasm(bridge_cfg));
                let options_field_bridge =
                    crate::backends::wasm::trait_bridge::find_options_field_binding(func, &active_trait_bridges)
                        .filter(|(_, bridge_cfg)| trait_bridge_docs::targets_wasm(bridge_cfg))
                        .filter(|(_, bridge_cfg)| {
                            let Some(field_name) = bridge_cfg.resolved_options_field() else {
                                return false;
                            };
                            let Some(options_type) = bridge_cfg.options_type.as_deref() else {
                                return false;
                            };
                            api.types
                                .iter()
                                .filter(|t| t.name == options_type)
                                .flat_map(|t| t.fields.iter())
                                .any(|f| f.cfg.is_none() && f.name == field_name)
                        });
                if let Some((param_idx, bridge_cfg)) = bridge_param {
                    let item = crate::backends::wasm::trait_bridge::gen_bridge_function(
                        api,
                        func,
                        param_idx,
                        bridge_cfg,
                        &mapper,
                        &opaque_types,
                        &core_import,
                        &prefix,
                    );
                    let item = crate::codegen::handle_locks::lock_bridge_function(
                        item,
                        &crate::codegen::handle_locks::core_function_path(func, &core_import),
                        func,
                        param_idx,
                        &mutex_types,
                        &Default::default(),
                        None,
                    )?;
                    let item = prepend_cfg(func.cfg.as_deref(), item);
                    builder.add_item(&item);
                } else if let Some((param_idx, bridge_cfg)) = options_field_bridge {
                    let item = crate::backends::wasm::trait_bridge::gen_options_field_bridge_function(
                        api,
                        func,
                        param_idx,
                        bridge_cfg,
                        &mapper,
                        &opaque_types,
                        &exclude_types,
                        &core_import,
                        &prefix,
                    );
                    let item = crate::codegen::handle_locks::lock_bridge_function(
                        item,
                        &crate::codegen::handle_locks::core_function_path(func, &core_import),
                        func,
                        param_idx,
                        &mutex_types,
                        &Default::default(),
                        None,
                    )?;
                    let item = prepend_cfg(func.cfg.as_deref(), item);
                    builder.add_item(&item);
                } else {
                    let item = functions::gen_function_with_emitted_dtos_and_remaps(
                        func,
                        &mapper,
                        &core_import,
                        &opaque_types,
                        &prefix,
                        &mutex_types,
                        api,
                        &emitted_input_dtos,
                        &source_remaps_borrowed,
                        &async_held,
                    );
                    let item = prepend_cfg(func.cfg.as_deref(), item);
                    builder.add_item(&item);
                }
            }
        }

        let active_wasm_bridges: Vec<_> = config.trait_bridges_for(Language::Wasm).cloned().collect();
        let lazy_readers = config
            .wasm
            .as_ref()
            .map(|wasm| wasm.visitor_context_accessors.clone())
            .unwrap_or_default();
        let visitor_accessors =
            crate::codegen::visitor_accessor::VisitorAccessorSpec::resolve(api, &active_wasm_bridges, &lazy_readers)?;
        for bridge_cfg in &active_wasm_bridges {
            if let Some(trait_type) = trait_bridge_docs::active_bridge_trait(bridge_cfg, api) {
                let bridge = crate::backends::wasm::trait_bridge::gen_trait_bridge_with_accessor(
                    trait_type,
                    bridge_cfg,
                    &core_import,
                    &config.error_type_name(),
                    &config.trait_bridge_error_constructor_without_source(&bridge_cfg.trait_name),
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

        let trait_bridge_arc_wrapper_field_names: Vec<String> = trait_bridge_docs::active_bridges(config)
            .filter(|b| b.bind_via == crate::core::config::BridgeBinding::OptionsField)
            .filter_map(|b| b.resolved_options_field().map(String::from))
            .collect();
        let wasm_conv_config = crate::codegen::conversions::ConversionConfig {
            type_name_prefix: &prefix,
            map_uses_jsvalue: true,
            // The wasm binding holds an owned `Vec<u8>` for a `Bytes` field (a `Uint8Array` at the
            // JS boundary), so the binding->core conversion can move it instead of copying, which
            // otherwise raises the linear-memory high-water mark for the module's lifetime. ~keep
            bytes_fields_are_owned_vec: true,
            wasm_explicit_newtype_containers_use_jsvalue: true,
            wasm_required_tagged_enum_decode_throws: true,
            core_type_paths: Some(&wasm_type_paths),
            option_duration_on_defaults: true,
            optionalize_defaults: false,
            exclude_types: &exclude_types,
            source_crate_remaps: &source_remaps_borrowed,
            opaque_types: if opaque_names_set.is_empty() {
                None
            } else {
                Some(&opaque_names_set)
            },
            trait_bridge_arc_wrapper_field_names: &trait_bridge_arc_wrapper_field_names,
            tagged_data_enum_names: if jsvalue_bridged_enum_names.is_empty() {
                None
            } else {
                Some(&jsvalue_bridged_enum_names)
            },
            text_field_enum_names: if text_field_enum_names.is_empty() {
                None
            } else {
                Some(&text_field_enum_names)
            },
            text_value_enum_names: if text_value_enum_names.is_empty() {
                None
            } else {
                Some(&text_value_enum_names)
            },
            wasm_camel_recased_enums: if wasm_camel_recased_enums.is_empty() {
                None
            } else {
                Some(&wasm_camel_recased_enums)
            },
            // See `enums::gen_enum`'s doc comment and `configured_features_set` above: this is
            // the same set already threaded into the enum declaration path, now also reaching the
            // conversion path so a foreign cfg-gated variant proven unreachable here suppresses
            // its now-provably-dead `_ => Default::default()` catch-all instead of leaving one
            // behind for `cargo clippy -- -D warnings` to trip on. ~keep
            configured_features: Some(enabled_features.as_slice()),
            ..Default::default()
        };
        let convertible = crate::codegen::conversions::convertible_types(api);
        let core_to_binding_convertible =
            crate::codegen::conversions::core_to_binding_convertible_types(api, &exclude_types);
        let input_types = crate::codegen::conversions::input_type_names(api);
        let self_delegating_types = types_needing_self_delegation_reverse_impl(api, &opaque_types);
        conversions_entry::add_struct_conversions(
            &mut builder,
            api,
            &core_import,
            &opaque_types,
            &exclude_types,
            &convertible,
            &core_to_binding_convertible,
            &input_types,
            &self_delegating_types,
            &wasm_conv_config,
        );
        for e in &api.enums {
            if !exclude_types.contains(&e.name) {
                if enums::is_json_passthrough_data_enum(e, &api.types) {
                    // No `Wasm{Enum}` type to write a `From` impl against; see the `gen_enum` skip above. ~keep
                } else if enums::is_tagged_data_enum(e, &api.types) {
                    if input_types.contains(&e.name) {
                        builder.add_item(&enums::gen_tagged_enum_binding_to_core_with_paths(
                            e,
                            &core_import,
                            &prefix,
                            &source_remaps_borrowed,
                            &wasm_type_paths,
                            &crate::codegen::conversions::unit_enum_stand_ins(&api.enums, &core_import),
                        ));
                    }
                    builder.add_item(&enums::gen_tagged_enum_core_to_binding_with_remaps(
                        e,
                        &core_import,
                        &prefix,
                        &source_remaps_borrowed,
                    ));
                } else {
                    if input_types.contains(&e.name) && crate::codegen::conversions::can_generate_enum_conversion(e) {
                        builder.add_item(&crate::codegen::conversions::gen_enum_from_binding_to_core_cfg(
                            e,
                            &core_import,
                            &wasm_conv_config,
                        ));
                    }
                    if crate::codegen::conversions::can_generate_enum_conversion_from_core(e) {
                        builder.add_item(&crate::codegen::conversions::gen_enum_from_core_to_binding_cfg(
                            e,
                            &core_import,
                            &wasm_conv_config,
                        ));
                    }
                }
            }
        }

        let emitted_errors: Vec<&crate::core::ir::ErrorDef> = api
            .errors
            .iter()
            .filter(|error| !exclude_types.contains(&error.name))
            .collect();
        for error in &emitted_errors {
            builder.add_item(&gen_error_converter(error, &core_import, &source_remaps_borrowed));
            let methods_block = gen_error_methods(error, &core_import, &prefix);
            if !methods_block.is_empty() {
                builder.add_item(&methods_block);
            }
        }
        builder.add_item(&gen_error_dispatch(
            &emitted_errors,
            &core_import,
            &source_remaps_borrowed,
        ));

        if let Some(component_api) = components::generate(config) {
            builder.add_item(&component_api);
        }

        let mut content = builder.build();
        content = fix_dropped_payload_enum_option_fields(content);

        content = forward_trait_bridge_builder_fields(content, config);

        for bridge in trait_bridge_docs::active_bridges(config) {
            if bridge.bind_via != crate::core::config::BridgeBinding::OptionsField {
                continue;
            }
            let (Some(options_type), Some(field_name)) =
                (bridge.options_type.as_deref(), bridge.resolved_options_field())
            else {
                continue;
            };
            for variant in ["", "Update"] {
                let binding_name = format!("Wasm{options_type}{variant}");
                let core_path = format!("{core_import}::options::{options_type}{variant}");
                let impl_header = format!("impl From<{binding_name}> for {core_path} {{");
                if !content.contains(&impl_header) {
                    continue;
                }
                let patterns = &[
                    ("            ", "\n            "),
                    ("        ", "\n        "),
                    ("  ", "\n  "),
                ];
                for (indent, newline_indent) in patterns {
                    let old_pattern =
                        format!("{indent}{field_name}: Default::default(),{newline_indent}..Default::default()");
                    let new_pattern = format!(
                        "{indent}{field_name}: val.{field_name}.map(|v| (*v.inner).clone()),{newline_indent}..Default::default()"
                    );
                    if content.contains(&old_pattern) {
                        content = content.replace(&old_pattern, &new_pattern);
                    }
                }
            }
        }

        // `gen_cargo_toml` emits no `[lib] path`, so cargo resolves the library at
        // `<crate root>/src/lib.rs`; both paths must therefore come from one derivation of the
        // output path, and taking the crate root to be its parent is right only when the
        // configured path is `src`-suffixed. ~keep
        let layout = wasm_output_layout(config);
        let cargo_toml_path = layout.root.join("Cargo.toml");
        content = functions::declare_class_args(content);
        content = types::options_constructor::declare_options_support(content, api, &prefix)?;
        content = numbered_keys::read_numbered_keys(content, api);
        crate::codegen::element_errors::report_to_host(&mut content, crate::codegen::element_errors::Host::Wasm)?;

        let cargo_manifest = gen_cargo_toml_for_source(api, config, &content);
        let build_script = cargo::gen_stack_size_build_script(&content).map(|content| GeneratedFile {
            path: layout.root.join("build.rs"),
            content,
            generated_header: true,
        });

        let mut files = vec![
            GeneratedFile {
                path: layout.src.join("lib.rs"),
                content,
                generated_header: false,
            },
            GeneratedFile {
                // The wasm crate builds its own manifest instead of going through
                // `scaffold::scaffold`, so it needs the version floor applied here or it
                // stays the one regenerated binding manifest that can still downgrade a
                // dependency the consumer has already moved forward. ~keep
                content: crate::scaffold::version_floor::floor_manifest(&cargo_manifest, config, &cargo_toml_path),
                path: cargo_toml_path,
                generated_header: true,
            },
        ];
        files.extend(build_script);
        Ok(files)
    }

    fn generate_service_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        let sorted_api = crate::backends::ir_order::with_sorted_items(api);
        Ok(service_api::gen_service_files(&sorted_api, config))
    }

    fn trait_bridge_registration_surface(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> Vec<crate::core::backend::TraitBridgeRegistrationSurface> {
        trait_bridge_docs::registration_surface(api, config)
    }

    fn build_config(&self) -> Option<BuildConfig> {
        Some(BuildConfig {
            tool: "wasm-pack",
            crate_suffix: "-wasm",
            build_dep: BuildDependency::None,
            post_build: vec![],
        })
    }

    fn build_config_with_config(&self, config: &ResolvedCrateConfig) -> Option<BuildConfig> {
        let mut build_config = self.build_config()?;

        // `wasm-pack build --target nodejs --out-dir pkg/nodejs` (see `build_command_for`'s
        // "wasm-pack" arm) writes its own `package.json` derived from the wasm crate's
        // `Cargo.toml`, not from `config.wasm_package_name()`. Every `file:` dependency and
        // `require()`/`import` specifier the wasm e2e codegen emits uses
        // `wasm_package_name()` (see `ResolvedCrateConfig::wasm_crate_path`), so rewrite the
        // built artifact's declared name to match after every build — otherwise the
        // specifier names a package the directory does not declare. Verified against a
        // consumer whose e2e manifest depends on a scoped `@scope/<crate>-wasm` name resolved
        // by a `file:` path into `crates/<crate>-wasm/pkg/nodejs`, while that directory
        // declares the bare crate name `<crate>-wasm`.
        //
        // This must resolve the crate directory exactly as `build_command_for` does —
        // `[crates.output] wasm` first (minus a trailing `src`, which is where the *generated
        // sources* land, not the crate root), then the `package_dir` default formula. Deriving
        // it any other way lets the build write `pkg/nodejs` under one directory while this
        // step looks under another, and a missing file is only debug-logged, so the rewrite
        // would silently never fire. ~keep
        let wasm_crate_dir = config
            .explicit_output
            .wasm
            .as_deref()
            .map(|output| {
                if output.file_name().is_some_and(|name| name == "src") {
                    output.parent().unwrap_or(output)
                } else {
                    output
                }
            })
            .map_or_else(|| PathBuf::from(config.package_dir(Language::Wasm)), PathBuf::from);
        let package_json_path = wasm_crate_dir.join("pkg/nodejs/package.json");
        build_config.post_build.push(PostBuildStep::RewriteWasmPackageName {
            package_json_path,
            package_name: config.wasm_package_name(),
        });

        Some(build_config)
    }
}

#[cfg(test)]
mod cargo_feature_leak_tests;
#[cfg(test)]
mod cfg_variant_e2e_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod trait_bridge_tests;
#[cfg(test)]
mod untagged_enum_tests;
