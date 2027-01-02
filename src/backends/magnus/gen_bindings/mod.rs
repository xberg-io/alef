//! Magnus (Ruby) backend for alef: orchestrates struct, enum, and function code generation.

mod class_names;
pub(in crate::backends::magnus) mod classes;
pub(crate) use classes::is_native_payload_enum;
mod cached_getters;
mod components;
pub mod functions;
mod lock_helpers;
mod method_result_wrap;
mod required_params;
pub mod service_api;
mod streaming;
mod tagged_enums;

use crate::codegen::builder::RustFileBuilder;
use crate::codegen::generators;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::backend::{
    Backend, BuildConfig, BuildDependency, Capabilities, GeneratedFile, TraitBridgeRegistrationSurface,
};
use crate::core::config::{Language, ResolvedCrateConfig, resolve_output_dir};
use crate::core::hash::{self, CommentStyle};
use crate::core::ir::ApiSurface;
use ahash::{AHashMap, AHashSet};
use std::path::PathBuf;

use crate::backends::magnus::type_map::MagnusMapper;
pub(crate) use class_names::reserve_ruby_class_names;
use tagged_enums::{gen_tagged_enum_ruby_classes, magnus_variant_wrapper_constructor};

/// Names that conflict with magnus imports or generated code.
/// `Error` conflicts with `magnus::Error`.
const MAGNUS_RESERVED_ENUM_NAMES: &[&str] = &["Error"];
const MAGNUS_RESERVED_FN_NAMES: &[&str] = &[];

pub(super) fn is_reserved_enum(name: &str) -> bool {
    MAGNUS_RESERVED_ENUM_NAMES.contains(&name)
}

pub(super) fn is_reserved_fn(name: &str) -> bool {
    MAGNUS_RESERVED_FN_NAMES.contains(&name)
}

/// The single predicate for "does this field use Magnus's hardcoded `default_timeout` fallback?".
///
/// Two call sites need this answer: the module-level pass below that decides whether to emit the
/// free `fn default_timeout()` at all, and `classes::gen_struct`'s per-field pass that decides
/// whether to attach `#[serde(default = "default_timeout")]` to a given field. They used to
/// re-derive the check independently — the free-function side matched `FieldDef::ty` directly and
/// never looked at `field.optional`, while the per-field side matched the *type-mapped* Rust
/// string against the literal `"u64"`. Both landed on the same answer only because an
/// `Option<u64>`/`Option<Duration>` `request_timeout`/`timeout` field never occurred in practice:
/// the free-function side would still fire for one (it ignores `field.optional`), but the
/// per-field side's mapped type is `"Option<u64>"`, so no field would ever reference the function
/// the module emitted, leaving `default_timeout` generated and dead. Routing both sides through
/// this one predicate makes that impossible instead of coincidentally rare. ~keep
pub(super) fn field_wants_default_timeout(field: &crate::core::ir::FieldDef) -> bool {
    let is_timeout_named = field.name == "request_timeout" || field.name == "timeout";
    let is_bare_u64_or_duration = !field.optional
        && matches!(
            field.ty,
            crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::U64)
                | crate::core::ir::TypeRef::Duration
        );
    is_timeout_named && is_bare_u64_or_duration
}

/// Prepend `#[cfg(<pred>)]` to a code item when the source symbol carries a cfg predicate.
fn prepend_cfg(cfg: Option<&str>, item: String) -> String {
    match cfg {
        Some(pred) if !pred.is_empty() => format!("#[cfg({pred})]\n{item}"),
        _ => item,
    }
}

pub struct MagnusBackend;

/// Convert crate name to PascalCase module name.
///
/// Handles both kebab-case (`parser-language-pack`) and snake_case
/// (`parser_language_pack`) inputs, since both are valid Cargo crate
/// name styles. The previous implementation split only on `-`, producing
/// `Sample_language_pack` for snake_case crates — which Rubocop
/// rejects as `Naming/ClassAndModuleCamelCase`.
pub(crate) fn get_module_name(crate_name: &str) -> String {
    use heck::ToUpperCamelCase;
    crate_name.to_upper_camel_case()
}

impl Backend for MagnusBackend {
    fn name(&self) -> &str {
        "magnus"
    }

    fn language(&self) -> Language {
        Language::Ruby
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
        let _class_names = reserve_ruby_class_names(config, &api.types, &api.enums);
        crate::codegen::config_gen::validate_rust_default_functions(api)?;
        // `#[cfg(feature = "X")]`, its `#[cfg(not(...))]` stub, AND an unconditional stub from a
        // separate `#[cfg(not(...))]` parent module whose gate did not propagate into the IR),
        let mut deduped_api = crate::backends::ir_order::with_sorted_items(api)
            .with_deduped_functions()
            .with_private_accessor_fields();
        // A field can be entirely UNGATED (`field.cfg == None`, correctly mirroring that the core
        // field itself always compiles -- e.g. `Chunk.sparse_embedding: Option<crate::SparseEmbedding>`,
        // where the core crate always defines `SparseEmbedding` as either the real type or a
        // same-named stub) while the type it names is only conditionally GENERATED as a Magnus
        // binding (`SparseEmbedding`'s own `typ.cfg`). Every reference-emission site below reads
        // `field.cfg` as the single source of truth for that field's gate, so folding the
        // referenced type's own gate into it here -- once, before any of those sites run -- is
        // the one place this has to happen instead of three more special cases. Skips a name that
        // resolves to more than one distinct gate (an ambiguous short-name collision) rather than
        // guessing which definition a field actually names. ~keep
        let mut type_cfg_by_name: AHashMap<String, Option<String>> = AHashMap::default();
        for typ in &deduped_api.types {
            if let Some(cfg) = typ.cfg.as_deref() {
                type_cfg_by_name
                    .entry(typ.name.clone())
                    .and_modify(|existing| {
                        if existing.as_deref() != Some(cfg) {
                            *existing = None;
                        }
                    })
                    .or_insert_with(|| Some(cfg.to_string()));
            }
        }
        for typ in &mut deduped_api.types {
            for field in &mut typ.fields {
                for (referenced_name, referenced_cfg) in &type_cfg_by_name {
                    let Some(referenced_cfg) = referenced_cfg else { continue };
                    if field.ty.references_named(referenced_name) {
                        field.cfg = field.cfg_within(Some(referenced_cfg.as_str()));
                        break;
                    }
                }
            }
        }
        let api = &deduped_api;

        let mapper = MagnusMapper;
        let core_import = config.core_import_name();
        let magnus_type_paths = crate::codegen::generators::type_paths::build_type_path_lookup(api);
        let active_trait_bridges: Vec<_> = config.trait_bridges_for(Language::Ruby).cloned().collect();
        let lazy_readers = config
            .ruby
            .as_ref()
            .map(|ruby| ruby.visitor_context_accessors.clone())
            .unwrap_or_default();
        let visitor_accessors =
            crate::codegen::visitor_accessor::VisitorAccessorSpec::resolve(api, &active_trait_bridges, &lazy_readers)?;
        // This binding's own configured feature set (already expanded through the core crate's
        // `[features]` graph), used to decide whether a FOREIGN-owned cfg-gated enum variant is
        // provably unreachable for this binding -- see
        // `codegen::conversions::enums::enum_conversion_needs_catch_all_for_features`. ~keep
        let enabled_features = crate::codegen::cfg::enabled_features_for_language(config, Language::Ruby);

        let exclude_functions: std::collections::HashSet<&str> = config
            .ruby
            .as_ref()
            .map(|c| c.exclude_functions.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();
        let binding_excluded_names: Vec<String> = api
            .types
            .iter()
            .filter(|t| t.binding_excluded)
            .map(|t| t.name.clone())
            .collect();
        let mut exclude_types: std::collections::HashSet<&str> = config
            .ruby
            .as_ref()
            .map(|c| c.exclude_types.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();
        exclude_types.extend(binding_excluded_names.iter().map(|s| s.as_str()));
        crate::codegen::mut_writeback::reject::RUBY.reject_dropped_writes(
            api,
            config,
            |name| exclude_functions.contains(name),
            |name| exclude_types.contains(name),
        )?;

        let mut builder = RustFileBuilder::new().with_generated_header();
        builder.add_inner_attribute("allow(dead_code, unused_imports, unused_variables)");
        builder.add_inner_attribute(
            "allow(clippy::too_many_arguments, clippy::let_unit_value, clippy::needless_borrow, \
             clippy::map_identity, clippy::just_underscores_and_digits, clippy::unnecessary_cast, \
             clippy::unused_unit, clippy::unwrap_or_default, clippy::derivable_impls, \
             clippy::needless_borrows_for_generic_args, clippy::unnecessary_fallible_conversions, \
             clippy::type_complexity, clippy::useless_conversion, clippy::clone_on_copy)",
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
        builder.add_import(
            "magnus::{function, method, prelude::*, Error, Ruby, IntoValueFromNative, try_convert::TryConvertOwned}",
        );

        for trait_path in generators::collect_trait_imports(api) {
            builder.add_import(&trait_path);
        }

        let has_maps = crate::codegen::generators::binding_helpers::api_has_maps(api);
        if has_maps {
            builder.add_import("std::collections::HashMap");
        }

        // Compute module name early so it can be used for class paths in #[magnus::wrap]
        let module_name = get_module_name(&api.crate_name);

        let streaming_adapters: Vec<streaming::StreamingAdapter<'_>> = config
            .adapters
            .iter()
            .filter(|a| !a.skip_languages.iter().any(|l| l == "ruby"))
            .filter_map(|a| streaming::StreamingAdapter::from_config(a, &module_name, &core_import))
            .collect();
        let streaming_method_names: AHashSet<String> = streaming_adapters.iter().map(|a| a.name.to_string()).collect();
        let mut streaming_methods_by_owner: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        for adapter in &streaming_adapters {
            streaming_methods_by_owner
                .entry(adapter.owner_type.to_string())
                .or_default()
                .push(adapter.name.to_string());
        }
        let mut streaming_method_registrations: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        for adapter in &streaming_adapters {
            streaming_method_registrations
                .entry(adapter.owner_type.to_string())
                .or_default()
                .push(streaming::gen_streaming_method_registration(adapter));
        }
        let mut streaming_iterator_registrations: Vec<String> = Vec::new();
        for adapter in &streaming_adapters {
            streaming_iterator_registrations.extend(streaming::gen_iterator_registration(adapter));
        }

        if !streaming_adapters.is_empty() {
            builder.add_import("futures::StreamExt as _");
        }

        let custom_mods = config.custom_modules.for_language(Language::Ruby);
        for module in custom_mods {
            builder.add_item(&format!("pub mod {module};"));
        }

        // `#[magnus::function]` entrypoints are compiled and can be registered in
        if !api.services.is_empty() {
            builder.add_item("pub mod service;");
        }

        // Sync and async wrappers both call this helper, and a crate that generates neither still
        // compiles it dead; the template carries `#[allow(dead_code)]` for that case. ~keep
        builder.add_item(&crate::backends::magnus::template_env::render(
            "function_async_gvl_helper.rs.jinja",
            crate::alef_context! {},
        ));

        // `Vec<Vec<u8>>` parameters decode through this newtype (see `type_map::param_type`); a
        // crate without one would only compile it dead. ~keep
        if crate::backends::magnus::type_map::api_has_byte_list_param(api) {
            builder.add_item(&crate::backends::magnus::template_env::render(
                "byte_string_element.rs.jinja",
                crate::alef_context! {},
            ));
        }

        // Only crates that emit an async wrapper or a stream iterator need the runtime, and a
        // sync-only crate must not gain a `tokio` dependency it was never scaffolded with. ~keep
        let has_shared_runtime = !streaming_adapters.is_empty()
            || api.functions.iter().any(|f| f.is_async)
            || api
                .types
                .iter()
                .filter(|t| !t.is_trait)
                .any(|t| t.methods.iter().any(|m| m.is_async && !m.is_static));
        if has_shared_runtime {
            builder.add_item(&crate::backends::magnus::template_env::render(
                "magnus_runtime_helper.rs.jinja",
                crate::alef_context! {},
            ));
        }

        if !config.components.is_empty() {
            builder.add_item(&components::generate(config));
        }

        let opaque_types: AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_opaque)
            .map(|t| t.name.clone())
            .collect();
        let mutex_types: AHashSet<String> = api
            .types
            .iter()
            .filter(|t| t.is_opaque && generators::type_needs_mutex(t))
            .map(|t| t.name.clone())
            .collect();
        crate::codegen::handle_locks::reject_unsupported_mut_handles(
            api.functions
                .iter()
                .filter(|f| !exclude_functions.contains(f.name.as_str())),
            api.types.iter().filter(|t| !t.binding_excluded),
            &opaque_types,
            &mutex_types,
            false,
        )?;
        lock_helpers::add_lock_helpers(&mut builder, has_shared_runtime, api, &mutex_types);
        if !opaque_types.is_empty() {
            builder.add_import("std::sync::Arc");
        }
        if !mutex_types.is_empty() {
            builder.add_import("std::sync::Mutex");
        }

        // A mirrored field's accessor hands back a cached Ruby object instead of re-cloning the
        // whole value on every read (#1044); the helper is only needed by a crate that has a
        // heavy mirrored field at all. ~keep
        if cached_getters::api_has_cached_getters(api, &opaque_types) {
            builder.add_item(&crate::backends::magnus::template_env::render(
                "cached_value.rs.jinja",
                crate::alef_context! {},
            ));
        }

        let has_write_only = api
            .types
            .iter()
            .any(|t| !t.serde_deserialization.write_only_fields.is_empty())
            || api.enums.iter().any(|e| !e.serde_variant_write_only_fields.is_empty());
        builder.add_item(&crate::backends::magnus::template_env::render(
            "input_json.rs.jinja",
            crate::alef_context! { has_write_only => has_write_only },
        ));

        let has_data_enum = api
            .enums
            .iter()
            .any(|e| e.variants.iter().any(|v| !v.fields.is_empty()));
        if has_data_enum {
            builder.add_item(
                "fn json_to_ruby(handle: &Ruby, val: serde_json::Value) -> magnus::Value {\n\
                 \x20   use magnus::IntoValue;\n\
                 \x20   match val {\n\
                 \x20       serde_json::Value::Null => handle.qnil().into_value_with(handle),\n\
                 \x20       serde_json::Value::Bool(b) => b.into_value_with(handle),\n\
                 \x20       serde_json::Value::Number(n) => {\n\
                 \x20           if let Some(i) = n.as_i64() { i.into_value_with(handle) }\n\
                 \x20           else if let Some(f) = n.as_f64() { f.into_value_with(handle) }\n\
                 \x20           else { handle.qnil().into_value_with(handle) }\n\
                 \x20       }\n\
                 \x20       serde_json::Value::String(s) => s.into_value_with(handle),\n\
                 \x20       serde_json::Value::Array(arr) => {\n\
                 \x20           let ruby_arr = handle.ary_new_capa(arr.len());\n\
                 \x20           for item in arr { let _ = ruby_arr.push(json_to_ruby(handle, item)); }\n\
                 \x20           ruby_arr.into_value_with(handle)\n\
                 \x20       }\n\
                 \x20       serde_json::Value::Object(map) => {\n\
                 \x20           let hash = handle.hash_new();\n\
                 \x20           for (k, v) in map {\n\
                 \x20               let key = handle.to_symbol(&k);\n\
                 \x20               let val = json_to_ruby(handle, v);\n\
                 \x20               let _ = hash.aset(key, val);\n\
                 \x20           }\n\
                 \x20           hash.into_value_with(handle)\n\
                 \x20       }\n\
                 \x20   }\n\
                 }",
            );
        }

        let default_types: std::collections::HashSet<&str> = api
            .types
            .iter()
            .filter(|t| t.has_default)
            .map(|t| t.name.as_str())
            .collect();

        let generated_default_types = generated_defaults::generated_default_types(
            api,
            &default_types,
            &|ty: &crate::core::ir::TypeRef| mapper.map_type(ty),
            &opaque_types,
            &active_trait_bridges,
        );

        let needs_default_timeout = api
            .types
            .iter()
            .filter(|t| !t.is_trait && !t.is_opaque)
            .any(|t| t.fields.iter().any(field_wants_default_timeout));
        if needs_default_timeout {
            builder.add_item("fn default_timeout() -> u64 {\n    30000\n}");
        }

        // Computed early (depends only on `api`) so `classes::gen_struct` can decide whether a
        // delegating `Deserialize` is safe using the exact same set that gates
        // `gen_from_core_to_binding_filtered` further below -- guaranteeing the `From<core::Type>`
        // a delegating `Deserialize` needs is always emitted for any type this set names. ~keep
        let core_to_binding = crate::codegen::conversions::core_to_binding_convertible_types(api, &[]);
        let opaque_type_names_vec: Vec<String> = opaque_types.iter().cloned().collect();

        for typ in api.types.iter().filter(|typ| !typ.is_trait) {
            if exclude_types.contains(typ.name.as_str()) {
                continue;
            }
            // `typ.cfg` gates the type's own declaration in the CORE crate (e.g. a candle-backend
            // options struct behind `#[cfg(feature = "candle-deepseek-ocr")]`). Every function and
            // method already re-emits its own `cfg` the same way (`prepend_cfg(func.cfg...)` /
            // `prepend_cfg(method.cfg...)` below); the struct declaration loop never did, so a
            // consumer whose own feature set disables the gate still got an unconditional
            // reference to a type the core crate never compiled in -- 41 ungated
            // `<core>::candle_ocr::*` references on Ruby/Windows, the sole failure in a
            // downstream crate's Publish Release dry run. ~keep
            let typ_cfg = typ.cfg.as_deref();
            if typ.is_opaque {
                // `gen_opaque_struct` renders a struct declaration plus three companion impls as
                // one multi-item block and gates each of them internally with `typ.cfg` -- a
                // `prepend_cfg` wrap here would only re-gate the first item (the struct
                // declaration already carries its own `#[cfg]`) and stack a redundant, identical
                // attribute onto it. ~keep
                builder.add_item(&classes::gen_opaque_struct(typ, &core_import, &module_name));
                builder.add_item(&prepend_cfg(
                    typ_cfg,
                    classes::gen_opaque_struct_methods(
                        typ,
                        &mapper,
                        &opaque_types,
                        &mutex_types,
                        &core_import,
                        &streaming_method_names,
                        &classes::busy_types(api, &mutex_types),
                        &crate::backends::magnus::trait_bridge::method_params::bridged_traits(
                            api,
                            &active_trait_bridges,
                            &core_import,
                        ),
                    ),
                ));
                let owner_streaming: Vec<&streaming::StreamingAdapter<'_>> =
                    streaming_adapters.iter().filter(|a| a.owner_type == typ.name).collect();
                if !owner_streaming.is_empty() {
                    let mut impl_block = format!("impl {} {{\n", typ.name);
                    for adapter in &owner_streaming {
                        impl_block.push_str(&streaming::gen_streaming_method_body(
                            adapter,
                            mutex_types.contains(&typ.name),
                        )?);
                    }
                    impl_block.push_str("}\n");
                    builder.add_item(&prepend_cfg(typ_cfg, impl_block));
                }
                if let Some(ctor) = config.client_constructors.get(&typ.name) {
                    let ctor_body =
                        crate::codegen::generators::gen_opaque_constructor(ctor, &typ.name, &core_import, "");
                    let ctor_impl = format!("impl {} {{\n{}}}", typ.name, ctor_body);
                    builder.add_item(&prepend_cfg(typ_cfg, ctor_impl));
                } else if typ.is_variant_wrapper
                    && !config.client_constructors.contains_key(&typ.name)
                    && let Some(ctor) = magnus_variant_wrapper_constructor(typ, &mapper, &core_import)
                {
                    builder.add_item(&prepend_cfg(typ_cfg, ctor));
                }
            } else {
                let generates_default = typ.has_default;
                let has_explicit_impl_default = !typ.fields.is_empty();
                let delegate_deserialize = crate::codegen::conversions::can_generate_conversion(typ, &core_to_binding)
                    && generators::struct_wants_deserialize_delegation(typ, &opaque_type_names_vec, &[]);
                // `gen_struct` renders a struct declaration plus its companion impls as one
                // multi-item block and gates each of them internally with `typ.cfg` -- see its
                // doc comment. A `prepend_cfg` wrap here would only re-gate the first item (the
                // struct declaration already carries its own `#[cfg]`) and stack a redundant,
                // identical attribute onto it. ~keep
                builder.add_item(&classes::gen_struct(
                    typ,
                    &mapper,
                    &opaque_types,
                    &module_name,
                    &core_import,
                    has_explicit_impl_default,
                    &active_trait_bridges,
                    delegate_deserialize,
                    &magnus_type_paths,
                ));
                if generates_default {
                    builder.add_item(&prepend_cfg(
                        typ_cfg,
                        classes::gen_magnus_default_impl(typ, &core_import),
                    ));
                } else if has_explicit_impl_default {
                    let map_fn = |ty: &crate::core::ir::TypeRef| mapper.map_type(ty);
                    if let Some(impl_str) = classes::gen_struct_default_impl_explicit(
                        typ,
                        &map_fn,
                        &opaque_types,
                        &active_trait_bridges,
                        &default_types,
                    ) {
                        builder.add_item(&prepend_cfg(typ_cfg, impl_str));
                    }
                }
                builder.add_item(&prepend_cfg(
                    typ_cfg,
                    classes::gen_struct_methods(
                        typ,
                        &mapper,
                        &opaque_types,
                        &core_import,
                        has_explicit_impl_default,
                        &active_trait_bridges,
                        &generated_default_types,
                    ),
                ));
            }
        }

        for enum_def in &api.enums {
            if !is_reserved_enum(&enum_def.name) && !exclude_types.contains(enum_def.name.as_str()) {
                builder.add_item(&classes::gen_enum_with_module(
                    enum_def,
                    &core_import,
                    Some(enabled_features.as_slice()),
                    &api.types,
                    &module_name,
                ));
                if enum_def.serde_tag.is_none() {
                    let constructors = classes::gen_data_enum_variant_constructors(
                        enum_def,
                        &core_import,
                        Some(enabled_features.as_slice()),
                    );
                    if !constructors.is_empty() {
                        builder.add_item(&constructors);
                    }
                }
            }
        }

        for func in &api.functions {
            if !is_reserved_fn(&func.name) && !exclude_functions.contains(func.name.as_str()) {
                if crate::codegen::generators::trait_bridge::is_trait_bridge_managed_fn(
                    &func.name,
                    &active_trait_bridges,
                ) {
                    continue;
                }
                let bridge_param =
                    crate::backends::magnus::trait_bridge::find_bridge_param(func, &active_trait_bridges);
                if let Some((param_idx, bridge_cfg)) = bridge_param {
                    let item = crate::backends::magnus::trait_bridge::gen_bridge_function(
                        api,
                        func,
                        param_idx,
                        bridge_cfg,
                        &mapper,
                        &opaque_types,
                        &default_types,
                        &core_import,
                    );
                    let item = lock_helpers::lock_bridge(item, api, func, param_idx, &mutex_types, &core_import)?;
                    let item = prepend_cfg(func.cfg.as_deref(), item);
                    builder.add_item(&item);
                } else if let Some((options_param_idx, bridge_cfg)) =
                    crate::backends::magnus::trait_bridge::find_options_field_binding(func, &active_trait_bridges)
                {
                    let param_idx = options_param_idx;
                    let item = crate::backends::magnus::trait_bridge::gen_options_field_bridge_function(
                        api,
                        func,
                        options_param_idx,
                        bridge_cfg,
                        &mapper,
                        &opaque_types,
                        &core_import,
                    );
                    let item = lock_helpers::lock_bridge(item, api, func, param_idx, &mutex_types, &core_import)?;
                    let item = prepend_cfg(func.cfg.as_deref(), item);
                    builder.add_item(&item);
                } else {
                    let item = functions::gen_function(func, &mapper, &opaque_types, &mutex_types, &core_import, api);
                    let item = prepend_cfg(func.cfg.as_deref(), item);
                    builder.add_item(&item);
                    if func.is_async {
                        let item = functions::gen_async_function(
                            func,
                            &mapper,
                            &opaque_types,
                            &mutex_types,
                            &core_import,
                            api,
                        );
                        let item = prepend_cfg(func.cfg.as_deref(), item);
                        builder.add_item(&item);
                    }
                }
            }
        }

        for adapter in &streaming_adapters {
            builder.add_item(&streaming::gen_streaming_module_function(adapter));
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
        }

        for bridge_cfg in &active_trait_bridges {
            if let Some(trait_type) = crate::backends::magnus::trait_bridge::active_bridge_trait(bridge_cfg, api) {
                let bridge_code = crate::backends::magnus::trait_bridge::gen_trait_bridge_with_accessor(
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
                let bridge_debug_count = bridge_code.matches("impl std::fmt::Debug").count();
                if bridge_debug_count != 1 {
                    tracing::error!(
                        "gen_trait_bridge returned {} Debug impls (expected 1) for {}",
                        bridge_debug_count,
                        bridge_cfg.trait_name
                    );
                } else {
                    tracing::debug!(
                        "gen_trait_bridge returned {} Debug impl for {}",
                        bridge_debug_count,
                        bridge_cfg.trait_name
                    );
                }
                builder.add_item(&bridge_code);
            }
        }

        let binding_to_core = crate::codegen::conversions::convertible_types(api);
        let input_types = crate::codegen::conversions::input_type_names(api);
        for typ in api.types.iter().filter(|typ| !typ.is_trait) {
            if typ.is_opaque || exclude_types.contains(typ.name.as_str()) {
                continue;
            }
            let is_strict = crate::codegen::conversions::can_generate_conversion(typ, &binding_to_core);
            let is_relaxed = crate::codegen::conversions::can_generate_conversion(typ, &core_to_binding);
            let typ_cfg = typ.cfg.as_deref();
            if is_strict && input_types.contains(&typ.name) {
                builder.add_item(&prepend_cfg(
                    typ_cfg,
                    classes::gen_from_binding_to_core_filtered(typ, &core_import, &active_trait_bridges),
                ));
            }
            if is_relaxed {
                builder.add_item(&prepend_cfg(
                    typ_cfg,
                    classes::gen_from_core_to_binding_filtered(typ, &core_import, &opaque_types, &active_trait_bridges),
                ));
            }
        }
        let known_type_names: std::collections::HashSet<&str> = api
            .types
            .iter()
            .map(|t| t.name.as_str())
            .chain(api.enums.iter().map(|e| e.name.as_str()))
            .collect();
        let mut absent_named_types: Vec<String> = Vec::new();
        for e in &api.enums {
            for variant in &e.variants {
                for field in &variant.fields {
                    if let crate::core::ir::TypeRef::Named(name) = &field.ty
                        && !known_type_names.contains(name.as_str())
                        && !absent_named_types.contains(name)
                    {
                        absent_named_types.push(name.clone());
                    }
                }
            }
        }

        let magnus_conv_config = crate::codegen::conversions::ConversionConfig {
            binding_enums_have_data: true,
            binding_tuple_form_for_variants: true,
            binding_enum_fields_are_boxed: true,
            // Enum data-variant `Map` fields are collapsed to a JSON `String` DTO field by ~keep
            // `classes::gen_enum::field_type_for_serde_inner`, so their conversions must round-trip ~keep
            // via serde_json rather than `HashMap::into_iter`. Struct `Map` fields keep their native ~keep
            // `HashMap` type (separate `_filtered` conversion path), so this flag is scoped to the ~keep
            // enum-only `magnus_conv_config`. ~keep
            map_flatten_to_string: true,
            exclude_types: &absent_named_types,
            configured_features: Some(enabled_features.as_slice()),
            // `classes::gen_enum` (Magnus's own enum declaration below) now drops a FOREIGN
            // cfg-gated variant this binding's own feature set proves unreachable, so the
            // binding->core catch-all decision must know the declaration can leave a gap-free
            // match on its own -- mirroring NAPI, the only other backend that sets this. Every
            // enum (unit and data alike) reaches both `classes::gen_enum` and this
            // `magnus_conv_config` (`binding_enums_have_data: true` above), so the flag's scope
            // matches exactly. ~keep
            declaration_drops_unreachable_foreign_variants: true,
            ..Default::default()
        };
        for e in &api.enums {
            if exclude_types.contains(e.name.as_str()) {
                continue;
            }
            // An enum whose core definition sits behind a `#[cfg]` needs that same gate on
            // every `impl From<...>` naming its core path, exactly as the struct loop above
            // already does with `typ.cfg`. The enum DECLARATION stays ungated on purpose: it
            // names no core path, and gating it would drag in every `define_class` call in
            // the module initialiser. Without this the conversions reference a core module
            // that a feature-narrowed build of the binding crate does not compile. ~keep
            let enum_cfg = e.cfg.as_deref();
            if input_types.contains(&e.name) && crate::codegen::conversions::can_generate_enum_conversion(e) {
                builder.add_item(&prepend_cfg(
                    enum_cfg,
                    crate::codegen::conversions::gen_enum_from_binding_to_core_cfg(
                        e,
                        &core_import,
                        &magnus_conv_config,
                    ),
                ));
            }
            if crate::codegen::conversions::can_generate_enum_conversion_from_core(e) {
                builder.add_item(&prepend_cfg(
                    enum_cfg,
                    crate::codegen::conversions::gen_enum_from_core_to_binding_cfg(
                        e,
                        &core_import,
                        &magnus_conv_config,
                    ),
                ));
            }
        }

        builder.add_item(&crate::codegen::error_gen::gen_magnus_error_dispatch(api, &core_import));
        for error in &api.errors {
            builder.add_item(&crate::codegen::error_gen::gen_magnus_error_converter(
                error,
                &core_import,
                &module_name,
            ));
            let methods_struct = crate::codegen::error_gen::gen_magnus_error_methods_struct(error, &core_import);
            if !methods_struct.is_empty() {
                builder.add_item(&methods_struct);
            }
        }

        let _adapter_bodies = crate::adapters::build_adapter_bodies(config, Language::Ruby)?;

        for adapter in &streaming_adapters {
            builder.add_item(&streaming::gen_iterator_struct(adapter));
        }

        builder.add_item(&functions::gen_module_init(
            &module_name,
            api,
            config,
            &exclude_functions,
            &exclude_types,
            &streaming_methods_by_owner,
            &streaming_iterator_registrations,
            &streaming_method_registrations,
            &streaming_adapters,
        ));

        let code = crate::codegen::cfg_variants::gate_variant_defaults(builder.build(), &api.enums, &core_import);
        let content = crate::codegen::mandatory_features::widen_feature_gates(&code, config, Language::Ruby);

        let output_dir = resolve_output_dir(
            config.output_paths.get("ruby"),
            &config.name.replace('-', "_"),
            "packages/ruby/ext/{name}_rb/src/",
        );

        // A `[crates.output] ruby = "..."` override can point `output_dir` (this `lib.rs`'s own
        // destination) somewhere `scaffold_ruby_cargo`'s `native/` segment never appears under, so
        // the manifest path is read from `scaffold::ruby_native_manifest_path` -- the same formula
        // that actually wrote it -- rather than derived from `output_dir`. ~keep
        let native_manifest_path = crate::scaffold::ruby_native_manifest_path(config);
        let manifest_path = crate::codegen::cfg::resolve_against_workspace_root(config, &native_manifest_path);
        crate::codegen::cfg::warn_on_undeclared_binding_cfg_features(api, Language::Ruby, &manifest_path);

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
        let _class_names = reserve_ruby_class_names(config, &api.types, &api.enums);
        let mut deduped_api = crate::backends::ir_order::with_sorted_items(api)
            .with_deduped_functions()
            .with_private_accessor_fields();
        // The RBS stub must describe the surface the binding actually registers. Both
        // `generate_bindings` and the module-init emitter drop
        // `[crates.ruby].exclude_functions`, but this stub path read `api.functions`
        // unfiltered -- so an excluded function was absent from `lib.rs` and still declared
        // in `sig/types.rbs`, leaving Steep type-checking against a method that does not
        // exist at runtime.
        let excluded_functions: std::collections::HashSet<&str> = config
            .ruby
            .as_ref()
            .map(|ruby| ruby.exclude_functions.iter().map(String::as_str).collect())
            .unwrap_or_default();
        deduped_api
            .functions
            .retain(|func| !excluded_functions.contains(func.name.as_str()));
        let api = &deduped_api;

        let stubs_config = match config.ruby.as_ref().and_then(|c| c.stubs.as_ref()) {
            Some(s) => s,
            None => return Ok(vec![]),
        };

        let core_import = config.core_import_name();
        let gem_name = config.ruby_gem_name();
        let emit_docstrings = stubs_config.emit_docstrings;

        let streaming_adapters: Vec<_> = config
            .adapters
            .iter()
            .filter(|a| !a.skip_languages.iter().any(|l| l == "ruby"))
            .filter_map(|a| streaming::StreamingAdapter::from_config(a, &get_module_name(&gem_name), &core_import))
            .collect();
        let streaming_return_types: AHashMap<String, String> = streaming_adapters
            .iter()
            .map(|a| (a.name.to_string(), a.item_type.to_string()))
            .collect();

        let client_constructor_types: std::collections::HashSet<&str> =
            config.client_constructors.keys().map(String::as_str).collect();
        let content = crate::backends::magnus::gen_stubs::gen_stubs(
            api,
            config,
            &gem_name,
            emit_docstrings,
            &streaming_return_types,
            &config.trait_bridges_for(Language::Ruby).cloned().collect::<Vec<_>>(),
            &client_constructor_types,
        );

        let stubs_path = resolve_output_dir(
            Some(&stubs_config.output),
            &config.name,
            stubs_config.output.to_string_lossy().as_ref(),
        );

        Ok(vec![GeneratedFile {
            path: PathBuf::from(&stubs_path).join("types.rbs"),
            content,
            generated_header: true,
        }])
    }

    fn generate_service_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        service_api::generate(&crate::backends::ir_order::with_sorted_items(api), config)
    }

    fn generate_public_api(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> anyhow::Result<Vec<GeneratedFile>> {
        let _secrets = crate::codegen::secret_errors::record_secret_bearing_types(api);
        let _class_names = reserve_ruby_class_names(config, &api.types, &api.enums);
        let deduped_api = crate::backends::ir_order::with_sorted_items(api)
            .with_deduped_functions()
            .with_private_accessor_fields();
        let api = &deduped_api;

        let gem_name = config.ruby_gem_name();
        let gem_name_snake = gem_name.replace('-', "_");
        let module_name = get_module_name(&gem_name);
        let ext_name = format!("{}_rb", config.core_crate_dir().replace('-', "_"));

        let mut content = hash::header(CommentStyle::Hash);
        content.push_str(
            crate::backends::magnus::template_env::render(
                "main_rb_wrapper.rb.jinja",
                crate::alef_context! {
                    gem_name_snake => gem_name_snake,
                    module_name => module_name,
                    has_services => !api.services.is_empty(),
                },
            )
            .trim_end_matches('\n'),
        );
        content.push('\n');

        let binding_excluded_names: Vec<String> = api
            .types
            .iter()
            .filter(|t| t.binding_excluded)
            .map(|t| t.name.clone())
            .collect();
        let mut exclude_types: std::collections::HashSet<&str> = config
            .ruby
            .as_ref()
            .map(|c| c.exclude_types.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();
        exclude_types.extend(binding_excluded_names.iter().map(|s| s.as_str()));

        let exclude_functions: std::collections::HashSet<&str> = config
            .ruby
            .as_ref()
            .map(|c| c.exclude_functions.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();

        // NOTE: Enums are NOT included because Magnus backend does not register them as
        let mut public_types = Vec::new();
        for typ in &api.types {
            if !typ.is_trait
                && !typ.is_opaque
                && !exclude_types.contains(typ.name.as_str())
                && !typ.name.ends_with("Update")
                && !typ.name.ends_with("Builder")
            {
                public_types.push(typ.name.clone());
            }
        }
        public_types.sort();

        let mut public_functions = Vec::new();
        for func in &api.functions {
            if !is_reserved_fn(&func.name) && !exclude_functions.contains(func.name.as_str()) {
                public_functions.push(func.name.clone());
            }
        }
        if !config.components.is_empty() {
            public_functions.extend([
                "component_load".to_string(),
                "component_prefetch".to_string(),
                "component_status".to_string(),
                "component_cache_path".to_string(),
            ]);
        }
        public_functions.sort();

        let native_module_name = get_module_name(&api.crate_name);
        let mut native_content = hash::header(CommentStyle::Hash);
        native_content.push_str(
            crate::backends::magnus::template_env::render(
                "native_rb_wrapper.rb.jinja",
                crate::alef_context! {
                    ext_name => ext_name,
                    module_name => module_name,
                    native_module_name => native_module_name,
                    public_types => public_types,
                    public_functions => public_functions,
                },
            )
            .trim_end_matches('\n'),
        );

        let sum_types: Vec<_> = api
            .enums
            .iter()
            .filter(|enum_def| {
                enum_def.serde_tag.is_some()
                    && enum_def.variants.iter().any(|v| !v.fields.is_empty())
                    && !is_native_payload_enum(enum_def)
            })
            .collect();
        for enum_def in &sum_types {
            native_content.push('\n');
            native_content.push_str(&gen_tagged_enum_ruby_classes(enum_def, &module_name, &api.types));
        }

        native_content.push('\n');

        let cargo_version = if api.version.is_empty() {
            "0.0.0".to_string()
        } else {
            api.version.clone()
        };
        let version = crate::core::version::to_rubygems_prerelease(&cargo_version);

        let mut version_content = hash::header(CommentStyle::Hash);
        version_content.push_str(
            crate::backends::magnus::template_env::render(
                "version_rb_wrapper.rb.jinja",
                crate::alef_context! {
                    module_name => module_name,
                    version => version,
                },
            )
            .trim_end_matches('\n'),
        );
        version_content.push('\n');

        let output_dir = resolve_output_dir(config.output_paths.get("ruby_lib"), &config.name, "packages/ruby/lib/");

        let wrapper_spec = config.ruby.as_ref().filter(|ruby| ruby.wrapper_tests).and_then(|_| {
            crate::backends::magnus::wrapper_tests::generate(
                std::path::Path::new(&output_dir),
                &gem_name_snake,
                &module_name,
                &sum_types,
                &api.types,
            )
        });

        let mut files = vec![
            GeneratedFile {
                path: PathBuf::from(&output_dir).join(format!("{gem_name_snake}.rb")),
                content,
                generated_header: false,
            },
            GeneratedFile {
                path: PathBuf::from(&output_dir).join(format!("{gem_name_snake}/native.rb")),
                content: native_content,
                generated_header: false,
            },
            GeneratedFile {
                path: PathBuf::from(&output_dir).join(format!("{gem_name_snake}/version.rb")),
                content: version_content,
                generated_header: false,
            },
        ];
        files.extend(wrapper_spec);
        Ok(files)
    }

    fn build_config(&self) -> Option<BuildConfig> {
        Some(BuildConfig {
            tool: "cargo",
            crate_suffix: "-rb",
            build_dep: BuildDependency::None,
            post_build: vec![],
        })
    }

    /// Ruby sees each registration function as a module function on the crate's module, bound
    /// under the configured name verbatim (`define_module_function` in
    /// `functions::gen_module_init`, which gates on `trait_bridge::active_bridge_trait` plus the
    /// field being set). Ruby needs no case transform because these names are already snake. ~keep
    fn trait_bridge_registration_surface(
        &self,
        api: &ApiSurface,
        config: &ResolvedCrateConfig,
    ) -> Vec<TraitBridgeRegistrationSurface> {
        let module = get_module_name(&api.crate_name);
        let qualified = |configured: &Option<String>| configured.as_deref().map(|name| format!("{module}.{name}"));
        config
            .trait_bridges_for(Language::Ruby)
            .filter(|bridge| crate::backends::magnus::trait_bridge::active_bridge_trait(bridge, api).is_some())
            .filter(|bridge| {
                bridge.register_fn.is_some() || bridge.unregister_fn.is_some() || bridge.clear_fn.is_some()
            })
            .map(|bridge| TraitBridgeRegistrationSurface {
                trait_name: bridge.trait_name.clone(),
                register_symbol: qualified(&bridge.register_fn),
                unregister_symbol: qualified(&bridge.unregister_fn),
                clear_symbol: qualified(&bridge.clear_fn),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod cfg_variant_e2e_tests;

#[cfg(test)]
mod type_cfg_gate_tests;

#[cfg(test)]
mod companion_impl_cfg_census_tests;

mod generated_defaults;

#[cfg(test)]
mod kwarg_default_fallback_tests;

#[cfg(test)]
mod untagged_native_coercion_tests;

#[cfg(test)]
#[path = "default_timeout_pairing_tests.rs"]
mod default_timeout_pairing_tests;

#[cfg(test)]
mod tagged_enum_reconstruction_tests;
