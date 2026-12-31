use super::legacy_params::LegacyParamEnv;
use crate::adapters::AdapterBodies;
use crate::backends::ffi::gen_bindings::functions::{
    gen_cancellable_free_function, gen_cancellable_method_wrapper, gen_free_function, gen_free_function_len_companion,
    gen_free_function_result_presence_wrapper, gen_method_result_presence_wrapper, gen_method_wrapper,
    gen_owned_batch_free_function, gen_owned_free_function, gen_streaming_method_wrapper, is_owned_default_constructor,
    returns_bytes_out_params, returns_c_char, should_skip_method_wrapper,
};
use crate::backends::ffi::gen_bindings::helpers;
use crate::backends::ffi::gen_bindings::helpers::{
    gen_abi_version, gen_ffi_tokio_runtime, gen_free_bytes, gen_free_string, gen_version,
};
use crate::backends::ffi::gen_bindings::last_error::gen_last_error;
use crate::backends::ffi::gen_bindings::lib_setup::{
    build_lib_setup_context, crosses_borrowed_handle_boundary, function_param_bridge_for_visitor_callbacks,
    has_trait_bridge_param, options_field_bridge_for_function, visitor_wrapped_function,
};
use crate::backends::ffi::gen_bindings::types::{
    gen_enum_free, gen_enum_from_i32, gen_enum_from_i32_rs_helper, gen_enum_from_json, gen_enum_to_i32,
    gen_enum_to_json, gen_enum_to_string, gen_field_accessor, gen_field_presence_accessor,
    gen_opaque_static_constructor, gen_type_free, gen_type_from_json, gen_type_new, gen_type_to_json,
    gen_vec_element_accessors, is_static_constructor, method_replaces_from_json,
};
use crate::backends::ffi::type_map::optional_leaf_needs_presence_signal;
use crate::codegen::builder::RustFileBuilder;
use crate::codegen::generators;
use crate::codegen::mut_writeback::reject::FFI;
use crate::core::config::{AdapterPattern, Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, TypeRef};
use heck::ToPascalCase;

fn gen_type_take_factory_bytes(
    typ: &crate::core::ir::TypeDef,
    field: &crate::core::ir::FieldDef,
    prefix: &str,
    core_import: &str,
) -> String {
    crate::backends::ffi::template_env::render(
        "type_take_factory_bytes.jinja",
        crate::alef_context! {
            symbol => crate::codegen::c_consumer::method_symbol(prefix, &typ.name, "alef_take_factory_bytes"),
            qualified => crate::codegen::conversions::core_type_path(typ, core_import),
            field => &field.name,
            core_bytes => field.core_wrapper == crate::core::ir::CoreWrapper::Bytes,
            source_cfg => typ.cfg.as_deref().unwrap_or(""),
        },
    )
}

/// Extracts the `Named` (or `Optional<Named>`) type name a return/param/field position holds,
/// if any. Shared by the enum-pointer-return and enum-pointer-param scans below. ~keep
fn named_type_ref(ty: &TypeRef) -> Option<String> {
    match ty {
        TypeRef::Named(n) => Some(n.clone()),
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::Named(n) => Some(n.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// Whether a field carrying a full `#[serde(skip)]` can still be written through some other FFI
/// entry point, despite the type's only generic constructor (`_from_json`) never reaching it.
///
/// The one such entry point alef currently generates is a
/// `[[crates.trait_bridges]] bind_via = "options_field"` setter (see
/// `gen_bridge_field::gen_options_set_bridge`, wired up below via
/// `TraitBridgeConfig::resolved_options_field`): it writes `options.<field>` directly, bypassing
/// serde entirely. A bridge only counts when both its configured `options_type` AND its
/// resolved field name (`options_field`, falling back to `param_name` when the two differ --
/// see `TraitBridgeConfig::resolved_options_field`) match this exact `(type, field)` pair; a
/// bridge aimed at a different options type, or a different field on the same type, proves
/// nothing about reachability here.
fn serde_skip_field_reachable_via_options_bridge(
    typ_name: &str,
    field_name: &str,
    trait_bridges: &[crate::core::config::TraitBridgeConfig],
) -> bool {
    trait_bridges.iter().any(|bridge| {
        bridge.bind_via == crate::core::config::BridgeBinding::OptionsField
            && bridge.options_type.as_deref() == Some(typ_name)
            && bridge.resolved_options_field() == Some(field_name)
    })
}

/// A field's FFI getter must not be emitted when the field is structurally guaranteed to always
/// read back the same Rust-side default regardless of what a caller supplies: a full
/// `#[serde(skip)]` on a field of a non-opaque, serde-derived type is invisible to
/// `Deserialize`, and `_from_json` -- gated on exactly `!typ.is_opaque && typ.has_serde`
/// elsewhere in this file -- is the ONLY generic FFI constructor such a type gets. Emitting a
/// getter there documents an "owned handle the caller must free" contract
/// (`field_accessor_ownership_lines`) that no caller-supplied JSON payload can ever satisfy.
///
/// The one known escape hatch is a field reachable through an `options_field` trait-bridge
/// setter (`{prefix}_options_set_{field}`), which writes the field directly and bypasses serde
/// -- see `serde_skip_field_reachable_via_options_bridge`. Opaque types are excluded from this
/// check entirely: their constructors are arbitrary Rust methods alef does not model from IR
/// alone, so it cannot prove such a field is unreachable there the way it can for a type whose
/// only construction path IS the generic `_from_json` this backend itself emits.
fn field_getter_is_reachable(
    typ: &crate::core::ir::TypeDef,
    field: &crate::core::ir::FieldDef,
    trait_bridges: &[crate::core::config::TraitBridgeConfig],
) -> bool {
    if !field.serde_skip || typ.is_opaque || !typ.has_serde {
        return true;
    }
    serde_skip_field_reachable_via_options_bridge(&typ.name, &field.name, trait_bridges)
}

pub(super) fn gen_lib_rs(api: &ApiSurface, prefix: &str, config: &ResolvedCrateConfig) -> anyhow::Result<String> {
    let active_trait_bridges: Vec<_> = config
        .trait_bridges_for(crate::core::config::Language::Ffi)
        .cloned()
        .collect();
    let mut builder = RustFileBuilder::new().with_generated_header();
    builder.add_inner_attribute("allow(dead_code, unused_imports, unused_mut, noop_method_call)");
    builder.add_inner_attribute("allow(unsafe_op_in_unsafe_fn, unsafe_attr_outside_unsafe)");
    builder.add_inner_attribute("allow(clippy::let_unit_value, clippy::needless_borrow, clippy::redundant_locals, clippy::unused_unit, clippy::unwrap_or_default, clippy::derivable_impls, clippy::needless_borrows_for_generic_args, clippy::unnecessary_fallible_conversions, clippy::type_complexity, clippy::clone_on_copy, clippy::collapsible_if)");
    builder.add_inner_attribute(
        "allow(clippy::missing_safety_doc, clippy::doc_lazy_continuation, clippy::doc_overindented_list_items)",
    );
    for attribute in crate::codegen::shared::format_crate_attributes(&config.crate_attributes) {
        builder.add_inner_attribute(&attribute);
    }
    if let Some(extra_attribute) =
        crate::codegen::shared::format_extra_clippy_allows(&config.extra_clippy_allows, builder.inner_attributes_text())
    {
        builder.add_inner_attribute(&extra_attribute);
    }

    builder.add_import("std::ffi::{c_char, CStr, CString}");
    builder.add_import("std::cell::RefCell");
    let core_import = config.core_import_name();
    // This binding's own configured feature set, used to decide whether a FOREIGN-owned
    // cfg-gated enum variant is provably unreachable for this binding -- see
    // `codegen::conversions::enum_variant_declaration`, the same authority napi's `gen_enum`
    // consults for its wrapper declaration. ~keep
    let enabled_features = crate::codegen::cfg::enabled_features_for_language(config, Language::Ffi);
    let configured_features_set: std::collections::HashSet<&str> =
        enabled_features.iter().map(String::as_str).collect();

    let lib_setup = build_lib_setup_context(api, config);
    let path_map = &lib_setup.path_map;
    let enum_names = &lib_setup.enum_names;
    let ffi_param_enums = &lib_setup.ffi_param_enums;
    let clone_names = &lib_setup.clone_names;
    let releasable_names = &lib_setup.releasable_names;
    let serde_names = &lib_setup.serde_names;
    // Every declared enum, not just the `Copy` ones: the element accessor's `insert_handle`
    // needs a matching free function, and the backend never emits one for any enum.
    let enum_type_names: ahash::AHashSet<String> = api.enums.iter().map(|e| e.name.clone()).collect();

    let empty_fields_c_types = std::collections::HashMap::new();
    let fields_c_types = lib_setup.fields_c_types.unwrap_or(&empty_fields_c_types);

    for trait_path in generators::collect_trait_imports(api) {
        builder.add_import(&trait_path);
    }

    let has_from_json_types = api
        .types
        .iter()
        .any(|t| !t.is_opaque && !t.fields.iter().any(|f| f.sanitized));
    let has_serde_fields = api.types.iter().any(|t| {
        t.fields.iter().any(|f| {
            matches!(f.ty, crate::core::ir::TypeRef::Json | crate::core::ir::TypeRef::Vec(_) | crate::core::ir::TypeRef::Map(_, _))
                || matches!(&f.ty, crate::core::ir::TypeRef::Optional(inner) if matches!(inner.as_ref(), crate::core::ir::TypeRef::Json | crate::core::ir::TypeRef::Vec(_) | crate::core::ir::TypeRef::Map(_, _)))
        })
    });
    let has_serde_returns = api.types.iter().any(|t| {
        t.methods.iter().any(|m| {
            matches!(m.return_type, crate::core::ir::TypeRef::Json | crate::core::ir::TypeRef::Vec(_) | crate::core::ir::TypeRef::Map(_, _))
                || matches!(&m.return_type, crate::core::ir::TypeRef::Optional(inner) if matches!(inner.as_ref(), crate::core::ir::TypeRef::Json | crate::core::ir::TypeRef::Vec(_) | crate::core::ir::TypeRef::Map(_, _)))
        })
    }) || api.functions.iter().any(|f| {
        matches!(f.return_type, crate::core::ir::TypeRef::Json | crate::core::ir::TypeRef::Vec(_) | crate::core::ir::TypeRef::Map(_, _))
            || matches!(&f.return_type, crate::core::ir::TypeRef::Optional(inner) if matches!(inner.as_ref(), crate::core::ir::TypeRef::Json | crate::core::ir::TypeRef::Vec(_) | crate::core::ir::TypeRef::Map(_, _)))
    });
    if has_from_json_types || has_serde_fields || has_serde_returns {
        builder.add_import("serde_json");
    }

    let custom_mods = config.custom_modules.for_language(Language::Ffi);
    for module in custom_mods {
        builder.add_item(&format!("pub mod {module};"));
    }

    if !api.services.is_empty() {
        builder.add_item("pub mod service;");
    }

    builder.add_item(&gen_last_error(api, prefix, &core_import));

    builder.add_item(&crate::backends::ffi::template_env::render(
        "handle_registry.rs.jinja",
        crate::alef_context! {},
    ));

    builder.add_item(&gen_free_string(prefix));

    let has_bytes_results = api
        .functions
        .iter()
        .any(|function| returns_bytes_out_params(&function.return_type))
        || api.types.iter().any(|typ| {
            typ.methods
                .iter()
                .any(|method| returns_bytes_out_params(&method.return_type))
        });
    if has_bytes_results
        || api
            .types
            .iter()
            .any(|typ| crate::codegen::shared::split_bytes_factory_field(typ, api, prefix).is_some())
    {
        builder.add_item(&gen_free_bytes(prefix));
    }

    builder.add_item(&gen_version(prefix));
    if let Some(version) = config.ffi_abi_version() {
        builder.add_item(&gen_abi_version(prefix, version));
    }

    if !config.components.is_empty() {
        builder.add_item(&super::components::gen_component_manager(api, prefix, config)?);
    }

    let adapter_bodies: AdapterBodies =
        crate::adapters::build_adapter_bodies(config, Language::Ffi).unwrap_or_default();

    let has_streaming_adapters = config
        .adapters
        .iter()
        .any(|a| matches!(a.pattern, AdapterPattern::Streaming));
    if has_streaming_adapters {
        builder.add_item(&format!(
            "/// Callback invoked for each streamed chunk.\n\
             /// `chunk_json` is a JSON-encoded chunk; `user_data` is forwarded from the caller.\n\
             pub type {}StreamCallback =\n    \
             unsafe extern \"C\" fn(chunk_json: *const std::ffi::c_char, user_data: *mut std::ffi::c_void);",
            prefix.to_pascal_case()
        ));

        for adapter in config
            .adapters
            .iter()
            .filter(|a| matches!(a.pattern, AdapterPattern::Streaming))
        {
            let Some(owner_type) = adapter.owner_type.as_deref() else {
                continue;
            };
            let Some(item_type) = adapter.item_type.as_deref() else {
                continue;
            };
            let Some(request_type) = adapter.request_type.as_deref() else {
                continue;
            };
            builder.add_item(&helpers::gen_stream_handle_functions(
                prefix,
                owner_type,
                &adapter.name,
                &adapter.core_path,
                item_type,
                request_type,
                &core_import,
                releasable_names.contains(owner_type),
            )?);
        }
    }

    for enum_def in &api.enums {
        if ffi_param_enums.contains(&enum_def.name)
            && crate::codegen::conversions::can_generate_enum_conversion(enum_def)
        {
            builder.add_item(&gen_enum_from_i32_rs_helper(enum_def, &core_import, &api.crate_name));
        }
    }

    let ffi_capsule_types: std::collections::HashMap<String, crate::core::config::FfiCapsuleTypeConfig> =
        config.ffi.as_ref().map(|c| c.capsule_types.clone()).unwrap_or_default();

    let mut ffi_exclude_types: ahash::AHashSet<&str> = config
        .ffi
        .as_ref()
        .map(|c| c.exclude_types.iter().map(|s| s.as_str()).collect())
        .unwrap_or_default();
    ffi_exclude_types.extend(api.types.iter().filter(|t| t.binding_excluded).map(|t| t.name.as_str()));
    let capsule_used_as_opaque: ahash::AHashSet<&str> = api
        .types
        .iter()
        .flat_map(|t| t.methods.iter())
        .filter_map(|m| match &m.return_type {
            crate::core::ir::TypeRef::Named(name) if ffi_capsule_types.contains_key(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    ffi_exclude_types.extend(
        ffi_capsule_types
            .keys()
            .map(|s| s.as_str())
            .filter(|name| !capsule_used_as_opaque.contains(name)),
    );
    let exclude_generic_opaques: ahash::AHashSet<&str> = config
        .opaque_types
        .iter()
        .filter(|(_, path)| path.contains('<'))
        .map(|(name, _)| name.as_str())
        .collect();
    ffi_exclude_types.extend(exclude_generic_opaques);
    let borrowed_handle_types: ahash::AHashSet<String> = api
        .types
        .iter()
        .filter(|typ| typ.has_lifetime_params)
        .map(|typ| typ.name.clone())
        .collect();

    for typ in api
        .types
        .iter()
        .filter(|typ| !typ.is_trait && !ffi_exclude_types.contains(typ.name.as_str()))
    {
        if !typ.is_opaque && typ.has_serde {
            // A `from_json` method whose wrapper is emitted below takes this symbol. ~keep
            let own_from_json = typ.methods.iter().find(|method| {
                method.name == "from_json"
                    && !config.exclude.methods.contains(&format!("{}.from_json", typ.name))
                    && !method
                        .params
                        .iter()
                        .any(|param| crosses_borrowed_handle_boundary(&param.ty, &borrowed_handle_types))
                    && !should_skip_method_wrapper(method, typ, path_map, &ahash::AHashSet::default())
            });
            match own_from_json {
                Some(method) => method_replaces_from_json(typ, method, prefix)?,
                None => builder.add_item(&gen_type_from_json(typ, prefix, &core_import)),
            }
            let has_to_json_method = typ.methods.iter().any(|m| m.name == "to_json");
            if !typ.name.ends_with("Update") && !has_to_json_method {
                builder.add_item(&gen_type_to_json(typ, prefix, &core_import));
            }
        }
        if let Some(field) = crate::codegen::shared::split_bytes_factory_field(typ, api, prefix) {
            builder.add_item(&gen_type_take_factory_bytes(typ, field, prefix, &core_import));
        }
        builder.add_item(&gen_type_free(typ, prefix, &core_import));

        // Client constructor — emit #[no_mangle] extern "C" fn {prefix}_{snake}_new(...)
        if let Some(ctor) = config.client_constructors.get(&typ.name) {
            let source_path = if core_import.is_empty() {
                typ.name.clone()
            } else {
                format!("{}::{}", core_import, typ.name)
            };
            let params_str = ctor
                .params
                .iter()
                .map(|p| format!("{}: {}", p.name, p.ty))
                .collect::<Vec<_>>()
                .join(", ");
            let body = ctor
                .body
                .replace("{type_name}", &typ.name)
                .replace("{source_path}", &source_path);
            let err_ty = ctor.error_type.as_deref().unwrap_or("String");
            builder.add_item(&gen_type_new(typ, prefix, &core_import, &params_str, &body, err_ty));
        }

        let mut emitted_field_names: ahash::AHashSet<&str> = ahash::AHashSet::default();
        for field in &typ.fields {
            if !field.sanitized
                && !field.binding_excluded
                && !crosses_borrowed_handle_boundary(&field.ty, &borrowed_handle_types)
                && field_getter_is_reachable(typ, field, &active_trait_bridges)
            {
                emitted_field_names.insert(field.name.as_str());
                builder.add_item(&gen_field_accessor(
                    typ,
                    field,
                    prefix,
                    &core_import,
                    path_map,
                    enum_names,
                    clone_names,
                    fields_c_types,
                )?);
                // A `has_<field>` companion is required whenever the field's own getter has no
                // null representation to signal `None` -- see
                // `optional_leaf_needs_presence_signal` for exactly which shapes collapse.
                if field.optional && optional_leaf_needs_presence_signal(&field.ty) {
                    builder.add_item(&gen_field_presence_accessor(typ, field, prefix, &core_import));
                }
                if let Some(accessor) = gen_vec_element_accessors(
                    typ,
                    field,
                    prefix,
                    &core_import,
                    path_map,
                    clone_names,
                    &enum_type_names,
                ) {
                    builder.add_item(&accessor);
                }
            }
        }

        // A wrapper is emitted whatever types its parameters name, so none is excluded here. ~keep
        let reject_writes = |method| FFI.reject_method(api, config, typ, method, |_| false);
        let ffi_exclude_methods: ahash::AHashSet<String> = config.exclude.methods.iter().cloned().collect();
        if typ.is_opaque {
            for method in &typ.methods {
                if is_static_constructor(method, &typ.name)
                    && !ffi_exclude_methods.contains(&format!("{}.{}", typ.name, method.name))
                {
                    reject_writes(method)?;
                    let variants: &[bool] = if method.is_async { &[false, true] } else { &[false] };
                    for &cancellable in variants {
                        builder.add_item(&gen_opaque_static_constructor(
                            typ,
                            method,
                            prefix,
                            &core_import,
                            path_map,
                            ffi_param_enums,
                            cancellable,
                        ));
                    }
                }
            }
        }

        for method in &typ.methods {
            let method_key = format!("{}.{}", typ.name, method.name);
            if ffi_exclude_methods.contains(&method_key) {
                continue;
            }
            let returns_owned_self = is_owned_default_constructor(method, typ)
                || (!method.returns_ref
                    && matches!(&method.return_type, crate::core::ir::TypeRef::Named(name) if name == &typ.name));
            if (!returns_owned_self && crosses_borrowed_handle_boundary(&method.return_type, &borrowed_handle_types))
                || method
                    .params
                    .iter()
                    .any(|parameter| crosses_borrowed_handle_boundary(&parameter.ty, &borrowed_handle_types))
            {
                continue;
            }

            if should_skip_method_wrapper(method, typ, path_map, &emitted_field_names) {
                continue;
            }
            reject_writes(method)?;

            let streaming_adapter = config.adapters.iter().find(|a| {
                matches!(a.pattern, AdapterPattern::Streaming)
                    && a.owner_type.as_deref() == Some(typ.name.as_str())
                    && a.name == method.name
            });
            if let Some(adapter) = streaming_adapter {
                let adapter_key = format!("{}.{}", typ.name, adapter.name);
                if let Some(body) = adapter_bodies.get(&adapter_key) {
                    builder.add_item(&gen_streaming_method_wrapper(typ, method, prefix, &core_import, body));
                    continue;
                }
            }
            if !method.sanitized {
                let item = format!("{}::{}", typ.name, method.name);
                reject_moved_params(api, config, ffi_param_enums, &item, &method.params)?;
            }
            builder.add_item(&gen_method_wrapper(
                typ,
                method,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
                serde_names,
                releasable_names,
            ));
            if let Some(cancellable) = gen_cancellable_method_wrapper(
                typ,
                method,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
                serde_names,
                releasable_names,
            ) {
                builder.add_item(&cancellable);
            }
            if let Some(presence) = gen_method_result_presence_wrapper(
                typ,
                method,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
                releasable_names,
                false,
            ) {
                builder.add_item(&presence);
            }
            if method.is_async
                && let Some(presence) = gen_method_result_presence_wrapper(
                    typ,
                    method,
                    prefix,
                    &core_import,
                    path_map,
                    ffi_param_enums,
                    releasable_names,
                    true,
                )
            {
                builder.add_item(&presence);
            }
        }
    }

    for enum_def in &api.enums {
        if crate::codegen::conversions::can_generate_enum_conversion(enum_def) {
            // `&api.crate_name`, not `&core_import`: matches `gen_enum_from_i32_rs_helper`'s own
            // `host_crate_name` argument a few lines above, so the two agree about which variants
            // are host- vs foreign-owned for the identical enum.
            builder.add_item(&gen_enum_from_i32(
                enum_def,
                prefix,
                &api.crate_name,
                Some(&configured_features_set),
            ));
            builder.add_item(&gen_enum_to_i32(
                enum_def,
                prefix,
                &api.crate_name,
                Some(&configured_features_set),
            ));
        }
    }

    {
        let ffi_exclude_set: ahash::AHashSet<&str> = config
            .ffi
            .as_ref()
            .map(|c| c.exclude_functions.iter().map(|s| s.as_str()).collect())
            .unwrap_or_default();

        let mut enum_pointer_return: ahash::AHashSet<String> = ahash::AHashSet::new();
        for func in &api.functions {
            if ffi_exclude_set.contains(func.name.as_str()) {
                continue;
            }
            if let Some(name) = named_type_ref(&func.return_type)
                && api.enums.iter().any(|e| e.name == name)
            {
                enum_pointer_return.insert(name);
            }
        }
        for typ in api.types.iter().filter(|t| !t.is_trait) {
            for method in &typ.methods {
                if let Some(name) = named_type_ref(&method.return_type)
                    && api.enums.iter().any(|e| e.name == name)
                {
                    enum_pointer_return.insert(name);
                }
            }
            for field in &typ.fields {
                if field.binding_excluded {
                    continue;
                }
                if let Some(name) = named_type_ref(&field.ty)
                    && api.enums.iter().any(|e| e.name == name)
                {
                    enum_pointer_return.insert(name);
                }
            }
        }

        for adapter in &config.adapters {
            if !matches!(adapter.pattern, AdapterPattern::Streaming) {
                continue;
            }
            let Some(item_type) = adapter.item_type.as_deref() else {
                continue;
            };
            if api.enums.iter().any(|e| e.name == item_type) {
                enum_pointer_return.insert(item_type.to_string());
            }
        }

        // `enum_pointer_param` must walk every parameter position an enum can occupy, not just
        // free functions: `enum_pointer_return` above already does that (functions, methods,
        // fields), but this set previously covered only `api.functions[].params`. A
        // data-carrying enum reached solely through a `TypeDef::methods[].params` position (no
        // free function ever consumed it) got no `_from_json`, even though the C# backend
        // declares the DllImport for any `has_serde` parameter-position enum regardless of
        // whether a free function or a method carries it.
        //
        // Fieldless `is_copy` enums must stay excluded from this set: they cross the C ABI as a
        // scalar `int32_t` (`ffi::type_map::scalar_c_abi_named_types`), and the FFI deliberately
        // gives them `from_i32`/`from_str` instead, never a handle-returning `from_json`. Without
        // this filter, broadening the scan to method params would resurrect the symbol the C#
        // fix in scalar_c_abi_named_types's callers (task #48) had to work around: an
        // `EntryPointNotFoundException`-shaped export that no caller expects. ~keep
        // A `Copy` enum carrying data is not among them: it is built from JSON like any data enum. ~keep
        let scalar_named_enums: ahash::AHashSet<String> = crate::backends::ffi::type_map::scalar_c_abi_named_types(api)
            .intersection(&crate::backends::ffi::type_map::scalar_c_abi_param_named_types(api))
            .cloned()
            .collect();
        let mut enum_pointer_param: ahash::AHashSet<String> = ahash::AHashSet::new();
        for func in &api.functions {
            if ffi_exclude_set.contains(func.name.as_str()) {
                continue;
            }
            for param in &func.params {
                if let Some(name) = named_type_ref(&param.ty)
                    && api.enums.iter().any(|e| e.name == name)
                    && !scalar_named_enums.contains(&name)
                {
                    enum_pointer_param.insert(name);
                }
            }
        }
        for typ in api.types.iter().filter(|t| !t.is_trait) {
            for method in &typ.methods {
                for param in &method.params {
                    if let Some(name) = named_type_ref(&param.ty)
                        && api.enums.iter().any(|e| e.name == name)
                        && !scalar_named_enums.contains(&name)
                    {
                        enum_pointer_param.insert(name);
                    }
                }
            }
        }

        let mut emitted_enum_free: ahash::AHashSet<String> = ahash::AHashSet::new();
        for enum_def in &api.enums {
            let needs_free = enum_pointer_return.contains(&enum_def.name);
            let needs_from_json = enum_pointer_param.contains(&enum_def.name);
            let has_serde = enum_def.has_serde;

            if needs_free && emitted_enum_free.insert(enum_def.name.clone()) {
                builder.add_item(&gen_enum_free(enum_def, prefix, &core_import));
                if has_serde {
                    builder.add_item(&gen_enum_to_json(enum_def, prefix, &core_import));
                    if crate::codegen::conversions::can_generate_enum_conversion(enum_def) {
                        builder.add_item(&gen_enum_to_string(enum_def, prefix, &core_import));
                    }
                }
            }
            if needs_from_json && has_serde {
                let from_json_key = format!("{}_from_json", enum_def.name);
                if emitted_enum_free.insert(from_json_key) {
                    builder.add_item(&gen_enum_from_json(enum_def, prefix, &core_import));
                }
                if emitted_enum_free.insert(enum_def.name.clone()) {
                    builder.add_item(&gen_enum_free(enum_def, prefix, &core_import));
                }
            }
        }
    }

    let has_async_functions =
        api.functions.iter().any(|f| f.is_async) || api.types.iter().any(|t| t.methods.iter().any(|m| m.is_async));
    // A stream handle drives the shared runtime too, so a crate with streaming adapters but no
    // async unary call still needs the helper.
    let has_async_entrypoints = api.services.iter().any(|s| s.entrypoints.iter().any(|e| e.is_async));
    if has_async_functions || has_streaming_adapters || has_async_entrypoints {
        builder.add_item(&gen_ffi_tokio_runtime());
    }
    if has_async_functions || has_streaming_adapters {
        builder.add_item(&helpers::gen_ffi_cancel_token(prefix));
    }

    let visitor_callbacks_enabled = config.ffi.as_ref().is_some_and(|f| f.visitor_callbacks);

    // Every options-field emission below reads this ONE list. It is filtered by
    // `targets_ffi` here, at the single point where the FFI backend decides the bridge exists
    // at all: before alef #476 the flag, the per-function wrapper and the
    // `{prefix}_options_set_{field}` setter each scanned `config.trait_bridges` unfiltered
    // while only the bridge struct itself honoured `exclude_languages`, so `exclude_languages
    // = ["c"]` emitted a setter calling a `{Prefix}{Trait}Bridge` no pass ever wrote -- and
    // that breaks every backend linked through FFI, not just C. ~keep
    let ffi_options_field_bridges: Vec<&crate::core::config::TraitBridgeConfig> = active_trait_bridges
        .iter()
        .filter(|b| b.bind_via == crate::core::config::BridgeBinding::OptionsField)
        .collect();
    let has_options_field_bridge = !ffi_options_field_bridges.is_empty();

    let ffi_exclude_functions: ahash::AHashSet<String> = config
        .ffi
        .as_ref()
        .map(|c| c.exclude_functions.iter().cloned().collect())
        .unwrap_or_default();

    // `#[cfg(feature = "X")]` plus a stub fallback under
    // `#[cfg(all(feature = "X-presets", not(feature = "X")))]`) are collapsed locally for the
    let ffi_functions = crate::backends::ffi::gen_bindings::functions::dedup_same_name_functions(&api.functions);
    let wrapped_function = (visitor_callbacks_enabled && !has_options_field_bridge)
        .then(|| visitor_wrapped_function(api, &active_trait_bridges, &ffi_exclude_functions))
        .flatten();
    for func in &ffi_functions {
        if ffi_exclude_functions.contains(&func.name) {
            continue;
        }
        let reject_writes = || FFI.reject_function(api, config, func, |_| false);
        if wrapped_function == Some(func.name.as_str()) {
            reject_writes()?;
            continue;
        }
        let returns_owned_borrowed_handle = !func.returns_ref
            && matches!(&func.return_type, crate::core::ir::TypeRef::Named(name) if borrowed_handle_types.contains(name));
        if (!returns_owned_borrowed_handle
            && crosses_borrowed_handle_boundary(&func.return_type, &borrowed_handle_types))
            || func
                .params
                .iter()
                .any(|parameter| crosses_borrowed_handle_boundary(&parameter.ty, &borrowed_handle_types))
        {
            continue;
        }
        if crate::codegen::generators::trait_bridge::is_trait_bridge_managed_fn(&func.name, &active_trait_bridges) {
            continue;
        }
        if visitor_callbacks_enabled && func.sanitized && has_trait_bridge_param(func, &active_trait_bridges) {
            continue;
        }
        reject_writes()?;
        if has_options_field_bridge
            && let Some((options_param, options_type_name)) =
                options_field_bridge_for_function(func, ffi_options_field_bridges.iter().copied())
            && let Some(wrapper) = crate::backends::ffi::gen_bridge_field::gen_function_with_options_field_bridge(
                prefix,
                &core_import,
                func,
                options_param,
                options_type_name,
                false,
            )
        {
            builder.add_item(&wrapper);
            if let Some(cancellable) = crate::backends::ffi::gen_bridge_field::gen_function_with_options_field_bridge(
                prefix,
                &core_import,
                func,
                options_param,
                options_type_name,
                true,
            ) {
                builder.add_item(&cancellable);
            }
            continue;
        }
        let capsule_cfg = if matches!(func.return_type, crate::core::ir::TypeRef::Named(_)) {
            super::capsule::capsule_return_name(func, &ffi_capsule_types).and_then(|name| ffi_capsule_types.get(name))
        } else {
            None
        };
        if !func.sanitized {
            reject_moved_params(api, config, ffi_param_enums, &func.name, &func.params)?;
        }
        builder.add_item(&gen_free_function(
            func,
            prefix,
            &core_import,
            path_map,
            ffi_param_enums,
            serde_names,
            releasable_names,
            capsule_cfg,
            returns_owned_borrowed_handle,
        ));
        if let Some(param) = crate::codegen::shared::split_bytes_owned_param(func, api, prefix) {
            builder.add_item(&gen_owned_free_function(
                func,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
                serde_names,
                releasable_names,
                capsule_cfg,
                returns_owned_borrowed_handle,
                &param.name,
            ));
        } else if let Some(param) = crate::codegen::shared::split_bytes_batch_param(func, api, prefix) {
            builder.add_item(&gen_owned_batch_free_function(
                func,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
                serde_names,
                releasable_names,
                capsule_cfg,
                returns_owned_borrowed_handle,
                &param.name,
            ));
        }
        let owned = crate::codegen::shared::split_bytes_owned_param(func, api, prefix).map(|param| &param.name);
        let owned_batch = crate::codegen::shared::split_bytes_batch_param(func, api, prefix)
            .filter(|_| owned.is_none())
            .map(|param| &param.name);
        // The primary export and, when it has one, its `_owned` companion each get a sibling. ~keep
        let companion = (owned.is_some() || owned_batch.is_some()).then_some((owned, owned_batch));
        for (owned, owned_batch) in std::iter::once((None, None)).chain(companion) {
            if let Some(cancellable) = gen_cancellable_free_function(
                func,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
                serde_names,
                releasable_names,
                capsule_cfg,
                returns_owned_borrowed_handle,
                owned.map(String::as_str),
                owned_batch.map(String::as_str),
            ) {
                builder.add_item(&cancellable);
            }
        }
        if returns_c_char(&func.return_type) {
            builder.add_item(&gen_free_function_len_companion(
                func,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
            ));
        }
        if let Some(presence) = gen_free_function_result_presence_wrapper(
            func,
            prefix,
            &core_import,
            path_map,
            ffi_param_enums,
            releasable_names,
            false,
        ) {
            builder.add_item(&presence);
        }
        if func.is_async
            && let Some(presence) = gen_free_function_result_presence_wrapper(
                func,
                prefix,
                &core_import,
                path_map,
                ffi_param_enums,
                releasable_names,
                true,
            )
        {
            builder.add_item(&presence);
        }
    }

    if has_options_field_bridge {
        let type_paths: std::collections::HashMap<String, String> =
            path_map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();

        let trait_map: ahash::AHashMap<&str, &crate::core::ir::TypeDef> = api
            .types
            .iter()
            .filter(|t| t.is_trait)
            .map(|t| (t.name.as_str(), t))
            .collect();

        for bridge_cfg in &ffi_options_field_bridges {
            let Some(trait_def) = trait_map.get(bridge_cfg.trait_name.as_str()) else {
                continue;
            };
            let Some(options_type_name) = bridge_cfg.options_type.as_deref() else {
                continue;
            };
            let Some(field_name) = bridge_cfg.resolved_options_field() else {
                continue;
            };

            builder.add_item(&crate::backends::ffi::gen_bridge_field::gen_options_set_bridge(
                prefix,
                &core_import,
                trait_def,
                &type_paths,
                crate::backends::ffi::gen_bridge_field::OptionsFieldBridgeTarget {
                    field_name,
                    options_type_name,
                    use_callbacks_visitor: visitor_callbacks_enabled,
                },
            ));
        }

        if visitor_callbacks_enabled {
            let visitor_trait_def = ffi_options_field_bridges.iter().copied().find_map(|b| {
                trait_map
                    .get(b.trait_name.as_str())
                    .copied()
                    .map(|trait_def| (trait_def, b))
            });
            if let Some((vtd, bridge_cfg)) = visitor_trait_def {
                crate::backends::ffi::gen_visitor::validate_visitor_config(api, bridge_cfg)?;
                let visitor = crate::backends::ffi::gen_visitor::gen_visitor_bindings_with_api(
                    prefix,
                    &core_import,
                    vtd,
                    Some(bridge_cfg),
                    None,
                    Some(api),
                    false,
                );
                // The setters above name the visitor type, so skipping it would not compile. ~keep
                anyhow::ensure!(
                    !visitor.is_empty(),
                    "[crates.ffi] visitor_callbacks = true, but no visitor can be generated for trait bridge `{}`: \
                     it needs a context_type and result_type that exist, an options_type, and a method that takes \
                     the context and returns the result",
                    bridge_cfg.trait_name
                );
                builder.add_item(&visitor);
            } else {
                tracing::warn!(
                    "gen_visitor_bindings(ffi): visitor_callbacks=true but no OptionsField trait found in IR, skipping visitor callbacks"
                );
            }
        }
    } else if visitor_callbacks_enabled {
        let configured_bridge =
            function_param_bridge_for_visitor_callbacks(api, &active_trait_bridges, &ffi_exclude_functions);
        if let Some((bridge_cfg, visitor_function)) = configured_bridge {
            let visitor_trait_def = api.types.iter().find(|t| t.is_trait && t.name == bridge_cfg.trait_name);
            if let Some(vtd) = visitor_trait_def {
                // No setter names the visitor here, so a skipped one still compiles. ~keep
                if let Err(error) = crate::backends::ffi::gen_visitor::validate_visitor_config(api, bridge_cfg) {
                    tracing::warn!("gen_visitor_bindings(ffi): skipping visitor callbacks: {error:#}");
                }
                anyhow::ensure!(
                    matches!(
                        visitor_function.return_type,
                        crate::core::ir::TypeRef::String | crate::core::ir::TypeRef::Named(_)
                    ) && visitor_function.error_type.is_some()
                        && !visitor_function.is_async,
                    "the C ABI wraps a visitor function only when it is synchronous and returns \
                     `Result<String, _>` or a `Result` of a named type: add `{}` to `[crates.ffi] exclude_functions`",
                    visitor_function.name
                );
                let env = LegacyParamEnv {
                    path_map,
                    enum_names: ffi_param_enums,
                    clone_types: releasable_names,
                };
                builder.add_item(&crate::backends::ffi::gen_visitor::gen_convert_no_visitor(
                    prefix,
                    &core_import,
                    Some(bridge_cfg),
                    Some(visitor_function),
                    &env,
                ));
                builder.add_item(&crate::backends::ffi::gen_visitor::gen_visitor_bindings_with_api(
                    prefix,
                    &core_import,
                    vtd,
                    Some(bridge_cfg),
                    Some((visitor_function, &env)),
                    Some(api),
                    true,
                ));
            } else {
                tracing::warn!(
                    "gen_visitor_bindings(ffi): visitor_callbacks=true but configured trait `{}` is not present in IR, skipping visitor callbacks",
                    bridge_cfg.trait_name
                );
            }
        } else {
            tracing::warn!(
                "gen_visitor_bindings(ffi): visitor_callbacks=true but no FunctionParam trait bridge matched a public function, skipping visitor callbacks"
            );
        }
    }

    for error in &api.errors {
        let methods_code = crate::codegen::error_gen::gen_ffi_error_methods(error, &core_import, prefix);
        if !methods_code.is_empty() {
            builder.add_item(&methods_code);
        }
    }

    if !active_trait_bridges.is_empty() {
        builder.add_import("std::ffi::c_void");
        builder.add_import("std::sync::Arc");

        builder.add_item(&crate::backends::ffi::trait_bridge::gen_ffi_set_out_error_helper());

        let trait_map: ahash::AHashMap<&str, &crate::core::ir::TypeDef> = api
            .types
            .iter()
            .filter(|t| t.is_trait)
            .map(|t| (t.name.as_str(), t))
            .collect();

        let error_type_name = config.error_type_name();
        let plugin_error_constructor = config.ffi_plugin_error_constructor();
        for bridge_cfg in &active_trait_bridges {
            if !crate::backends::ffi::trait_bridge::emits_bridge_vtable(bridge_cfg, visitor_callbacks_enabled) {
                continue;
            }
            if let Some(trait_def) = trait_map.get(bridge_cfg.trait_name.as_str()) {
                let bridge_code = crate::backends::ffi::trait_bridge::gen_trait_bridge(
                    trait_def,
                    bridge_cfg,
                    prefix,
                    &core_import,
                    &error_type_name,
                    &config.trait_bridge_error_constructor_without_source(&bridge_cfg.trait_name),
                    plugin_error_constructor.as_deref(),
                    api,
                );
                builder.add_item(&bridge_code);

                if bridge_cfg.bind_via == crate::core::config::BridgeBinding::OptionsField {
                    let pascal_prefix = prefix.to_pascal_case();
                    builder.add_item(&crate::backends::ffi::trait_bridge::gen_bridge_new_free(
                        prefix,
                        &pascal_prefix,
                        &bridge_cfg.trait_name,
                    ));
                }
            }
        }
    }

    // This is the authoritative opaque-handle ABI artifact: `handle_registry.rs.jinja` defines
    // the representation every other backend hand-copies. Stamped here, inside the backend, so
    // the marker is part of the file body the pipeline's `finalize_hashes` pass later hashes —
    // stamping after `inject_hash_line` would make every stamped file read as stale. ~keep
    let mut content = builder.build();
    crate::codegen::core_cancellation::apply(&mut content, &ffi_functions, config, |name| {
        ffi_exclude_functions.contains(name)
    })?;
    Ok(crate::core::hash::inject_stamp_line(
        &content,
        crate::core::hash::HANDLE_ABI_STAMP_KEY,
        crate::core::template_versions::abi::HANDLE_ABI_VERSION,
    ))
}

/// A handle parameter taken by value is cloned out of the registry, which a type without `Clone`
/// cannot do: fail here instead of emitting a wrapper that does not compile.
fn reject_moved_params(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    discriminant_enums: &ahash::AHashSet<String>,
    item: &str,
    params: &[crate::core::ir::ParamDef],
) -> anyhow::Result<()> {
    for param in params.iter().filter(|param| !param.is_ref && !param.is_mut) {
        let name = match &param.ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            ty => ty,
        };
        let TypeRef::Named(name) = name else { continue };
        if discriminant_enums.contains(name) {
            continue;
        }
        let moved_enum = api.enums.iter().any(|e| &e.name == name && !e.is_clone && !e.is_copy);
        // Whether a configured opaque type or a bridge alias is `Clone` is not in the IR. ~keep
        let moved_struct = !config.opaque_types.contains_key(name)
            && !config
                .trait_bridges_for(Language::Ffi)
                .any(|bridge| bridge.type_alias.as_ref() == Some(name))
            && api
                .types
                .iter()
                .any(|t| &t.name == name && !t.is_clone && !t.is_copy && !t.is_trait && !t.binding_excluded);
        anyhow::ensure!(
            !(moved_enum || moved_struct),
            "the C ABI cannot pass `{name}` by value to `{item}`: derive `Clone` for `{name}`, \
             take `&{name}`, or add `{item}` to `[crates.ffi] exclude_functions`"
        );
    }
    Ok(())
}
