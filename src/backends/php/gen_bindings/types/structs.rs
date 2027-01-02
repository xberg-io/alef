use crate::adapters::AdapterBodies;
use crate::backends::php::type_map::PhpMapper;
use crate::codegen::builder::ImplBuilder;
use crate::codegen::generators::{self, RustBindingConfig};
use crate::codegen::shared::partition_methods;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ApiSurface, EnumDef, FieldDef, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};
use heck::ToPascalCase;

use super::super::functions::{
    gen_async_instance_method, gen_async_static_method, gen_instance_method, gen_instance_method_non_opaque,
    gen_static_method,
};
use super::enums::ty_references_untagged_data_enum;

mod constructor_defaults;
mod constructor_init;
mod getters;
mod methods_entry;
mod view_caches;
mod wire_aliases;
pub(crate) use constructor_init::{php_binding_keeps_field, php_constructor_param_name, php_property_name};
pub(super) use getters::JSON_TEXT_EXPR;
use getters::{add_php_getter, php_bytes_getter};
pub(crate) use methods_entry::gen_struct_methods;
pub(crate) use methods_entry::gen_struct_methods_configured;
#[allow(unused_imports)]
pub use methods_entry::gen_struct_methods_with_exclude;
pub(crate) use view_caches::{ViewCache, clone_impl, inject_view_cache_fields, insert_initializers, view_caches};

mod scalar;
pub use scalar::is_php_prop_scalar;
use scalar::is_php_prop_scalar_with_enums;

mod constructor_param;

pub use constructor_param::php_field_can_be_constructor_param;

pub(crate) fn php_omitted_legacy_extension(typ: &TypeDef, field: &FieldDef, enums: &AHashSet<String>) -> bool {
    typ.has_default
        && typ.is_constructor_extension(field)
        && (field.optional || matches!(field.ty, TypeRef::Optional(_)))
        && matches!(
            field.typed_default,
            Some(crate::core::ir::DefaultValue::Empty | crate::core::ir::DefaultValue::None)
        )
        && !is_php_prop_scalar(&field.ty, enums)
}

/// Optionality that may reorder parameters without changing a serde-defaulted field's legacy slot. ~keep
pub(crate) fn php_field_base_constructor_optional(typ: &TypeDef, field: &FieldDef, serde_available: bool) -> bool {
    field.optional
        || typ.constructor_extension_value(field).is_some()
        // The core fills a private-field accessor's value; a PHP-built value may omit it.
        || crate::codegen::private_accessors::is_private_accessor_field(typ, field)
        || (serde_available && typ.has_default && matches!(field.ty, TypeRef::Duration))
}

/// Preserve the backend's published required-first order, then append annotated extensions. ~keep
pub(crate) fn php_sort_constructor_fields(typ: &TypeDef, fields: &mut [&FieldDef], serde_available: bool) {
    fields.sort_by_key(|field| {
        (
            typ.is_constructor_extension(field),
            php_field_base_constructor_optional(typ, field, serde_available),
        )
    });
}

/// Return the fields that may be nullable in the final PHP constructor signature.
///
/// A serde-defaulted required field is nullable only while every parameter after it is already
/// nullable. PHP rejects an optional parameter before a required one, and moving the defaulted
/// field would break existing positional calls. ~keep
pub(crate) fn php_constructor_optional_field_names<'a>(
    typ: &TypeDef,
    fields: &[&'a FieldDef],
    serde_available: bool,
) -> AHashSet<&'a str> {
    let mut optional_names = AHashSet::new();
    let mut in_optional_suffix = true;

    for field in fields.iter().rev() {
        let base_optional = php_field_base_constructor_optional(typ, field, serde_available);
        let serde_default_optional = serde_available && field.has_bare_serde_enum_default() && in_optional_suffix;
        if base_optional || serde_default_optional {
            optional_names.insert(field.name.as_str());
        } else {
            in_optional_suffix = false;
        }
    }

    optional_names
}

/// True when `ty` is, or transitively wraps, `Json`.
///
/// Such fields' generated getters return `Option<String>` (a serialized JSON string) rather than
/// the mapped field type, because `serde_json::Value` has no `IntoZval`/`FromZval` impl in
/// ext-php-rs. The PHPStan stub generator (`type_stubs.rs`) MUST call this exact function rather
/// than keep its own copy, so the stub's declared getter return type cannot drift from the
/// getter the extension actually emits.
pub(crate) fn ty_is_or_wraps_json(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Json => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => ty_is_or_wraps_json(inner),
        TypeRef::Map(_, v) => matches!(v.as_ref(), TypeRef::Json),
        _ => false,
    }
}

/// Returns `true` if the PHP-mapped type is `Copy`, meaning `.clone()` can be omitted.
/// Primitives (bool, integers, floats) are Copy.  Option<Primitive> is also Copy.
/// String, Named structs, Vec, Map are NOT Copy.
pub(super) fn is_php_copy_type(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) => true,
        TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Primitive(_)),
        _ => false,
    }
}

/// Generate ext-php-rs methods for an opaque struct, excluding streaming methods.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_opaque_struct_methods_with_exclude(
    api: &crate::core::ir::ApiSurface,
    typ: &TypeDef,
    mapper: &PhpMapper,
    opaque_types: &AHashSet<String>,
    core_import: &str,
    adapter_bodies: &AdapterBodies,
    mutex_types: &AHashSet<String>,
    streaming_method_keys: &[String],
    trait_bridges: &[crate::core::config::TraitBridgeConfig],
) -> String {
    let mut impl_builder = ImplBuilder::new(&typ.name);
    impl_builder.add_attr("php_impl");

    let (instance, statics) = partition_methods(&typ.methods);

    for method in &instance {
        let method_key = format!("{}.{}", typ.name, method.name);
        if streaming_method_keys.contains(&method_key) {
            continue;
        }
        if method.sanitized && !adapter_bodies.contains_key(&method_key) {
            continue;
        }

        if method.is_async {
            impl_builder.add_method(&gen_async_instance_method(
                method,
                mapper,
                true,
                &typ.name,
                opaque_types,
                &mapper.enum_names,
                core_import,
                adapter_bodies,
                mutex_types,
            ));
        } else {
            impl_builder.add_method(&gen_instance_method(
                method,
                mapper,
                true,
                &typ.name,
                opaque_types,
                &mapper.enum_names,
                core_import,
                adapter_bodies,
                mutex_types,
            ));
        }
    }

    for streaming_key in streaming_method_keys.iter() {
        if streaming_key.starts_with(&format!("{}.", typ.name))
            && let Some(body) = adapter_bodies.get(streaming_key)
        {
            let method_name = streaming_key.strip_prefix(&format!("{}.", typ.name)).unwrap_or("");
            if !method_name.is_empty() {
                let orig_method = instance.iter().find(|m| m.name == method_name);

                let params_str = if let Some(method) = orig_method {
                    super::super::helpers::gen_php_function_params(
                        &method.params,
                        mapper,
                        opaque_types,
                        &AHashSet::new(),
                    )
                } else {
                    String::new()
                };

                let body = super::super::callbacks::open_stream(body, &typ.name, orig_method.copied(), mutex_types);
                let method_code = crate::backends::php::template_env::render(
                    "php_streaming_instance_method.rs.jinja",
                    crate::alef_context! {
                        php_name => crate::codegen::naming::to_php_name(method_name),
                        method_name => method_name,
                        params => params_str,
                        return_type => crate::backends::php::STREAM_RESULT_TYPE,
                        body => super::super::helpers::catch_panics(&body),
                    },
                );
                impl_builder.add_method(&method_code);
            }
        }
    }
    for method in &statics {
        let method_key = format!("{}.{}", typ.name, method.name);
        if streaming_method_keys.contains(&method_key) {
            continue;
        }
        if method.sanitized && !adapter_bodies.contains_key(&method_key) {
            continue;
        }
        // `#[php_impl]` block with `#[php(constructor)]`, see `php_variant_wrapper_constructor`)
        // method would create a second `#[php_impl] impl {Type}` block, which ext-php-rs
        if typ.is_variant_wrapper && method.name == "new" && method.receiver.is_none() {
            continue;
        }

        if method.is_async {
            impl_builder.add_method(&gen_async_static_method(&typ.name, method));
        } else {
            impl_builder.add_method(&gen_static_method(
                method,
                mapper,
                opaque_types,
                typ,
                mutex_types,
                core_import,
            ));
        }
    }

    if typ.is_variant_wrapper
        && let Some(ctor_method) =
            crate::backends::php::gen_bindings::rust_items::php_variant_wrapper_constructor_method(
                typ,
                mapper,
                core_import,
                opaque_types,
            )
    {
        impl_builder.add_method(&ctor_method);
    }

    for bridge in trait_bridges {
        if let Some(ref type_alias) = bridge.type_alias
            && type_alias == &typ.name
        {
            let bridge_struct_name = format!("Php{}Bridge", bridge.trait_name.to_pascal_case().replace('-', ""));
            let _trait_path = format!(
                "{}::visitor::{}",
                core_import,
                bridge.trait_name.split("::").last().unwrap_or(&bridge.trait_name)
            );
            let handle_path = crate::codegen::generators::trait_bridge::bridge_handle_path(api, bridge, core_import);
            let method_code = format!(
                "    #[php(name = \"from_php_object\")]\n    \
                     pub fn from_php_object(obj: &mut ext_php_rs::types::ZendObject) -> ext_php_rs::prelude::PhpResult<Self> {{\n    \
                     use ext_php_rs::prelude::*;\n    \
                     let bridge = {}::new(obj);\n    \
                     let visitor_handle: {handle_path} = std::sync::Arc::new(std::sync::Mutex::new(bridge));\n    \
                     Ok(Self {{ inner: std::sync::Arc::new(visitor_handle) }})\n    \
                     }}\n",
                bridge_struct_name
            );
            impl_builder.add_method(&method_code);
        }
    }

    impl_builder.build()
}

/// Generate a PHP struct, adding `serde::Serialize` and `serde::Deserialize` when serde is available.
/// All structs need Deserialize (not just those with Named params) because
/// structs with from_json may reference other structs that also need Deserialize.
/// Serialize is needed for the serde bridge `From<BindingType> for CoreType` used
/// by enum-tainted types (types with enum-Named fields that PHP maps to String).
///
/// When `php_namespace` is provided, a separate `#[php(name = "Namespace\\ClassName")]` attribute
/// is generated alongside the plain `#[php_class]` so that ext-php-rs 0.15+ registers the class
/// in the correct PHP namespace (e.g. `SampleCrawler\CrawlConfig` instead of global `CrawlConfig`).
/// Note: `#[php_class(name = "...")]` was removed in ext-php-rs 0.15; the two-attribute form is required.
#[allow(clippy::too_many_arguments)]
pub(crate) fn gen_php_struct(
    typ: &TypeDef,
    mapper: &PhpMapper,
    cfg: &RustBindingConfig<'_>,
    php_namespace: Option<&str>,
    enum_names: &AHashSet<String>,
    opaque_types: &AHashSet<String>,
    bridge_type_aliases: &AHashSet<String>,
    _lang_rename_all: &str,
    api: &ApiSurface,
) -> String {
    let binding_type = constructor_init::php_binding_type(typ, cfg.never_skip_cfg_field_names);
    let caches = view_caches(
        typ,
        &mapper.untagged_data_enum_names,
        enum_names,
        opaque_types,
        bridge_type_aliases,
        cfg.never_skip_cfg_field_names,
    );
    // `Zval` is not `Clone`, so a cached struct gets a manual `Clone` (see `clone_impl`). The
    // derive has to go, or the two impls collide.
    let struct_derives: Vec<&str> = cfg
        .struct_derives
        .iter()
        .copied()
        .filter(|derive| caches.is_empty() || *derive != "Clone")
        .collect();
    // Build the php_class attributes: with namespace → plain #[php_class] + #[php(name = "Ns\\ClassName")],
    // ext-php-rs 0.15+ uses a separate #[php] attr for the name; #[php_class(<args>)] is no longer supported.
    let php_name_attr: String;
    let struct_attrs_override: Vec<&str>;
    let effective_struct_attrs: &[&str] = if let Some(ns) = php_namespace {
        let ns_escaped = ns.replace('\\', "\\\\");
        php_name_attr = format!("php(name = \"{}\\\\{}\")", ns_escaped, typ.name);
        struct_attrs_override = vec!["php_class", php_name_attr.as_str()];
        &struct_attrs_override
    } else {
        cfg.struct_attrs
    };

    // Emitting `#[php(prop)]` on unsupported types fails to compile with E0277.
    // Non-prop fields are accessed via `#[php(getter)]` methods generated separately
    let field_attrs_fn = |field: &FieldDef| -> Vec<String> {
        let mut attrs = if is_php_prop_scalar_with_enums(&field.ty, enum_names) {
            let php_name = php_property_name(field);
            vec![format!("php(prop, name = \"{}\")", php_name)]
        } else {
            // A Map field only ends up here when its value type is not itself
            // IntoZval/FromZval-compatible (e.g. `HashMap<String, serde_json::Value>` or a
            // `HashMap<String, SomeStruct>`) — String-keyed maps of scalars are handled above.
            // This is a real, permanent gap (PHP can read the field via `get_<name>()` but can
            // never set it — there is no `#[php(setter)]` for non-prop fields), so surface it
            // instead of silently dropping the field from the constructor and property list. ~keep
            if matches!(&field.ty, TypeRef::Map(_, _)) {
                if cfg.has_serde {
                    vec![
                        crate::backends::php::template_env::render(
                            "php_json_map_field_doc.jinja",
                            crate::alef_context! { field_name => &field.name },
                        )
                        .trim_end()
                        .to_owned(),
                    ]
                } else {
                    tracing::warn!(
                        "php backend: {}.{} is read-only via get_{}() — its Map value type cannot cross \
                         the ext-php-rs FFI boundary as a `#[php(prop)]`",
                        typ.name,
                        field.name,
                        field.name,
                    );
                    vec![format!(
                        "doc = \"PHP: read-only via get_{}() — this field's value type cannot cross \
                         the ext-php-rs FFI boundary as a settable property, so it is omitted from \
                         the constructor and has no setter.\"",
                        field.name
                    )]
                }
            } else {
                vec![]
            }
        };
        if cfg.has_serde && matches!(field.ty, TypeRef::Duration) && !field.optional {
            attrs.push("serde(skip_serializing_if = \"Option::is_none\")".to_string());
        }
        // The name comes from `serde_defaults`, the module that will emit the function, so the
        // attribute can never reference a function that module decides not to generate. ~keep
        let reads_field = !cfg
            .delegate_deserialize_to_core_for_types
            .is_some_and(|set| set.contains(&typ.name));
        if cfg.has_serde
            && reads_field
            && let Some(fn_name) = super::super::serde_defaults::serde_default_fn_name(typ, field, enum_names, api)
        {
            attrs.push(format!("serde(default = \"crate::serde_defaults::{fn_name}\")"));
        }
        if cfg.has_serde {
            let enum_backed_string = match &field.ty {
                TypeRef::Named(n) if enum_names.contains(n) => true,
                TypeRef::Optional(inner) => matches!(inner.as_ref(), TypeRef::Named(n) if enum_names.contains(n)),
                _ => false,
            };
            if enum_backed_string {
                if field.optional {
                    attrs.push("serde(skip_serializing_if = \"Option::is_none\")".to_string());
                } else {
                    attrs.push("serde(skip_serializing_if = \"String::is_empty\")".to_string());
                }
            }
        }
        if cfg.has_serde {
            attrs.extend(wire_aliases::field_alias_attributes(field));
        }
        attrs
    };

    // `gen_delegating_impls` writes the `Deserialize` of these. ~keep
    let delegated = cfg.has_serde
        && cfg
            .delegate_deserialize_to_core_for_types
            .is_some_and(|set| set.contains(&typ.name));
    let rendered = if cfg.has_serde {
        // #[serde(default)] so from_json() works with partial JSON (missing fields use
        // the shared struct generator suppresses the auto `#[derive(Default)]` and appends
        let mut extra_derives: Vec<&str> = struct_derives.clone();
        extra_derives.push("serde::Serialize");
        if !delegated {
            extra_derives.push("serde::Deserialize");
        }
        let has_custom_core_default = typ.has_default;
        if !has_custom_core_default {
            extra_derives.push("Default");
        }
        let mut serde_struct_attrs: Vec<&str> = effective_struct_attrs.to_vec();
        let serde_default_attr = "serde(default)".to_string();
        serde_struct_attrs.push(serde_default_attr.as_str());
        let modified_cfg = RustBindingConfig {
            struct_attrs: &serde_struct_attrs,
            field_attrs: cfg.field_attrs,
            struct_derives: &extra_derives,
            method_block_attr: cfg.method_block_attr,
            constructor_attr: cfg.constructor_attr,
            static_attr: cfg.static_attr,
            function_attr: cfg.function_attr,
            enum_attrs: cfg.enum_attrs,
            enum_derives: cfg.enum_derives,
            needs_signature: cfg.needs_signature,
            signature_prefix: cfg.signature_prefix,
            signature_suffix: cfg.signature_suffix,
            core_import: cfg.core_import,
            async_pattern: cfg.async_pattern,
            has_serde: cfg.has_serde,
            type_name_prefix: cfg.type_name_prefix,
            option_duration_on_defaults: cfg.option_duration_on_defaults,
            opaque_type_names: cfg.opaque_type_names,
            skip_impl_constructor: cfg.skip_impl_constructor,
            cast_uints_to_i32: cfg.cast_uints_to_i32,
            cast_large_ints_to_f64: cfg.cast_large_ints_to_f64,
            named_non_opaque_params_by_ref: cfg.named_non_opaque_params_by_ref,
            lossy_skip_types: cfg.lossy_skip_types,
            serializable_opaque_type_names: cfg.serializable_opaque_type_names,
            never_skip_cfg_field_names: cfg.never_skip_cfg_field_names,
            emit_delegating_default_impl: has_custom_core_default,
            skip_methods_when_not_delegatable: cfg.skip_methods_when_not_delegatable,
            source_crate_remaps: cfg.source_crate_remaps,
            emit_delegating_default_for_types: cfg.emit_delegating_default_for_types,
            delegate_deserialize_to_core_for_types: None,
            error_converters: cfg.error_converters,
            type_paths: cfg.type_paths,
            bytes_type_override: None,
            pyref_named_params: false,
            pyref_param_type_names: None,
        };
        if delegated {
            generators::gen_struct_with_external_deserialize(
                binding_type.as_ref(),
                mapper,
                &modified_cfg,
                field_attrs_fn,
            )
        } else {
            generators::gen_struct_with_per_field_attrs(binding_type.as_ref(), mapper, &modified_cfg, field_attrs_fn)
        }
    } else {
        // Without serde, no `#[serde(default)]` is applied — the binding's `Default` impl
        let modified_cfg = RustBindingConfig {
            struct_attrs: effective_struct_attrs,
            struct_derives: &struct_derives,
            emit_delegating_default_impl: false,
            ..*cfg
        };
        generators::gen_struct_with_per_field_attrs(binding_type.as_ref(), mapper, &modified_cfg, field_attrs_fn)
    };
    let rendered = inject_view_cache_fields(rendered, &typ.name, &caches);
    if caches.is_empty() {
        rendered
    } else {
        format!("{rendered}{}", clone_impl(typ, &caches))
    }
}

#[allow(clippy::too_many_arguments)]
fn gen_struct_methods_impl(
    typ: &TypeDef,
    mapper: &PhpMapper,
    has_serde: bool,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    enums: &[EnumDef],
    exclude_functions: &[String],
    bridge_type_aliases: &AHashSet<String>,
    never_skip_cfg_field_names: &[String],
    mutex_types: &AHashSet<String>,
    _untagged_union_text_types: &[String],
    constructor_defaults: bool,
) -> anyhow::Result<String> {
    let mut impl_builder = ImplBuilder::new(&typ.name);
    impl_builder.add_attr("php_impl");

    // field-based `#[php(constructor)]` — the static method will be emitted as a named
    let has_explicit_static_new = typ.methods.iter().any(|m| m.is_static && m.name == "new");

    let retained_fields = || {
        typ.fields
            .iter()
            .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
    };
    // Keep the declaration order: the cache initializers are copied into every constructor, and
    // iterating the lookup map would order them by the hash seed, so two runs of the same tree
    // emitted different bytes (#1044). ~keep
    let view_cache_list = view_caches(
        typ,
        &mapper.untagged_data_enum_names,
        enum_names,
        opaque_types,
        bridge_type_aliases,
        never_skip_cfg_field_names,
    );
    let view_caches: AHashMap<String, ViewCache> = view_cache_list
        .iter()
        .map(|cache| (cache.field.clone(), cache.clone()))
        .collect();
    let cache_initializers = view_cache_list
        .iter()
        .map(ViewCache::initializer)
        .collect::<Vec<_>>()
        .join(", ");
    let cache_init_suffix = if cache_initializers.is_empty() {
        String::new()
    } else {
        format!(", {cache_initializers}")
    };

    if !has_explicit_static_new && retained_fields().next().is_some() {
        let has_named_params = typ
            .fields
            .iter()
            .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
            .filter(|field| has_serde || !php_omitted_legacy_extension(typ, field, enum_names))
            .any(|f| !is_php_prop_scalar_with_enums(&f.ty, enum_names));
        let has_field_defaults = typ
            .fields
            .iter()
            .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
            .any(|field| field.default.is_some() || field.typed_default.is_some());
        let use_from_json = has_serde && (has_named_params || typ.has_default || has_field_defaults);
        if crate::backends::php::gen_bindings::helpers::struct_has_from_json(typ, has_serde) {
            let constructor = crate::backends::php::gen_bindings::helpers::from_json_constructor(typ);
            impl_builder.add_method(&constructor);
        }
        if use_from_json {
            // Also generate a #[php(constructor)] for named construction.
            let has_representable_required = typ
                .fields
                .iter()
                .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
                .any(|f| {
                    !f.optional
                        && !f.has_bare_serde_enum_default()
                        && php_field_can_be_constructor_param(
                            &f.ty,
                            enum_names,
                            opaque_types,
                            &mapper.untagged_data_enum_names,
                        )
                });

            if constructor_defaults && typ.has_default {
                impl_builder.add_method(&constructor_defaults::gen_constructor(
                    typ,
                    mapper,
                    core_import,
                    opaque_types,
                    enum_names,
                    never_skip_cfg_field_names,
                ));
            } else if has_representable_required {
                // PHP's published signature groups required fields first. Annotated additions must follow
                // its complete prefix, including the optional tail. PHPStan uses the same ordering
                // so positional callers see the same runtime and stub slots. ~keep
                let mut ctor_fields: Vec<&FieldDef> = typ
                    .fields
                    .iter()
                    .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
                    .filter(|f| f.cfg.is_none())
                    .filter(|f| {
                        php_field_can_be_constructor_param(
                            &f.ty,
                            enum_names,
                            opaque_types,
                            &mapper.untagged_data_enum_names,
                        )
                    })
                    .collect();
                php_sort_constructor_fields(typ, &mut ctor_fields, has_serde);
                let optional_field_names = php_constructor_optional_field_names(typ, &ctor_fields, has_serde);
                let effective_optional = |f: &FieldDef| optional_field_names.contains(f.name.as_str());

                let param_defs: Vec<crate::core::ir::ParamDef> = ctor_fields
                    .into_iter()
                    .map(|f| {
                        let php_param_name = constructor_init::php_constructor_param_name(typ, f);
                        let optional = effective_optional(f);
                        crate::core::ir::ParamDef {
                            name: php_param_name,
                            ty: f.ty.clone(),
                            optional,
                            default: None,
                            is_ref: false,
                            is_mut: false,
                            newtype_wrapper: None,
                            sanitized: false,
                            original_type: None,
                            typed_default: None,
                            map_is_ahash: false,
                            map_key_is_cow: false,
                            vec_inner_is_ref: false,
                            map_is_btree: false,
                            core_wrapper: crate::core::ir::CoreWrapper::None,
                        }
                    })
                    .collect();

                let param_lines =
                    super::super::helpers::gen_php_function_params(&param_defs, mapper, opaque_types, &AHashSet::new());

                // `Vec<Named>` of a plain (non-opaque, non-enum) struct decodes its
                // `ZendHashTable` element-by-element and can fail per element (see the
                // `php_vec_named_struct_let_binding.jinja` render below and
                // `param_conversion_is_fallible`'s own docs) -- a constructor accepting such a
                // field must return `PhpResult<Self>`, not the ordinarily-infallible bare `Self`,
                // or the emitted `return Err(...)` inside it does not type-check. ~keep
                // `Vec<Named>` of a plain (non-opaque, non-enum) struct decodes its
                // `ZendHashTable` element-by-element and can fail per element (see the
                // `php_vec_named_struct_let_binding.jinja` render below and
                // `param_conversion_is_fallible`'s own docs) -- a constructor accepting such a
                // field must return `PhpResult<Self>`, not the ordinarily-infallible bare `Self`,
                // or the emitted `return Err(...)` inside it does not type-check.
                let needs_php_result = param_defs
                    .iter()
                    .any(|p| super::super::helpers::param_conversion_is_fallible(p, opaque_types, enum_names));

                let mut let_bindings = String::new();
                for f in typ
                    .fields
                    .iter()
                    .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
                    .filter(|f| f.cfg.is_none())
                    .filter(|f| {
                        php_field_can_be_constructor_param(
                            &f.ty,
                            enum_names,
                            opaque_types,
                            &mapper.untagged_data_enum_names,
                        )
                    })
                {
                    if let Some(name) = crate::backends::php::gen_bindings::helpers::nested_vec_plain_struct_name(
                        &f.ty,
                        opaque_types,
                        enum_names,
                    ) {
                        let php_param_name = constructor_init::php_constructor_param_name(typ, f);
                        let_bindings.push_str(&crate::backends::php::template_env::render(
                            "php_vec_vec_named_struct_let_binding.jinja",
                            crate::alef_context! {
                                php_name => php_param_name.as_str(),
                                struct_name => name,
                                is_optional => effective_optional(f),
                                to_core => false,
                            },
                        ));
                    } else if let TypeRef::Vec(inner) = &f.ty
                        && let TypeRef::Named(name) = inner.as_ref()
                        && !opaque_types.contains(name.as_str())
                        && !enum_names.contains(name.as_str())
                    {
                        let php_param_name = constructor_init::php_constructor_param_name(typ, f);
                        let_bindings.push_str(&crate::backends::php::template_env::render(
                            "php_vec_named_struct_let_binding.jinja",
                            crate::alef_context! {
                                php_name => php_param_name.as_str(),
                                core_import => core_import,
                                struct_name => name.as_str(),
                                is_optional => effective_optional(f),
                                to_core => false,
                            },
                        ));
                    }
                }

                let init = constructor_init::gen_constructor_field_inits(
                    typ,
                    enum_names,
                    opaque_types,
                    &mapper.untagged_data_enum_names,
                    never_skip_cfg_field_names,
                    &optional_field_names,
                )?;
                let prelude = init.prelude;
                let param_init = init.field_inits;
                let named_constructor = if needs_php_result {
                    format!(
                        "#[php(constructor)]\npub fn new(\n{param_lines}\n) -> PhpResult<Self> {{\n    \
                         {prelude}{let_bindings}Ok(Self {{ {param_init}{cache_init_suffix} }})\n\
                         }}"
                    )
                } else {
                    format!(
                        "#[php(constructor)]\npub fn new(\n{param_lines}\n) -> Self {{\n    \
                         {prelude}{let_bindings}Self {{ {param_init}{cache_init_suffix} }}\n\
                         }}"
                    )
                };
                impl_builder.add_method(&named_constructor);
            }
        } else if has_named_params {
            let constructor = format!(
                "pub fn __construct() -> PhpResult<Self> {{\n    \
                 Err(PhpException::from_message(\"Not implemented: constructor for {} requires complex params\".to_string()))\n\
                 }}",
                typ.name
            );
            impl_builder.add_method(&constructor);
        } else {
            let map_fn = |ty: &crate::core::ir::TypeRef| mapper.map_type(ty);
            if typ.has_default {
                let mut binding_type = constructor_init::php_binding_type(typ, never_skip_cfg_field_names).into_owned();
                let count = binding_type.fields.len();
                binding_type
                    .fields
                    .retain(|field| !php_omitted_legacy_extension(typ, field, enum_names));
                let config_method = crate::codegen::config_gen::gen_php_kwargs_constructor_with_rest(
                    &binding_type,
                    &map_fn,
                    binding_type.fields.len() != count,
                );
                let config_method = insert_initializers(config_method, &cache_initializers);
                impl_builder.add_method(&config_method);
            } else {
                // decorated with #[php(constructor)] that accepts named parameters.
                //
                // Stable sort required-before-optional (see the identical sort — and its
                // rationale — in the `from_json`-constructor branch above) so this path's
                // `new(...)` also matches the PHPStan stub's field order, which the stub always
                // computes regardless of which of these two branches produced the runtime
                // constructor.
                let mut ctor_fields: Vec<&FieldDef> = typ
                    .fields
                    .iter()
                    .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
                    .filter(|f| f.cfg.is_none())
                    .collect();
                let carried = |f: &FieldDef| crate::codegen::private_accessors::is_private_accessor_field(typ, f);
                ctor_fields.sort_by_key(|f| f.optional || carried(f));

                let param_defs: Vec<crate::core::ir::ParamDef> = ctor_fields
                    .into_iter()
                    .map(|f| crate::core::ir::ParamDef {
                        name: constructor_init::php_constructor_param_name(typ, f),
                        ty: f.ty.clone(),
                        optional: f.optional || carried(f),
                        default: None,
                        is_ref: false,
                        is_mut: false,
                        newtype_wrapper: None,
                        sanitized: false,
                        original_type: None,
                        typed_default: None,
                        map_is_ahash: false,
                        map_key_is_cow: false,
                        vec_inner_is_ref: false,
                        map_is_btree: false,
                        core_wrapper: crate::core::ir::CoreWrapper::None,
                    })
                    .collect();

                let param_lines =
                    super::super::helpers::gen_php_function_params(&param_defs, mapper, opaque_types, &AHashSet::new());

                let mut let_bindings = String::new();
                for f in retained_fields().filter(|f| f.cfg.is_none()) {
                    if let TypeRef::Vec(inner) = &f.ty
                        && let TypeRef::Named(name) = inner.as_ref()
                        && !opaque_types.contains(name.as_str())
                        && !enum_names.contains(name.as_str())
                    {
                        let php_param_name = constructor_init::php_constructor_param_name(typ, f);
                        let_bindings.push_str(&crate::backends::php::template_env::render(
                            "php_vec_named_struct_let_binding.jinja",
                            crate::alef_context! {
                                php_name => php_param_name.as_str(),
                                core_import => core_import,
                                struct_name => name.as_str(),
                                is_optional => f.optional,
                                to_core => false,
                            },
                        ));
                    }
                }

                let param_init = typ
                    .fields
                    .iter()
                    .filter(|field| constructor_init::php_binding_keeps_field(field, never_skip_cfg_field_names))
                    .map(|f| {
                        let php_param_name = constructor_init::php_constructor_param_name(typ, f);
                        if f.cfg.is_some() {
                            return format!("{}: Default::default()", f.name);
                        }
                        if let TypeRef::Vec(inner) = &f.ty
                            && let TypeRef::Named(name) = inner.as_ref()
                            && !opaque_types.contains(name.as_str())
                            && !enum_names.contains(name.as_str())
                        {
                            return format!("{}: {}_core", f.name, php_param_name);
                        }
                        if carried(f) && !f.optional {
                            return format!("{}: {php_param_name}.unwrap_or_default()", f.name);
                        }
                        if f.name == php_param_name {
                            f.name.clone()
                        } else {
                            format!("{}: {}", f.name, php_param_name)
                        }
                    })
                    .chain(crate::codegen::skipped_fields::carried_skipped_fields(typ).map(|f| {
                        format!(
                            "{}: ::core::default::Default::default()",
                            crate::codegen::skipped_fields::carried_field_name(&f.name)
                        )
                    }))
                    .collect::<Vec<_>>()
                    .join(", ");
                let constructor = format!(
                    "#[php(constructor)]\npub fn new(\n{param_lines}\n) -> Self {{\n    \
                     {let_bindings}Self {{ {param_init}{cache_init_suffix} }}\n\
                     }}"
                );
                impl_builder.add_method(&constructor);
            }
        }
    }

    // Scalar fields have `#[php(prop)]` on the struct field itself which exposes them as
    // Historical note: this code used to emit `#[php(getter)] pub fn get_camelCase(...)` so
    // unimplemented in its derive macro — so `#[php(getter)]` registers ONLY as a property
    for field in retained_fields() {
        let _effective_ty = &field.ty;
        // Use a snake_case Rust ident — ext-php-rs's `#[php_impl]` macro auto-converts
        let getter_ident = format!("get_{}", field.name);

        // A field with `#[php(prop)]` already owns the property name; only the others get a getter
        // property so that `$obj->choices` reads them.
        let has_property = !is_php_prop_scalar_with_enums(&field.ty, enum_names);
        let is_json_field = ty_is_or_wraps_json(&field.ty);
        if ty_references_untagged_data_enum(&field.ty, &mapper.untagged_data_enum_names) || is_json_field {
            // A JSON string value reads as the bare text. Any other value reads as its JSON text.
            let body = if field.optional {
                format!("self.{name}.as_ref().and_then(|v| {JSON_TEXT_EXPR})", name = field.name)
            } else {
                format!("{{ let v = &self.{name}; {JSON_TEXT_EXPR} }}", name = field.name)
            };
            add_php_getter(
                &mut impl_builder,
                &getter_ident,
                &field.name,
                "Option<String>",
                &body,
                has_property,
            );
            continue;
        }
        if let Some((ret, body)) = php_bytes_getter(field) {
            add_php_getter(&mut impl_builder, &getter_ident, &field.name, &ret, &body, has_property);
            continue;
        }
        // alef#1044: a class-backed field (`Vec<Class>` or `Class`) used to be deep-cloned into
        // fresh PHP objects on every read. Render it once into a cached Zval and hand back a
        // refcounted shallow clone, so repeated reads share the same host objects. The field
        // still falls through to the setter/wither emitters below. ~keep
        let mut used_view_cache = false;
        if let Some(cache) = view_caches.get(&field.name) {
            let (ret, body) = cache.getter();
            add_php_getter(&mut impl_builder, &getter_ident, &field.name, &ret, &body, has_property);
            used_view_cache = true;
        }
        let map_fn = |ty: &crate::core::ir::TypeRef| mapper.map_type(ty);
        let mapped = mapper.map_type(&field.ty);
        let already_optional = matches!(field.ty, TypeRef::Optional(_));
        let force_optional = typ.has_default && !field.optional && matches!(field.ty, TypeRef::Duration);
        let rust_return_type = if (field.optional || force_optional) && !already_optional {
            mapper.optional(&mapped)
        } else {
            map_fn(&field.ty)
        };

        // `bridge_type_aliases` fields are excluded here too: those already get a
        // `with_{field}(&self, &mut Opaque) -> Self` wither method (see the opaque-field
        // loop below), so this branch must not also emit a conflicting `set_{field}`.
        let is_optional_named = match &field.ty {
            TypeRef::Optional(inner) => matches!(
                inner.as_ref(),
                TypeRef::Named(n) if !opaque_types.contains(n.as_str()) && !bridge_type_aliases.contains(n.as_str())
            ),
            TypeRef::Named(n) if field.optional && !already_optional => {
                !opaque_types.contains(n.as_str()) && !bridge_type_aliases.contains(n.as_str())
            }
            _ => false,
        };
        let body = if is_optional_named {
            format!("self.{name}.clone().map(Into::into)", name = field.name)
        } else {
            format!("self.{name}.clone()", name = field.name)
        };

        if !used_view_cache {
            add_php_getter(
                &mut impl_builder,
                &getter_ident,
                &field.name,
                &rust_return_type,
                &body,
                has_property,
            );
        }

        // GH#461: `is_optional_named` fields (e.g. `ExtractionConfig.security_limits`) had a
        // getter but no way whatsoever to set them — not via the constructor (excluded, see
        // `php_field_can_be_constructor_param`), not via `#[php(prop)]` (excluded, see
        // `is_php_prop_scalar`), and not via a virtual `#[php(setter)]` property either: the
        // ext-php-rs derive macro names method-backed properties by stripping the literal
        // `set_`/`get_` prefix off the raw (snake_case) Rust ident with no `change_case`/`name`
        // override, so a `#[php(setter)] fn set_security_limits` would register as PHP
        // `$config->security_limits`, breaking this binding's camelCase property convention
        // (`useCache`, `forceOcr`, ...) and silently diverging from `getSecurityLimits()`.
        // A plain method sidesteps that: `pub fn set_x` goes through the normal method
        // rename rule and PHP calls it as `setSecurityLimits(...)`, matching `getSecurityLimits()`.
        // Assigning the property directly (`$config->securityLimits = ...`) still creates a
        // disconnected dynamic property instead of erroring — tracked separately, not fixed here.
        //
        // Guard against `Option<Named(enum)>` fields: those ARE `is_php_prop_scalar` (enums map
        // to PHP `String`), so they already get a real `#[php(prop)]` promoted `readonly`
        // constructor param. Emitting a mutator for them here would let PHP silently bypass
        // that `readonly` guarantee through a back door, so only non-prop fields qualify.
        //
        // ~keep ext-php-rs 0.17 decodes `#[php_class]` values through `ClassRef<T>` (which derefs
        // to `T`), and a `php_impl` setter still takes the class by reference rather than by value.
        if is_optional_named && !is_php_prop_scalar_with_enums(&field.ty, enum_names) {
            let inner_php_type = match &field.ty {
                TypeRef::Optional(inner) => map_fn(inner),
                _ => mapped.clone(),
            };
            let setter_ident = format!("set_{}", field.name);
            let value_expr = "value.map(|value| value.clone().into())";
            let setter_method = crate::backends::php::template_env::render(
                "php_optional_named_setter.jinja",
                crate::alef_context! {
                    setter_ident,
                    inner_php_type,
                    field_name => &field.name,
                    value_expr,
                    view_cache => view_caches.get(&field.name).map(|cache| &cache.cache_field),
                },
            );
            impl_builder.add_method(&setter_method);
        }
    }

    // emitted here — a `serde_json::Value`-taking helper inside `#[php_impl]` would fail ext-php-rs's

    let empty_adapter_bodies: crate::adapters::AdapterBodies = Default::default();

    let (instance, statics) = partition_methods(&typ.methods);

    for method in &instance {
        if method.is_async {
            impl_builder.add_method(&gen_async_instance_method(
                method,
                mapper,
                false,
                &typ.name,
                opaque_types,
                &mapper.enum_names,
                core_import,
                &empty_adapter_bodies,
                &AHashSet::new(),
            ));
        } else {
            impl_builder.add_method(&gen_instance_method_non_opaque(
                method,
                mapper,
                typ,
                core_import,
                opaque_types,
                enums,
                bridge_type_aliases,
                mutex_types,
            ));
        }
    }
    for method in &statics {
        if exclude_functions.contains(&method.name) {
            continue;
        }
        if method.is_async {
            impl_builder.add_method(&gen_async_static_method(&typ.name, method));
        } else {
            impl_builder.add_method(&gen_static_method(
                method,
                mapper,
                opaque_types,
                typ,
                mutex_types,
                core_import,
            ));
        }
    }

    let all_opaque_types: AHashSet<String> = opaque_types.iter().chain(bridge_type_aliases.iter()).cloned().collect();
    for field in retained_fields() {
        let bridge_inner: Option<&str> = match &field.ty {
            TypeRef::Optional(inner) => match inner.as_ref() {
                TypeRef::Named(name) if all_opaque_types.contains(name.as_str()) => Some(name.as_str()),
                _ => None,
            },
            TypeRef::Named(name) if all_opaque_types.contains(name.as_str()) => Some(name.as_str()),
            _ => None,
        };
        if let Some(inner_name) = bridge_inner {
            let wither_name = format!("with_{}", field.name);
            let param_name = constructor_init::php_constructor_param_name(typ, field);
            let mapped_inner_type = mapper.map_type(&TypeRef::Named(inner_name.to_string()));
            let wither_method = format!(
                "pub fn {wither_name}(&self, {param_name}: &mut {mapped_inner_type}) -> Self {{\n    \
                 let mut next = self.clone();\n    \
                 next.{field_name} = Some({param_name}.clone());\n    \
                 next\n\
                 }}",
                field_name = field.name,
            );
            impl_builder.add_method(&wither_method);
        }
    }

    Ok(impl_builder.build())
}

#[cfg(test)]
#[path = "structs/tests.rs"]
mod tests;
