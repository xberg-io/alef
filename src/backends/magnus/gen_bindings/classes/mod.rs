//! Struct and enum code generators for the Magnus (Ruby) backend.

use crate::codegen::builder::ImplBuilder;
use crate::codegen::generators;
use crate::codegen::shared::{binding_fields, function_params};
use crate::codegen::type_mapper::TypeMapper;
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{FieldDef, MethodDef, ReceiverKind, TypeDef, TypeRef};
use ahash::AHashSet;

use crate::backends::magnus::type_map::MagnusMapper;

use super::functions::{ASYNC_RETURN_IS_FALLIBLE, gen_magnus_unimplemented_body};
use super::method_result_wrap::non_opaque_method_result_wrap;

/// Check whether a struct has a `content` field of type `String` or `Option<String>`.
/// When true, a `to_s` method should be generated so Ruby callers can use `result.to_s`
/// to retrieve the primary markdown output without explicitly calling `.content`.
pub(super) fn has_content_string_field(typ: &TypeDef) -> bool {
    binding_fields(&typ.fields).any(|f| {
        if f.name != "content" {
            return false;
        }
        matches!(&f.ty, TypeRef::String)
            || matches!(&f.ty, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::String))
    })
}

/// Check if a field contains a bridge handle that cannot be safely passed across thread boundaries.
fn is_thread_unsafe_field(field: &FieldDef, trait_bridges: &[TraitBridgeConfig]) -> bool {
    crate::codegen::generators::trait_bridge::is_bridge_handle_type_ref(&field.ty, trait_bridges)
}

/// Generate an opaque Magnus-wrapped struct with inner Arc or Arc<Mutex<>>.
///
/// `opaque_struct.rs.jinja` renders the struct declaration AND its three companion impls
/// (`IntoValueFromNative`, `magnus::TryConvert`, `TryConvertOwned`) as one multi-item block. A
/// `#[cfg(...)]` attribute only binds to the single item immediately following it, so `typ.cfg`
/// is threaded into the template itself and repeated before every item there -- gating the
/// returned string at the call site (a single `#[cfg]` prepended to the whole blob) would gate
/// only the struct declaration and leave the impls unconditionally referencing a type the core
/// crate never compiled in. ~keep
pub(super) fn gen_opaque_struct(typ: &TypeDef, core_import: &str, module_name: &str) -> String {
    let class_path = format!("{}::{}", module_name, typ.name);
    let core_path = crate::codegen::conversions::core_type_path(typ, core_import);
    let needs_mutex = crate::codegen::generators::type_needs_mutex(typ);

    crate::backends::magnus::template_env::render(
        "opaque_struct.rs.jinja",
        crate::alef_context! {
            struct_name => &typ.name,
            class_path => &class_path,
            core_path => &core_path,
            needs_mutex => needs_mutex,
            cfg => typ.cfg.as_deref(),
        },
    )
}

/// Generate Magnus methods for an opaque struct (delegates to self.inner).
///
/// `streaming_method_names` lists method names whose default async-stub emission
/// should be skipped — the streaming module emits a dedicated, hand-rolled
/// implementation for those methods (yielding to a Ruby block / returning an
/// Enumerator) and registers it separately.
pub(super) fn gen_opaque_struct_methods(
    typ: &TypeDef,
    mapper: &MagnusMapper,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    core_import: &str,
    streaming_method_names: &AHashSet<String>,
) -> String {
    let mut impl_builder = ImplBuilder::new(&typ.name);

    let needs_mutex = crate::codegen::generators::type_needs_mutex(typ);

    for method in &typ.methods {
        if !method.is_static {
            if streaming_method_names.contains(&method.name) {
                continue;
            }
            if method.is_async {
                impl_builder.add_method(&gen_opaque_async_instance_method(
                    typ,
                    method,
                    mapper,
                    &typ.name,
                    opaque_types,
                    mutex_types,
                    core_import,
                    needs_mutex,
                ));
            } else {
                impl_builder.add_method(&gen_opaque_instance_method(
                    typ,
                    method,
                    mapper,
                    &typ.name,
                    opaque_types,
                    mutex_types,
                    core_import,
                    needs_mutex,
                ));
            }
        }
    }

    impl_builder.build()
}

/// Map a param type for a Magnus wrapper-fn signature. A `TypeRef::Bytes` param must decode from a
/// Ruby `String` to honor the `.rbs` contract (`rbs_type` maps `Bytes` -> `String`), so the wrapper
/// takes a `magnus::RString`; `build_method_preamble` then copies it into a `Vec<u8>` before the core
/// call. Every other type uses the default Rust mapping.
fn magnus_param_signature_type(ty: &TypeRef, _mapper: &MagnusMapper) -> String {
    crate::backends::magnus::type_map::param_type(ty)
}

/// Build let-binding preamble for non-opaque Named ref params and Vec<String> ref params.
/// Emits `let {name}_core: core::Type = {name}.into();` for Named non-opaque is_ref params,
/// and `let {name}_refs: Vec<&str> = ...;` for Vec<String>/Vec<Char> is_ref params.
fn build_method_preamble(
    params: &[crate::core::ir::ParamDef],
    opaque_types: &AHashSet<String>,
    core_import: &str,
) -> String {
    let mut out = String::new();
    for p in params {
        if p.sanitized {
            continue;
        }
        match &p.ty {
            TypeRef::Named(n) if !opaque_types.contains(n.as_str()) => {
                let core_path = format!("{}::{}", core_import, n);
                if p.optional {
                    out.push_str(&crate::backends::magnus::template_env::render(
                        "method_optional_named_ref_preamble.rs.jinja",
                        crate::alef_context! {
                            param_name => &p.name,
                            core_path => &core_path,
                        },
                    ));
                    out.push_str("        ");
                } else {
                    out.push_str(&crate::backends::magnus::template_env::render(
                        "method_named_ref_preamble.rs.jinja",
                        crate::alef_context! {
                            param_name => &p.name,
                            core_path => &core_path,
                        },
                    ));
                    out.push_str("        ");
                }
            }
            TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)) && p.is_ref => {
                if let TypeRef::Named(name) = inner.as_ref() {
                    let core_inner_ty = format!("{core_import}::{name}");
                    let vec_ty = format!("Vec<{core_inner_ty}>");
                    if p.optional {
                        out.push_str(&crate::backends::magnus::template_env::render(
                            "method_optional_named_vec_binding.rs.jinja",
                            crate::alef_context! {
                                param_name => &p.name,
                                vec_ty => &vec_ty,
                            },
                        ));
                        out.push_str("        ");
                    } else {
                        out.push_str(&crate::backends::magnus::template_env::render(
                            "method_named_vec_binding.rs.jinja",
                            crate::alef_context! {
                                param_name => &p.name,
                                vec_ty => &vec_ty,
                            },
                        ));
                        out.push_str("        ");
                    }
                }
            }
            TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::String | TypeRef::Char) && p.is_ref => {
                if p.optional {
                    out.push_str(&crate::backends::magnus::template_env::render(
                        "method_optional_string_vec_ref_preamble.rs.jinja",
                        crate::alef_context! {
                            param_name => &p.name,
                        },
                    ));
                    out.push_str("        ");
                } else {
                    out.push_str(&crate::backends::magnus::template_env::render(
                        "method_string_vec_ref_preamble.rs.jinja",
                        crate::alef_context! {
                            param_name => &p.name,
                        },
                    ));
                    out.push_str("        ");
                }
            }
            TypeRef::Bytes if !p.optional => {
                out.push_str(&crate::backends::magnus::template_env::render(
                    "method_bytes_ref_preamble.rs.jinja",
                    crate::alef_context! {
                        param_name => &p.name,
                    },
                ));
                out.push_str("        ");
            }
            other if crate::backends::magnus::type_map::bytes_param_binding(&p.name, other, p.optional).is_some() => {
                out.push_str(
                    &crate::backends::magnus::type_map::bytes_param_binding(&p.name, other, p.optional)
                        .expect("guard checked"),
                );
                out.push_str("        ");
            }
            _ => {}
        }
    }
    out
}

/// Generate an opaque sync instance method for Magnus (delegates to self.inner).
#[allow(clippy::too_many_arguments)]
fn gen_opaque_instance_method(
    typ: &TypeDef,
    method: &MethodDef,
    mapper: &MagnusMapper,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    core_import: &str,
    needs_mutex: bool,
) -> String {
    use crate::codegen::shared;
    let params = function_params(&method.params, &|ty| magnus_param_signature_type(ty, mapper));
    let return_type = crate::backends::magnus::type_map::exposed_type(&method.return_type);
    let return_annotation = mapper.wrap_return(&return_type, method.error_type.is_some());

    let is_ref_mut_receiver = matches!(method.receiver, Some(crate::core::ir::ReceiverKind::RefMut));
    let can_delegate = !method.sanitized
        && (!is_ref_mut_receiver || needs_mutex)
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && shared::is_delegatable_param(&p.ty, opaque_types))
        && shared::is_delegatable_return(&method.return_type);

    let body = if can_delegate {
        let preamble = build_method_preamble(&method.params, opaque_types, core_import);
        let needs_let_bindings = !preamble.is_empty();
        let call_args = if needs_let_bindings {
            generators::gen_call_args_with_let_bindings_json_str(&method.params, opaque_types)
        } else {
            generators::gen_call_args(&method.params, opaque_types)
        };
        let refs_preamble = preamble;
        let is_owned_receiver = matches!(method.receiver, Some(ReceiverKind::Owned));
        let has_mut_methods = typ
            .methods
            .iter()
            .any(|m| matches!(m.receiver.as_ref(), Some(ReceiverKind::RefMut)));
        // The detached closure must own its receiver: `&self` cannot hand the `Arc` field to a
        // `move` closure, so bind it first and let the call borrow that local. A borrowed return
        // cannot cross the closure boundary, so it keeps the GVL. ~keep
        let (receiver_setup, inner_access) = if is_owned_receiver {
            ("let inner = self.inner.as_ref().clone();\n        ", "inner")
        } else if has_mut_methods {
            (
                "let inner = std::sync::Arc::clone(&self.inner);\n        ",
                "inner.lock().unwrap()",
            )
        } else {
            ("let inner = std::sync::Arc::clone(&self.inner);\n        ", "inner")
        };
        let core_call = format!("{inner_access}.{}({})", method.name, call_args);
        let core_call = if method.returns_ref || method.returns_cow {
            core_call
        } else {
            format!("alef_magnus_run_without_gvl(move || {core_call})")
        };
        let preamble = format!("{refs_preamble}{receiver_setup}");
        if method.error_type.is_some() {
            if matches!(method.return_type, TypeRef::Unit) {
                format!("{preamble}{core_call}.map_err(alef_magnus_err)?;\n        Ok(())")
            } else if let Some(bytes) = super::method_result_wrap::method_bytes_result(method, "result") {
                format!("{preamble}let result = {core_call}.map_err(alef_magnus_err)?;\n        Ok({bytes})")
            } else {
                let wrap = generators::wrap_return_with_mutex(
                    "result",
                    &method.return_type,
                    type_name,
                    opaque_types,
                    mutex_types,
                    true,
                    method.returns_ref,
                    method.returns_cow,
                );
                format!("{preamble}let result = {core_call}.map_err(alef_magnus_err)?;\n        Ok({wrap})")
            }
        } else if let Some(bytes) = super::method_result_wrap::method_bytes_result(method, &format!("({core_call})")) {
            format!("{preamble}{bytes}")
        } else {
            let wrapped = generators::wrap_return_with_mutex(
                &core_call,
                &method.return_type,
                type_name,
                opaque_types,
                mutex_types,
                true,
                method.returns_ref,
                method.returns_cow,
            );
            format!("{preamble}{wrapped}")
        }
    } else {
        gen_magnus_unimplemented_body(&method.return_type, &method.name, method.error_type.is_some())
    };
    let trait_allow = if generators::is_trait_method_name(&method.name) {
        "#[allow(clippy::should_implement_trait)]\n    "
    } else {
        ""
    };
    // A gated method keeps its gate: the scaffolded Ruby extension crate declares every referenced
    // cfg feature as a default-on passthrough (`scaffold::languages::ruby`), so `rustc` resolves
    // it, exactly as `prepend_cfg` already arranges for top-level functions. The matching
    // `define_method` statement in `functions::module_init` carries the identical gate — emitting
    // one without the other leaves `method!(Type::name, n)` naming a fn that was compiled out. ~keep
    let method_cfg = method.rust_cfg_attribute();
    format!(
        "{method_cfg}{trait_allow}fn {}(&self, {params}) -> {return_annotation} {{\n        \
         {body}\n    }}",
        method.name
    )
}

/// Generate an opaque async instance method for Magnus (block on runtime, delegates to self.inner).
#[allow(clippy::too_many_arguments)]
fn gen_opaque_async_instance_method(
    typ: &TypeDef,
    method: &MethodDef,
    mapper: &MagnusMapper,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    core_import: &str,
    needs_mutex: bool,
) -> String {
    use crate::codegen::shared;
    let params = function_params(&method.params, &|ty| magnus_param_signature_type(ty, mapper));
    let return_type = crate::backends::magnus::type_map::exposed_type(&method.return_type);
    let return_annotation = mapper.wrap_return(&return_type, ASYNC_RETURN_IS_FALLIBLE);

    let is_ref_mut_receiver = matches!(method.receiver, Some(crate::core::ir::ReceiverKind::RefMut));
    let can_delegate = !method.sanitized
        && (!is_ref_mut_receiver || needs_mutex)
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && shared::is_delegatable_param(&p.ty, opaque_types))
        && shared::is_delegatable_return(&method.return_type);

    let body = if can_delegate {
        let preamble = build_method_preamble(&method.params, opaque_types, core_import);
        let needs_let_bindings = !preamble.is_empty();
        let call_args = if needs_let_bindings {
            generators::gen_call_args_with_let_bindings_json_str(&method.params, opaque_types)
        } else {
            generators::gen_call_args(&method.params, opaque_types)
        };
        let refs_preamble = preamble;
        let has_mut_methods = typ
            .methods
            .iter()
            .any(|m| matches!(m.receiver.as_ref(), Some(ReceiverKind::RefMut)));
        let inner_setup = if has_mut_methods {
            "let inner = self.inner.lock().unwrap();\n        ".to_string()
        } else {
            "let inner = self.inner.clone();\n        ".to_string()
        };
        let core_call = format!("inner.{}({})", method.name, call_args);
        let result_wrap = super::method_result_wrap::method_bytes_result(method, "result").unwrap_or_else(|| {
            generators::wrap_return_with_mutex(
                "result",
                &method.return_type,
                type_name,
                opaque_types,
                mutex_types,
                true,
                method.returns_ref,
                method.returns_cow,
            )
        });
        if method.error_type.is_some() {
            format!(
                "{refs_preamble}{inner_setup}let result = alef_magnus_run_without_gvl(move || {{ let _async_guard = alef_magnus_enter_async_runtime(); alef_magnus_runtime().block_on(async {{ {core_call}.await }}) }});\n        \
                 let result = result.map_err(alef_magnus_err)?;\n        \
                 Ok({result_wrap})"
            )
        } else {
            format!(
                "{refs_preamble}{inner_setup}let result = alef_magnus_run_without_gvl(move || {{ let _async_guard = alef_magnus_enter_async_runtime(); alef_magnus_runtime().block_on(async {{ {core_call}.await }}) }});\n        \
                 {result_wrap}"
            )
        }
    } else {
        gen_magnus_unimplemented_body(
            &method.return_type,
            &format!("{}_async", method.name),
            ASYNC_RETURN_IS_FALLIBLE,
        )
    };
    // See `gen_opaque_instance_method`. The registration side names `{method}_async`, and
    // `module_init` gates that statement on this same `method.cfg`. ~keep
    let method_cfg = method.rust_cfg_attribute();
    format!(
        "{method_cfg}fn {}_async(&self, {params}) -> {return_annotation} {{\n        \
         {body}\n    \
         }}",
        method.name
    )
}

/// Generate a Magnus-wrapped struct definition using the shared TypeMapper.
///
/// `delegate_deserialize` must only be true when the caller has already confirmed (via the same
/// "core→binding convertible" set that gates `gen_from_core_to_binding_filtered`) that
/// `From<core::Type> for {{ struct_name }}` will also be emitted this run -- see
/// `crate::codegen::generators::struct_wants_deserialize_delegation`'s doc comment for why this
/// function cannot safely make that call on its own.
///
/// `struct_def.rs.jinja` renders the struct declaration AND its companion impls
/// (`IntoValueFromNative`, `magnus::TryConvert`, `TryConvertOwned`, and -- when
/// `delegate_deserialize` -- a delegating `Deserialize`) as one multi-item block. A `#[cfg(...)]`
/// attribute only binds to the single item immediately following it, so `typ.cfg` is threaded
/// into the template itself (repeated before every item there) and applied again here to the
/// separately-appended delegating-`Deserialize` impl -- gating the returned string at the call
/// site (a single `#[cfg]` prepended to the whole blob) would gate only the struct declaration
/// and leave the impls unconditionally referencing a type the core crate never compiled in. ~keep
#[allow(clippy::too_many_arguments)]
pub(super) fn gen_struct(
    typ: &TypeDef,
    mapper: &MagnusMapper,
    opaque_types: &AHashSet<String>,
    module_name: &str,
    core_import: &str,
    generates_default: bool,
    trait_bridges: &[TraitBridgeConfig],
    delegate_deserialize: bool,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    let class_path = format!("{}::{}", module_name, typ.name);

    let filtered_fields: Vec<FieldDef> = typ
        .fields
        .iter()
        .filter(|f| !f.binding_excluded)
        .filter(|f| !is_thread_unsafe_field(f, trait_bridges))
        .cloned()
        .collect();

    let fields: Vec<minijinja::Value> = filtered_fields
        .iter()
        .map(|field| {
            let field_type = if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
                mapper.optional(&mapper.map_type(&field.ty))
            } else {
                mapper.map_type(&field.ty)
            };
            // ~keep Delegates to the same predicate the free `fn default_timeout()` emitter
            // gates on (`super::field_wants_default_timeout`), so this attribute can never
            // reference a function the module decided not to generate — see that function's
            // doc comment for the disagreement this closes.
            let wants_default_timeout = super::field_wants_default_timeout(field);
            let wire_name = crate::codegen::naming::wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                typ.serde_rename_all.as_deref(),
            );
            crate::alef_context! {
                serde_rename => (wire_name != field.name).then(|| format!("{wire_name:?}")),
                name => &field.name,
                field_type => &field_type,
                wants_default_timeout => wants_default_timeout,
                // A field whose own type is conditionally compiled (e.g. an `Option<T>` field
                // where `T` itself carries `#[cfg(feature = "...")]`) must repeat that same
                // gate here, or the struct declaration references a type the core crate may
                // not have compiled in -- the same "definition vs. reference" gap `typ.cfg`
                // closes for the struct as a whole, just at field granularity. ~keep
                cfg => field.cfg.as_deref(),
            }
        })
        .collect();

    let typ_cfg = typ.cfg.as_deref();
    let carried_fields: Vec<minijinja::Value> = crate::codegen::skipped_fields::carried_skipped_fields(typ)
        .map(|field| {
            let field_type =
                crate::codegen::skipped_fields::carried_core_type(field, core_import, Some(type_paths), &[]);
            crate::alef_context! {
                name => crate::codegen::skipped_fields::carried_field_name(&field.name),
                field_type => field_type,
            }
        })
        .collect();
    let cached_fields: Vec<String> = super::cached_getters::cached_fields(typ, opaque_types, trait_bridges)
        .iter()
        .map(|cached| super::cached_getters::cache_field_name(&cached.field.name))
        .collect();
    let mut rendered = crate::backends::magnus::template_env::render(
        "struct_def.rs.jinja",
        crate::alef_context! {
            struct_name => &typ.name,
            class_path => &class_path,
            fields => &fields,
            carried_fields => &carried_fields,
            cached_fields => &cached_fields,
            has_default => typ.has_default,
            generates_default => generates_default,
            delegate_deserialize => delegate_deserialize,
            has_sensitive => filtered_fields.iter().any(|field| field.sensitive),
            cfg => typ_cfg,
        },
    );
    if carried_fields.is_empty() {
        rendered.push_str(&generators::gen_redacted_struct_debug_impl(
            &typ.name,
            typ_cfg,
            filtered_fields.iter(),
        ));
    } else {
        rendered.push_str(&generators::gen_struct_debug_impl(
            &typ.name,
            typ_cfg,
            filtered_fields.iter(),
        ));
    }
    if delegate_deserialize {
        let deserialize_impl = generators::gen_delegating_deserialize_impl(typ, core_import, "", &[]);
        rendered.push_str(&super::prepend_cfg(typ_cfg, deserialize_impl));
    }
    rendered
}

/// Generate Magnus methods for a struct.
pub(super) fn gen_struct_methods(
    typ: &TypeDef,
    mapper: &MagnusMapper,
    opaque_types: &AHashSet<String>,
    core_import: &str,
    _generates_default: bool,
    trait_bridges: &[TraitBridgeConfig],
    types_with_default: &std::collections::HashSet<&str>,
) -> String {
    let mut impl_builder = ImplBuilder::new(&typ.name);
    let cached_fields = super::cached_getters::cached_fields(typ, opaque_types, trait_bridges);
    let cached_field_kinds: ahash::AHashMap<&str, super::cached_getters::CacheKind> = cached_fields
        .iter()
        .map(|cached| (cached.field.name.as_str(), cached.kind))
        .collect();

    if !typ.fields.is_empty() {
        let map_fn = |ty: &crate::core::ir::TypeRef| mapper.map_type(ty);

        let filtered_fields: Vec<FieldDef> = typ
            .fields
            .iter()
            .filter(|f| !f.binding_excluded || crate::codegen::skipped_fields::is_carried_skipped_field(f))
            .filter(|f| !is_thread_unsafe_field(f, trait_bridges))
            .cloned()
            .collect();

        if !filtered_fields.is_empty() {
            let mut filtered_typ = typ.clone();
            filtered_typ.fields = filtered_fields.clone();
            let config_method =
                crate::codegen::config_gen::gen_magnus_kwargs_constructor(&filtered_typ, &map_fn, types_with_default);
            impl_builder.add_method(&super::cached_getters::init_caches_in_constructor(
                &config_method,
                &cached_fields,
            ));
        }
    }

    let mut emitted_field_names: AHashSet<&str> = AHashSet::default();
    for field in binding_fields(&typ.fields) {
        if is_thread_unsafe_field(field, trait_bridges) {
            continue;
        }
        emitted_field_names.insert(field.name.as_str());
        // A field's own `#[cfg(...)]` (e.g. an `Option<T>` field whose `T` is itself
        // conditionally compiled) must gate its accessor the same way the struct declaration
        // now gates the field itself, or the accessor's body (`self.{field}`) references a
        // struct member that may not exist under this build's feature set. ~keep
        impl_builder.add_method(&super::prepend_cfg(
            field.cfg.as_deref(),
            gen_field_accessor(field, mapper, cached_field_kinds.get(field.name.as_str()).copied()),
        ));
    }

    for method in &typ.methods {
        if !method.is_static {
            // A field accessor and a sync instance method with the same name both mint
            // `fn {name}(&self)` in this one impl block, which rustc rejects with `E0592`.
            // The accessor is emitted first and wins. Async methods are exempt: they are
            // named `{name}_async`, so they cannot collide. ~keep
            if !method.is_async && emitted_field_names.contains(method.name.as_str()) {
                continue;
            }
            if method.is_async {
                impl_builder.add_method(&gen_async_instance_method(
                    method,
                    mapper,
                    typ,
                    opaque_types,
                    core_import,
                ));
            } else {
                impl_builder.add_method(&gen_instance_method(method, mapper, typ, opaque_types, core_import));
            }
        }
    }

    if has_content_string_field(typ) {
        let content_field = binding_fields(&typ.fields).find(|f| f.name == "content").unwrap();
        let is_optional = matches!(&content_field.ty, TypeRef::Optional(_)) || content_field.optional;
        // `content` is a `String` (or `Option<String>`), never a mirrored value, so it keeps the
        // plain getter and `to_s` stays a `String` — caching it would change the returned object
        // for no deep-work saving. ~keep
        let body = if is_optional {
            "self.content.clone().unwrap_or_default()".to_string()
        } else {
            "self.content.clone()".to_string()
        };
        impl_builder.add_method(&format!(
            "#[allow(clippy::should_implement_trait)]\n    fn to_s(&self) -> String {{\n        {body}\n    }}"
        ));
    }

    impl_builder.build()
}

/// Generate a field accessor method.
///
/// A field whose conversion does real deep work returns the cached Ruby object instead of cloning
/// the value again on every read (see `super::cached_getters`); a cheap field keeps its direct
/// getter.
fn gen_field_accessor(
    field: &FieldDef,
    mapper: &MagnusMapper,
    cache: Option<super::cached_getters::CacheKind>,
) -> String {
    use super::cached_getters::CacheKind;
    let return_type = if field.optional {
        let inner_ty = match &field.ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            ty => ty,
        };
        mapper.optional(&crate::backends::magnus::type_map::exposed_type(inner_ty))
    } else {
        crate::backends::magnus::type_map::exposed_type(&field.ty)
    };

    let value_expr = if let Some(converted) = crate::backends::magnus::type_map::bytes_to_ruby(
        &format!("self.{}", field.name),
        &field.ty,
        field.optional,
        true,
    ) {
        converted
    } else if is_primitive_copy(&field.ty) {
        format!("self.{}", field.name)
    } else {
        format!("self.{}.clone()", field.name)
    };

    let allow_attr = if field.name.starts_with("from_") || field.name.starts_with("to_") {
        "#[allow(clippy::wrong_self_convention)]\n    "
    } else {
        ""
    };

    if let Some(kind) = cache {
        // The mirror is immutable after construction, so the converted object is built once and
        // reused (#1044). A wrapper is shared directly; a container is copied per read so the
        // caller cannot mutate the document through the returned Array/Hash. ~keep
        let cache_field = super::cached_getters::cache_field_name(&field.name);
        let fetch = match kind {
            CacheKind::Wrapper => "fetch_or_store",
            CacheKind::Container => "fetch_or_rebuild",
        };
        return format!(
            "{allow_attr}fn {}(&self) -> magnus::Value {{\n        \
             self.{cache_field}.{fetch}(|ruby| magnus::IntoValue::into_value_with({value_expr}, ruby))\n    \
             }}",
            field.name
        );
    }

    format!(
        "{allow_attr}fn {}(&self) -> {} {{\n        {}\n    }}",
        field.name, return_type, value_expr
    )
}

/// Check if a type is a Copy type (primitives and unit).
fn is_primitive_copy(ty: &crate::core::ir::TypeRef) -> bool {
    matches!(
        ty,
        crate::core::ir::TypeRef::Primitive(_) | crate::core::ir::TypeRef::Unit
    )
}

/// Generate an instance method binding for a non-opaque struct.
fn gen_instance_method(
    method: &MethodDef,
    mapper: &MagnusMapper,
    typ: &TypeDef,
    opaque_types: &AHashSet<String>,
    core_import: &str,
) -> String {
    use crate::codegen::shared;
    let params = function_params(&method.params, &|ty| magnus_param_signature_type(ty, mapper));
    let return_type = crate::backends::magnus::type_map::exposed_type(&method.return_type);
    let return_annotation = mapper.wrap_return(&return_type, method.error_type.is_some());

    let can_delegate = !method.sanitized
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && generators::is_simple_non_opaque_param(&p.ty))
        && shared::is_delegatable_return(&method.return_type);

    let needs_mut_receiver = method.receiver == Some(ReceiverKind::RefMut);

    let body = if can_delegate {
        let call_args = generators::gen_call_args(&method.params, opaque_types);
        let parameter_conversions = crate::backends::magnus::type_map::bytes_params_preamble(&method.params);
        let field_conversions = if needs_mut_receiver {
            generators::gen_lossy_binding_to_core_fields_mut(typ, core_import, false, opaque_types, false, false, &[])
        } else {
            generators::gen_lossy_binding_to_core_fields(typ, core_import, false, opaque_types, false, false, &[])
        };
        let core_call = format!("core_self.{}({})", method.name, call_args);
        // `core_self` is owned Rust data, so the call can run detached; a borrowed return cannot
        // cross the closure boundary and keeps the GVL. ~keep
        let core_call = if method.returns_ref || method.returns_cow {
            core_call
        } else {
            format!("alef_magnus_run_without_gvl(move || {core_call})")
        };
        let result_wrap = non_opaque_method_result_wrap(method);
        if method.error_type.is_some() {
            let ok = super::method_result_wrap::method_bytes_result(method, "result")
                .unwrap_or_else(|| format!("result{result_wrap}"));
            format!(
                "{parameter_conversions}{field_conversions}let result = {core_call}.map_err(alef_magnus_err)?;\n        Ok({ok})"
            )
        } else if let Some(bytes) = super::method_result_wrap::method_bytes_result(method, &format!("({core_call})")) {
            format!("{parameter_conversions}{field_conversions}{bytes}")
        } else {
            format!("{parameter_conversions}{field_conversions}{core_call}{result_wrap}")
        }
    } else {
        gen_magnus_unimplemented_body(&method.return_type, &method.name, method.error_type.is_some())
    };
    let self_recv = if needs_mut_receiver { "&mut self" } else { "&self" };
    // See `gen_opaque_instance_method` for why the gate is re-emitted rather than filtered. ~keep
    let method_cfg = method.rust_cfg_attribute();
    crate::backends::magnus::template_env::render(
        "instance_method.rs.jinja",
        crate::alef_context! {
            method_cfg => method_cfg,
            trait_method => generators::is_trait_method_name(&method.name),
            unused_variables => !can_delegate,
            borrowed_consuming_method => method.receiver == Some(ReceiverKind::Owned)
                && method.name.starts_with("into_"),
            name => method.name,
            self_recv => self_recv,
            params => params,
            return_annotation => return_annotation,
            body => body,
        },
    )
    .trim_end()
    .to_string()
}

/// Generate an async instance method binding for Magnus (block on runtime).
fn gen_async_instance_method(
    method: &MethodDef,
    mapper: &MagnusMapper,
    typ: &TypeDef,
    opaque_types: &AHashSet<String>,
    core_import: &str,
) -> String {
    use crate::codegen::shared;
    let params = function_params(&method.params, &|ty| magnus_param_signature_type(ty, mapper));
    let return_type = crate::backends::magnus::type_map::exposed_type(&method.return_type);
    let return_annotation = mapper.wrap_return(&return_type, ASYNC_RETURN_IS_FALLIBLE);

    let can_delegate = !method.sanitized
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && generators::is_simple_non_opaque_param(&p.ty))
        && shared::is_delegatable_return(&method.return_type);

    let body = if can_delegate {
        let call_args = generators::gen_call_args(&method.params, opaque_types);
        let parameter_conversions = crate::backends::magnus::type_map::bytes_params_preamble(&method.params);
        let field_conversions =
            generators::gen_lossy_binding_to_core_fields(typ, core_import, false, opaque_types, false, false, &[]);
        let result_wrap = non_opaque_method_result_wrap(method);
        let ok = super::method_result_wrap::method_bytes_result(method, "result")
            .unwrap_or_else(|| format!("result{result_wrap}"));
        if method.error_type.is_some() {
            format!(
                "{parameter_conversions}{field_conversions}let result = alef_magnus_run_without_gvl(move || {{ let _async_guard = alef_magnus_enter_async_runtime(); alef_magnus_runtime().block_on(async {{ core_self.{name}({call_args}).await }}) }});\n        \
                 let result = result.map_err(alef_magnus_err)?;\n        \
                 Ok({ok})",
                name = method.name
            )
        } else {
            format!(
                "{parameter_conversions}{field_conversions}let result = alef_magnus_run_without_gvl(move || {{ let _async_guard = alef_magnus_enter_async_runtime(); alef_magnus_runtime().block_on(async {{ core_self.{name}({call_args}).await }}) }});\n        \
                 {ok}",
                name = method.name
            )
        }
    } else {
        gen_magnus_unimplemented_body(
            &method.return_type,
            &format!("{}_async", method.name),
            ASYNC_RETURN_IS_FALLIBLE,
        )
    };
    // See `gen_opaque_instance_method`. The registration side names `{method}_async`, and
    // `module_init` gates that statement on this same `method.cfg`. ~keep
    let method_cfg = method.rust_cfg_attribute();
    format!(
        "{method_cfg}fn {}_async(&self, {params}) -> {return_annotation} {{\n        \
         {body}\n    \
         }}",
        method.name
    )
}

mod gen_enum;

#[cfg(test)]
pub(super) use gen_enum::gen_enum;
pub(crate) use gen_enum::is_native_payload_enum;
pub(super) use gen_enum::{
    data_enum_variant_constructor_registrations, gen_data_enum_variant_constructors, gen_enum_with_module,
};

/// Generate a From impl for binding → core conversion that excludes thread-unsafe fields.
///
/// Fields whose type references a bridge handle (e.g. `VisitorHandle`) are dropped via
/// `ConversionConfig::exclude_types`, which filters at codegen time. The previous
/// post-processing line filter broke when the IR's `cfg` was stripped for active
/// features, leaving the field present and emitted into the From body.
pub(super) fn gen_from_binding_to_core_filtered(
    typ: &TypeDef,
    core_import: &str,
    trait_bridges: &[TraitBridgeConfig],
) -> String {
    if !binding_fields(&typ.fields).any(|field| is_thread_unsafe_field(field, trait_bridges)) {
        return crate::codegen::conversions::gen_from_binding_to_core(typ, core_import);
    }

    let exclude_owned: Vec<String> = trait_bridges
        .iter()
        .filter_map(|bridge| bridge.type_alias.clone())
        .collect();
    let cfg = crate::codegen::conversions::ConversionConfig {
        exclude_types: exclude_owned.as_slice(),
        ..Default::default()
    };
    crate::codegen::conversions::gen_from_binding_to_core_cfg(typ, core_import, &cfg)
}

/// Generate a From impl for core → binding conversion that excludes thread-unsafe fields.
/// Mirrors `gen_from_binding_to_core_filtered` for the opposite direction.
pub(super) fn gen_from_core_to_binding_filtered(
    typ: &TypeDef,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    trait_bridges: &[TraitBridgeConfig],
) -> String {
    let mut conversion = if !binding_fields(&typ.fields).any(|field| is_thread_unsafe_field(field, trait_bridges)) {
        crate::codegen::conversions::gen_from_core_to_binding(typ, core_import, opaque_types)
    } else {
        let exclude_owned: Vec<String> = trait_bridges
            .iter()
            .filter_map(|bridge| bridge.type_alias.clone())
            .collect();
        let cfg = crate::codegen::conversions::ConversionConfig {
            exclude_types: exclude_owned.as_slice(),
            opaque_types: Some(opaque_types),
            ..Default::default()
        };
        crate::codegen::conversions::gen_from_core_to_binding_cfg(typ, core_import, opaque_types, &cfg)
    };
    conversion = move_owned_optional_strings(typ, conversion);
    let cached = super::cached_getters::cached_fields(typ, opaque_types, trait_bridges);
    super::cached_getters::init_caches_in_struct_literal(&conversion, &cached)
}

/// #1047: the `From<core>` impl consumes the core value, so an owned `Option<String>` field can
/// move out of it. The shared conversion already moves a bare owned `String` and a `Vec<String>`;
/// this closes the optional shape it still converts with `v.to_string()`. A borrowed `Cow`
/// (`core_wrapper != None`) keeps the conversion, exactly like the bare-String case.
fn move_owned_optional_strings(typ: &TypeDef, conversion: String) -> String {
    use crate::core::ir::CoreWrapper;
    if typ.has_lifetime_params {
        return conversion;
    }
    let mut out = conversion;
    for field in binding_fields(&typ.fields) {
        if field.core_wrapper != CoreWrapper::None || field.newtype_wrapper.is_some() || field.is_boxed {
            continue;
        }
        // IR models a plain `Option<String>` as `ty: String, optional: true`; a genuinely nested
        // option is `ty: Optional(String)` and goes through `.flatten()`.
        let optional_owned_string = (field.optional && matches!(&field.ty, TypeRef::String))
            || matches!(&field.ty, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::String));
        if !optional_owned_string {
            continue;
        }
        // A flattened `Option<Option<String>>` field converts through `.flatten()` first.
        let bare = format!("val.{}", field.name);
        let candidates = [
            format!("{bare}.map(|v| v.to_string())"),
            format!("{bare}.flatten().map(|v| v.to_string())"),
        ];
        for candidate in candidates {
            let replacement = candidate.trim_end_matches(".map(|v| v.to_string())").to_string();
            out = out.replace(&candidate, &replacement);
        }
    }
    out
}

/// Generate a Magnus-specific Default impl that delegates to the core type's Default.
/// This is used for structs with has_default=true to ensure proper defaults are used
/// instead of field-level Default::default() which may not match the core's semantics
/// (e.g., SecurityLimits uses 0 for usize fields but core defaults them to 500MB/100/10K).
pub(super) fn gen_magnus_default_impl(typ: &TypeDef, core_import: &str) -> String {
    let core_path = crate::codegen::conversions::core_type_path(typ, core_import);
    format!(
        "impl Default for {} {{\n    \
         fn default() -> Self {{\n        \
         {core_path}::default().into()\n    \
         }}\n}}\n",
        typ.name
    )
}

/// Generate an explicit Default impl for a binding struct using field-level defaults.
/// This is used when the struct has field-level defaults (e.g., from typed_default)
/// that don't match what the derived Default would produce. Uses the same defaults
/// as the kwargs constructor. Filters out thread-unsafe fields like the struct definition does.
///
/// `types_with_default` is the set of type names known to implement `Default` (via derive or
/// manual `impl`), i.e. every `TypeDef.name` in the surface with `has_default == true`. A field
/// with no default annotation of its own (`typed_default: None`, `default: None`) has no
/// legitimate default value to synthesize unless its own type provides one; the untyped
/// fallback table in `default_value_for_field` cannot see that distinction; it renders
/// `{Type}::default()` for any `Named` field regardless of whether `Type` actually has a
/// `Default` impl. One field having a real default (e.g. a `#[serde(default)]` string) does not
/// make every *other* required field in the same struct defaultable, so this function must bail
/// out of the whole impl rather than emit a call the target type cannot satisfy. ~keep
pub(super) fn gen_struct_default_impl_explicit(
    typ: &TypeDef,
    type_mapper: &dyn Fn(&TypeRef) -> String,
    opaque_types: &AHashSet<String>,
    trait_bridges: &[TraitBridgeConfig],
    types_with_default: &std::collections::HashSet<&str>,
) -> Option<String> {
    let filtered_fields: Vec<FieldDef> = typ
        .fields
        .iter()
        .filter(|f| !f.binding_excluded && !is_thread_unsafe_field(f, trait_bridges))
        .cloned()
        .collect();

    let is_update_struct = typ.name.ends_with("Update");

    let has_non_trivial_default = filtered_fields.iter().any(|field| {
        !matches!(&field.ty, TypeRef::Optional(_)) && (field.typed_default.is_some() || field.default.is_some())
    });

    if !has_non_trivial_default && !is_update_struct {
        return None;
    }

    let has_undefaultable_required_field = filtered_fields.iter().any(|field| {
        if matches!(&field.ty, TypeRef::Optional(_)) || field.optional {
            return false;
        }
        if field.typed_default.is_some() || field.default.is_some() {
            return false;
        }
        matches!(&field.ty, TypeRef::Named(name) if !types_with_default.contains(name.as_str()))
    });

    if has_undefaultable_required_field {
        return None;
    }

    let field_assignments: Vec<String> = filtered_fields
        .iter()
        .map(|field| {
            if matches!(&field.ty, TypeRef::Optional(_)) || field.optional {
                format!("{}: None", field.name)
            } else {
                let binding_type = if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
                    format!("Option<{}>", type_mapper(&field.ty))
                } else {
                    type_mapper(&field.ty)
                };

                let binding_ty = if binding_type == "String" && matches!(&field.ty, TypeRef::Json) {
                    TypeRef::String
                } else if binding_type == "String" {
                    match &field.ty {
                        TypeRef::String => TypeRef::String,
                        _ => field.ty.clone(),
                    }
                } else {
                    field.ty.clone()
                };

                // ~keep Must be the type-aware entry point, not `default_value_for_field`. This
                // impl exists precisely because the struct has field-level defaults that differ
                // from the derived Default, so the context-free fallback would emit
                // `Default::default()` here and defeat the whole purpose: `GridCell.default()`
                // returned row_span 0 while the kwargs constructor returned the real 1.
                let default_val = crate::codegen::config_gen::default_value_for_field_in_type(
                    &FieldDef {
                        ty: binding_ty,
                        ..field.clone()
                    },
                    "rust",
                    typ,
                );
                format!("{}: {}", field.name, default_val)
            }
        })
        .collect();

    let cache_assignments: Vec<String> = super::cached_getters::cached_fields(typ, opaque_types, trait_bridges)
        .iter()
        .map(|cached| {
            format!(
                "{}: Default::default()",
                super::cached_getters::cache_field_name(&cached.field.name)
            )
        })
        .collect();
    let mut assignments = field_assignments;
    assignments.extend(cache_assignments);
    assignments.extend(
        crate::codegen::skipped_fields::carried_skipped_fields(typ).map(|field| {
            format!(
                "{}: None",
                crate::codegen::skipped_fields::carried_field_name(&field.name)
            )
        }),
    );

    Some(format!(
        "impl Default for {} {{\n    fn default() -> Self {{\n        Self {{\n            {},\n        }}\n    }}\n}}\n",
        typ.name,
        assignments.join(",\n            ")
    ))
}

#[cfg(test)]
mod enum_repr_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod clippy_tests;
