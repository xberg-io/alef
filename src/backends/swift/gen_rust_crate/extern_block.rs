//! Emits `extern "Rust"` blocks for the `#[swift_bridge::bridge]` module.
//!
//! Covers type declarations, enum declarations, and top-level function declarations.
//! Trait bridge extern blocks live in `trait_bridge.rs`.

use crate::backends::swift::gen_rust_crate::argument_assignment::{Assignment, assignment};
use crate::backends::swift::gen_rust_crate::bridge_error::result_type;
use crate::backends::swift::gen_rust_crate::default_construction::EnumKinds;
use crate::backends::swift::gen_rust_crate::owned_vec;
use crate::backends::swift::gen_rust_crate::type_bridge::{
    bridge_result_ok_type_with_handles, bridge_type_enum_and_serde_struct_aware, bridge_type_enum_aware,
    bridge_type_enum_aware_ref, bridge_type_with_handles, field_needs_json_bridge, forces_fallible_argument_bridge,
    is_vec_of_enum, method_bridge_param_type, needs_json_bridge,
};
use crate::backends::swift::gen_rust_crate::wrappers::is_unbridgeable_getter;
use crate::codegen::conversions::helpers::{is_explicit_newtype, is_legacy_scalar_newtype};
use crate::core::config::AdapterConfig;
use crate::core::ir::{CoreWrapper, EnumDef, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};
use crate::core::keywords::swift_ident;
use heck::{ToLowerCamelCase, ToPascalCase, ToSnakeCase};
use std::collections::{BTreeSet, HashMap, HashSet};

/// Returns the subset of `ty.fields` that appear in the swift-bridge constructor extern
/// (filters out fields marked `binding_excluded`, any field key listed in `exclude_fields`,
/// and any field whose `#[cfg(...)]` condition is not satisfied by the configured features).
///
/// Order matches `ty.fields` — the positional argument order swift-bridge uses to emit
/// the generated `convenience init(_ a, _ b, ...)`.
pub(crate) fn constructor_fields<'a>(
    ty: &'a TypeDef,
    exclude_fields: &HashSet<String>,
    configured_features: &std::collections::HashSet<&str>,
) -> Vec<&'a FieldDef> {
    ty.fields
        .iter()
        .filter(|f| {
            let field_key = format!("{}.{}", ty.name, f.name.to_snake_case());
            !f.binding_excluded
                && !exclude_fields.contains(&field_key)
                && super::feature_gate::cfg_satisfied(f.cfg.as_deref(), configured_features)
        })
        .collect()
}

/// Returns `true` when `emit_extern_block_for_type` will emit a `#[swift_bridge(init)]`
/// constructor extern for `ty`. Mirrors the gating logic inside `emit_extern_block_for_type`
/// so callers (gen_bindings.rs `intoRust()` emission) can detect the presence of a
/// matching bulk constructor without re-running the whole emitter.
pub(crate) fn has_constructor_extern(
    ty: &TypeDef,
    exclude_fields: &HashSet<String>,
    configured_features: &std::collections::HashSet<&str>,
    enum_kinds: EnumKinds<'_, '_>,
    _parent_first_class: bool,
) -> bool {
    let fields = constructor_fields(ty, exclude_fields, configured_features);
    if fields.is_empty() {
        return false;
    }
    if fields
        .iter()
        .any(|field| !enum_kinds.supports_compatibility_constructor_field(&field.ty))
    {
        return false;
    }
    // No owned argument can fill a `'static` borrow, no argument may be dropped, and a JSON string
    // decoded inside the constructor cannot lend to a type with a lifetime parameter.
    if fields.iter().any(|field| {
        ty.serde_deserialization.static_borrow_fields.contains(&field.name)
            || !json_param_decodes(field)
            || matches!(assignment(ty, field, &field.name, enum_kinds), Assignment::Impossible)
            || ty.has_lifetime_params && field_needs_json_bridge(&field.ty, field.optional)
    }) {
        return false;
    }
    let all_primitive_fields = fields.iter().all(|f| matches!(f.ty, TypeRef::Primitive(_)));
    if all_primitive_fields {
        return true;
    }
    let has_vec_non_primitive = fields.iter().any(
        |f| matches!(&f.ty, TypeRef::Vec(inner) if !matches!(inner.as_ref(), TypeRef::Primitive(_) | TypeRef::Bytes)),
    );
    let has_non_serde_string_field = !ty.has_serde
        && fields
            .iter()
            .any(|f| matches!(f.ty, TypeRef::String | TypeRef::Path | TypeRef::Json | TypeRef::Char));
    let needs_default_construction = ty.has_serde
        || has_vec_non_primitive
        || has_non_serde_string_field
        || ty.has_stripped_cfg_fields
        || fields
            .iter()
            .any(|f| field_needs_json_bridge(&f.ty, f.optional) || matches!(f.ty, TypeRef::Named(_)));
    !needs_default_construction || ty.has_default
}

/// Whether a constructor over `fields` parses host text, and so returns a `Result`.
///
/// JSON text, the text of a sanitized field and a `char` can be rejected. The extern declaration and the wrapper `fn` both ask
/// here, so they cannot disagree.
pub(crate) fn constructor_rejects(fields: &[&FieldDef]) -> bool {
    fn parses(ty: &TypeRef) -> bool {
        match ty {
            TypeRef::Json | TypeRef::Char => true,
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => parses(inner),
            _ => false,
        }
    }
    fields.iter().any(|field| {
        // A sanitized field arrives as JSON text for a type the bridge does not declare. ~keep
        let sanitized_text = field.sanitized && matches!(field.ty, TypeRef::String | TypeRef::Path);
        sanitized_text || field_needs_json_bridge(&field.ty, field.optional) || parses(&field.ty)
    })
}

/// Whether a constructor is declared and defined for `ty`, whose fields are one signature's.
///
/// The extern declaration and the wrapper `fn` both gate on this, so they cannot disagree.
pub(crate) fn emits_constructor(
    ty: &TypeDef,
    exclude_fields: &HashSet<String>,
    configured_features: &std::collections::HashSet<&str>,
    enum_kinds: EnumKinds<'_, '_>,
) -> bool {
    let recorded_zero_arg = ty.fields.is_empty() && ty.has_default && ty.has_recorded_constructors();
    recorded_zero_arg || has_constructor_extern(ty, exclude_fields, configured_features, enum_kinds, false)
}

/// Whether the wrapper can decode `field` when it crosses the constructor as a JSON string.
///
/// The decode target is the core field's type, so the IR alone must show that it implements
/// `Deserialize`. The owner's serde support proves nothing about it (codecs, skipped fields,
/// hand-written impls, container conversions), so only standard types in standard containers
/// qualify: no user or foreign type, and no `Arc`, `Cow` or `bytes::Bytes` wrapper.
fn json_param_decodes(field: &FieldDef) -> bool {
    if !field_needs_json_bridge(&field.ty, field.optional) {
        return true;
    }
    !field.sanitized
        && matches!(field.core_wrapper, CoreWrapper::None)
        && matches!(field.vec_inner_core_wrapper, CoreWrapper::None)
        && is_std_decodable(&field.ty)
        && field
            .newtype_wrapper
            .as_deref()
            .is_none_or(|wrapper| is_explicit_newtype(wrapper) || is_legacy_scalar_newtype(wrapper, &field.ty))
}

fn is_std_decodable(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Primitive(_) | TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json | TypeRef::Duration => {
            true
        }
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => is_std_decodable(inner),
        TypeRef::Map(key, value) => is_std_decodable(key) && is_std_decodable(value),
        TypeRef::Named(_) | TypeRef::Bytes | TypeRef::Unit => false,
    }
}

pub(crate) fn has_lossless_constructor_extern(
    ty: &TypeDef,
    exclude_fields: &HashSet<String>,
    configured_features: &std::collections::HashSet<&str>,
    enum_kinds: EnumKinds<'_, '_>,
) -> bool {
    has_constructor_extern(ty, exclude_fields, configured_features, enum_kinds, true)
        && constructor_fields(ty, exclude_fields, configured_features)
            .iter()
            .all(|field| enum_kinds.supports_constructor_field(&field.ty))
}

/// The swift-bridge return type that the extern declaration of a field getter uses.
///
/// This is the one place that decides how a getter crosses the bridge, so the extern block and
/// the owned-vector accessor emission (`owned_vec`) read the same answer.
pub(crate) fn getter_bridge_type(
    field: &FieldDef,
    enum_kinds: EnumKinds<'_, '_>,
    no_serde_names: &HashSet<&str>,
    parent_first_class: bool,
    first_class_names: &HashSet<&str>,
    text_types: &HashSet<&str>,
) -> String {
    let enum_set = enum_kinds.all();
    let bridge_ty = bridge_type_enum_and_serde_struct_aware(
        &field.ty,
        enum_set,
        no_serde_names,
        parent_first_class,
        first_class_names,
    );
    if let Some(projected) = super::type_bridge::text_projected_getter_type(field, text_types) {
        projected.to_string()
    } else if field_needs_json_bridge(&field.ty, field.optional) {
        "String".to_string()
    } else if field.optional {
        if is_vec_of_enum(&field.ty, enum_set)
            || (parent_first_class
                && matches!(&field.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(n) if !no_serde_names.contains(n.as_str()) && !first_class_names.contains(n.as_str())))
                && !matches!(&field.ty, TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(n) if enum_set.contains(n.as_str()))))
        {
            "String".to_string()
        } else {
            format!("Option<{bridge_ty}>")
        }
    } else {
        bridge_ty
    }
}

/// One `extern "Rust"` function as swift-bridge sees it.
///
/// `swift_name` is the name of the extern declaration. It differs from `public_name` when the
/// function returns a vector whose elements Swift would read by reference (see `owned_vec`): the
/// extern gets the raw name and a Swift wrapper declares `public_name` on top of it.
pub(crate) struct BridgeFn {
    pub fn_name: String,
    pub swift_name: String,
    pub public_name: String,
    /// Parameter name and bridge type, in order. A method's receiver comes first.
    pub params: Vec<(String, String)>,
    pub return_ty: String,
    pub is_async: bool,
}

fn push_bridge_fn(block: &mut String, bridge_fn: &BridgeFn) {
    if bridge_fn.swift_name != bridge_fn.fn_name {
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_swift_name_attr.jinja",
            crate::alef_context! {
                swift_name => &bridge_fn.swift_name,
            },
        ));
    }
    let params_str = bridge_fn
        .params
        .iter()
        .map(|(name, ty)| format!("{name}: {ty}"))
        .collect::<Vec<_>>()
        .join(", ");
    block.push_str(&crate::backends::swift::template_env::render(
        "extern_fn_decl.jinja",
        crate::alef_context! {
            fn_name => &bridge_fn.fn_name,
            params => &params_str,
            return_type => &bridge_fn.return_ty,
            is_async => bridge_fn.is_async,
        },
    ));
}

/// The extern declaration of an instance method, shared by the extern block and the owned-array
/// wrapper emission so both read the same signature.
pub(crate) fn type_method_bridge_fn(
    ty: &TypeDef,
    method: &crate::core::ir::MethodDef,
    handle_returned_types: &HashSet<String>,
    enum_names: &HashSet<&str>,
) -> BridgeFn {
    let type_snake = ty.name.to_snake_case();
    let method_snake = method.name.to_snake_case();
    let fn_name = format!("{type_snake}_{method_snake}");
    let public_name = swift_ident(&fn_name.to_lower_camel_case());

    let client_receiver = if matches!(method.receiver, Some(crate::core::ir::ReceiverKind::RefMut)) {
        format!("&mut {}", ty.name)
    } else {
        format!("&{}", ty.name)
    };
    let mut params: Vec<(String, String)> = vec![("client".to_string(), client_receiver)];
    for p in &method.params {
        let bridge_ty = method_bridge_param_type(p, enum_names, handle_returned_types, method.is_async);
        params.push((swift_ident(&p.name.to_snake_case()), bridge_ty));
    }

    // This declaration must describe the same forced-fallible signature
    // `emit_type_method_shims` builds for the matching `pub fn`, or swift-bridge reports
    // `error[E0308]`. Both call `forces_fallible_argument_bridge` rather than deciding
    // separately -- see its doc comment for why. An async method is forced fallible as well:
    // its work runs as a spawned task whose `JoinError` must cross the bridge as `Err(String)`
    // rather than leave the Swift continuation unresumed. ~keep
    let forced_fallible = method.is_async
        || forces_fallible_argument_bridge(&method.params, method.error_type.as_ref(), |n| enum_names.contains(n));

    let return_ty = if method.error_type.is_some() || forced_fallible {
        let ok_ty = bridge_result_ok_type_with_handles(&method.return_type, handle_returned_types);
        if matches!(method.return_type, TypeRef::Unit) {
            result_type("()")
        } else {
            result_type(&ok_ty)
        }
    } else {
        bridge_type_with_handles(&method.return_type, handle_returned_types)
    };

    let swift_name = if owned_vec::owned_vec_return(&return_ty).is_some() {
        owned_vec::raw_swift_name(&public_name)
    } else {
        public_name.clone()
    };
    BridgeFn {
        fn_name,
        swift_name,
        public_name,
        params,
        return_ty,
        is_async: method.is_async,
    }
}

/// The extern declaration of a free function, shared like `type_method_bridge_fn`.
pub(crate) fn function_bridge_fn(
    f: &FunctionDef,
    handle_returned_types: &HashSet<String>,
    enum_names: &HashSet<String>,
    capsule_types: &std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
    opaque_types: &ahash::AHashSet<String>,
) -> anyhow::Result<BridgeFn> {
    let fn_name = swift_ident(&f.name.to_snake_case());
    let params: Vec<(String, String)> = f
        .params
        .iter()
        .map(|p| {
            let bridge_ty = bridge_type_enum_aware(&p.ty, enum_names);
            let bridge_ty = if p.optional {
                format!("Option<{bridge_ty}>")
            } else {
                bridge_ty
            };
            (swift_ident(&p.name.to_snake_case()), bridge_ty)
        })
        .collect();

    crate::codegen::mut_writeback::reject_unsupported_writeback(&f.name, &f.params, &f.return_type, opaque_types)?;
    let effective_return_type =
        crate::codegen::mut_writeback::effective_return_type(&f.params, &f.return_type, opaque_types)
            .unwrap_or_else(|| f.return_type.clone());

    let is_capsule_return =
        matches!(&effective_return_type, TypeRef::Named(n) if capsule_types.contains_key(n.as_str()));

    // This declaration must describe the same forced-fallible signature `emit_function_shim`
    // builds for the matching `pub fn`, or swift-bridge reports `error[E0308]`. Both call
    // Async shims are also forced fallible so a spawned task's JoinError crosses the bridge
    // as `Err(String)`. Keep this predicate identical to `emit_function_shim`. ~keep
    let forced_fallible =
        f.is_async || forces_fallible_argument_bridge(&f.params, f.error_type.as_ref(), |n| enum_names.contains(n));

    let return_ty = if is_capsule_return {
        if f.error_type.is_some() || forced_fallible {
            result_type("usize")
        } else {
            "usize".to_string()
        }
    } else if f.error_type.is_some() || forced_fallible {
        let ok_ty = bridge_result_ok_type_with_handles(&effective_return_type, handle_returned_types);
        if matches!(effective_return_type, TypeRef::Unit) {
            result_type("()")
        } else {
            result_type(&ok_ty)
        }
    } else {
        bridge_type_with_handles(&effective_return_type, handle_returned_types)
    };

    let public_name = swift_ident(&f.name.to_lower_camel_case());
    let swift_name = if owned_vec::owned_vec_return(&return_ty).is_some() {
        owned_vec::raw_swift_name(&public_name)
    } else {
        public_name.clone()
    };
    Ok(BridgeFn {
        fn_name,
        swift_name,
        public_name,
        params,
        return_ty,
        is_async: f.is_async,
    })
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_extern_block_for_type(
    ty: &TypeDef,
    exclude_fields: &HashSet<String>,
    type_paths: &HashMap<String, String>,
    no_serde_names: &HashSet<&str>,
    first_class_names: &HashSet<&str>,
    enum_kinds: EnumKinds<'_, '_>,
    text_types: &HashSet<&str>,
    serde_text_types: &HashSet<&str>,
    configured_features: &std::collections::HashSet<&str>,
) -> String {
    let parent_first_class = first_class_names.contains(ty.name.as_str());
    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");
    block.push_str(&crate::backends::swift::template_env::render(
        "extern_type_decl.jinja",
        crate::alef_context! {
            name => &ty.name,
        },
    ));

    block.push_str(&super::constructor_history::emit_externs(
        ty,
        exclude_fields,
        configured_features,
        enum_kinds,
    ));

    for field in &ty.fields {
        if is_unbridgeable_getter(
            ty,
            field,
            exclude_fields,
            type_paths,
            no_serde_names,
            configured_features,
        ) {
            continue;
        }
        if ty.has_serde && !field.serde_skip {
            super::text_projection::emit_extern(field, serde_text_types, &mut block);
        }
        let bridge_ty = getter_bridge_type(
            field,
            enum_kinds,
            no_serde_names,
            parent_first_class,
            first_class_names,
            text_types,
        );
        let name = swift_ident(&field.name.to_snake_case());
        let swift_name = if owned_vec::owned_vec_element(&bridge_ty).is_some() {
            owned_vec::bridge_getter_swift_name(&field.name)
        } else {
            swift_ident(&field.name.to_lower_camel_case())
        };
        if swift_name != name {
            block.push_str(&crate::backends::swift::template_env::render(
                "extern_swift_name_attr.jinja",
                crate::alef_context! {
                    swift_name => &swift_name,
                },
            ));
        }
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_fn_getter.jinja",
            crate::alef_context! {
                name => &name,
                return_type => &bridge_ty,
            },
        ));
    }

    if type_needs_own_block_noop(ty) {
        let type_snake = ty.name.to_snake_case();
        let noop_fn_name = format!("{type_snake}_noop");
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_fn_noop.jinja",
            crate::alef_context! {
                fn_name => &noop_fn_name,
                type_name => &ty.name,
            },
        ));
    }

    block.push_str("    }\n\n");
    block
}

/// Whether an opaque type emitted in its OWN extern block needs a no-op shim method to
/// make swift-bridge synthesize its `$_free` destructor.
///
/// True for opaque types with no visible (non-excluded, non-sanitized, non-static) methods.
/// When true, the extern block declares `fn <type>_noop(client: &Type);` and the matching
/// `pub fn <type>_noop` definition MUST be emitted in `super` (see `deferred_noop::emit_shims`),
/// otherwise the bridge declaration fails to resolve with E0425.
pub(super) fn type_needs_own_block_noop(ty: &TypeDef) -> bool {
    let has_visible_methods = ty
        .methods
        .iter()
        .any(|m| !m.binding_excluded && !m.sanitized && !m.is_static);
    ty.is_opaque && !has_visible_methods
}

pub(crate) fn emit_extern_block_for_enum(en: &EnumDef) -> String {
    // NOTE: swift-bridge 0.1.59 also generates `extension T: Vectorizable`
    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");
    block.push_str(&crate::backends::swift::template_env::render(
        "extern_enum_type.jinja",
        crate::alef_context! {
            name => &en.name,
        },
    ));
    block.push_str("        fn to_string(&self) -> String;\n");
    block.push_str("    }\n\n");
    block
}

/// Emit a separate `extern "Rust"` block with free functions bridging each method of `ty`.
///
/// Each method `fn method_name(self, param: T) -> R` on type `TypeName` becomes a
/// free function `fn type_name_method_name(client: &TypeName, param: T) -> R` in the bridge.
/// The Swift-side name is camelCased: `typeNameMethodName`.
///
/// Skips sanitized methods (their signatures contain types that cannot be bridged).
pub(crate) fn emit_extern_block_for_type_methods(
    ty: &TypeDef,
    handle_returned_types: &std::collections::HashSet<String>,
    enum_names: &std::collections::HashSet<&str>,
) -> Option<String> {
    let bridgeable: Vec<_> = ty.methods.iter().filter(|m| !m.sanitized && !m.is_static).collect();
    if bridgeable.is_empty() {
        return None;
    }

    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");

    for method in &bridgeable {
        let bridge_fn = type_method_bridge_fn(ty, method, handle_returned_types, enum_names);
        push_bridge_fn(&mut block, &bridge_fn);
    }

    block.push_str("    }\n\n");
    Some(block)
}

/// Also emit a `createDefaultClient`-style constructor extern for types with methods,
/// so Swift can instantiate them via `RustBridge.create<TypeName>(apiKey:baseUrl:)`.
pub(crate) fn emit_extern_block_for_type_constructor(ty: &TypeDef) -> Option<String> {
    if ty.methods.iter().all(|m| m.sanitized) {
        return None;
    }
    let type_snake = ty.name.to_snake_case();
    let fn_name = format!("create_{type_snake}");
    let swift_name = swift_ident(&fn_name.to_lower_camel_case());

    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");

    if swift_name != fn_name {
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_swift_name_attr.jinja",
            crate::alef_context! {
                swift_name => &swift_name,
            },
        ));
    }
    block.push_str(&crate::backends::swift::template_env::render(
        "extern_fn_decl.jinja",
        crate::alef_context! {
            fn_name => &fn_name,
            params => "api_key: String, base_url: Option<String>",
            return_type => result_type(&ty.name),
        },
    ));

    block.push_str("    }\n\n");
    Some(block)
}

/// Emit wrapper externs for instance methods on first-class (non-opaque) DTOs.
///
/// First-class DTOs in Swift are value types (Codable structs) that swift-bridge
/// cannot bridge directly as opaque types. Instead, we emit helper externs that
/// marshal self through JSON:
/// - Input: JSON string of self + method parameters
/// - Output: JSON string of return value
///
/// The type a first-class DTO method's parameter crosses the bridge as. The declaration and the
/// wrapper `fn` both ask here, so they cannot disagree.
pub(super) fn dto_method_param_type(p: &ParamDef, enum_names: &std::collections::HashSet<&str>) -> String {
    // Lists and maps cross as JSON text, as `json_params::json_argument` decodes them. ~keep
    if super::json_params::is_json_container(&p.ty) {
        return "String".to_string();
    }
    let bridge_ty = bridge_type_enum_aware_ref(&p.ty, enum_names);
    if p.optional && !needs_json_bridge(&p.ty) {
        format!("Option<{bridge_ty}>")
    } else {
        bridge_ty
    }
}

/// The Rust implementation (in `wrappers/methods.rs`) handles deserialization,
/// calling the actual method, and serializing the result back.
pub(crate) fn emit_extern_block_for_first_class_dto_methods(
    ty: &TypeDef,
    _handle_returned_types: &std::collections::HashSet<String>,
    enum_names: &std::collections::HashSet<&str>,
) -> Option<String> {
    if ty.is_opaque {
        return None;
    }

    let instance_methods: Vec<_> = ty.methods.iter().filter(|m| !m.sanitized && !m.is_static).collect();
    if instance_methods.is_empty() {
        return None;
    }

    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");

    for method in instance_methods {
        let type_snake = ty.name.to_snake_case();
        let method_snake = method.name.to_snake_case();
        let fn_name = format!("{type_snake}_{method_snake}_from_json");
        let swift_name = swift_ident(&fn_name.to_lower_camel_case());

        let mut params: Vec<String> = vec!["json: String".to_string()];
        for p in &method.params {
            // Lists and maps cross as JSON text, as `json_params::json_argument` decodes them. ~keep
            let bridge_ty = dto_method_param_type(p, enum_names);
            let name = swift_ident(&p.name.to_snake_case());
            params.push(format!("{name}: {bridge_ty}"));
        }
        let params_str = params.join(", ");

        let return_ty = result_type("String");

        if swift_name != fn_name {
            block.push_str(&crate::backends::swift::template_env::render(
                "extern_swift_name_attr.jinja",
                crate::alef_context! {
                    swift_name => &swift_name,
                },
            ));
        }
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_fn_decl.jinja",
            crate::alef_context! {
                fn_name => &fn_name,
                params => &params_str,
                return_type => return_ty,
            },
        ));
    }

    block.push_str("    }\n\n");
    Some(block)
}

pub(crate) fn emit_extern_block_for_functions(
    functions: &[FunctionDef],
    handle_returned_types: &HashSet<String>,
    enum_names: &HashSet<String>,
    deferred_empty_handle_types: &BTreeSet<String>,
    capsule_types: &std::collections::HashMap<String, crate::core::config::HostCapsuleTypeConfig>,
    opaque_types: &ahash::AHashSet<String>,
) -> anyhow::Result<String> {
    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");

    // `deferred_empty_handle_types` is a `BTreeSet`, so this already iterates in a stable
    // order -- pairing each `extern_type_decl` with its `extern_fn_noop` deterministically
    // instead of following a `HashSet`'s randomly-seeded order. ~keep
    for ty_name in deferred_empty_handle_types {
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_type_decl.jinja",
            crate::alef_context! {
                name => ty_name,
            },
        ));
        let type_snake = ty_name.to_snake_case();
        let noop_fn_name = format!("{type_snake}_noop");
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_fn_noop.jinja",
            crate::alef_context! {
                fn_name => &noop_fn_name,
                type_name => ty_name,
            },
        ));
    }
    if !deferred_empty_handle_types.is_empty() {
        block.push('\n');
    }

    for f in functions {
        let bridge_fn = function_bridge_fn(f, handle_returned_types, enum_names, capsule_types, opaque_types)?;
        push_bridge_fn(&mut block, &bridge_fn);
    }

    block.push_str("    }\n\n");
    Ok(block)
}

/// Emit phantom extern "Rust" declarations for Vec<T> for all opaque types so that
/// swift-bridge-build emits the full suite of C ABI symbols for Vec operations.
///
/// Returns empty string if there are no types to register.
pub(crate) fn emit_extern_block_for_vec_accessors(visible_types: &[&TypeDef], visible_enums: &[&EnumDef]) -> String {
    if visible_types.is_empty() && visible_enums.is_empty() {
        return String::new();
    }

    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");
    block.push_str("        // Phantom Vec<T> functions: swift-bridge-build must emit the full Vec support\n");
    block.push_str(
        "        // C ABI symbols (__swift_bridge__$Vec_T$new, drop, push, pop, get, get_mut, as_ptr, len)\n",
    );
    block.push_str("        // which the auto-generated Swift Vec<T> conformances reference.\n");
    block.push_str("        //\n");
    block.push_str("        // swift-bridge 0.1.59 only emits these when Vec<T> appears as a return type\n");
    block.push_str("        // in an extern block. Without these phantom functions, Swift linker fails when\n");
    block.push_str("        // trying to construct or manipulate Vec<T> of opaque types.\n");
    block.push_str("        //\n");
    block.push_str("        // These declarations are paired with phantom_impl functions below the bridge module.\n");

    for ty in visible_types {
        let type_snake = ty.name.to_snake_case();
        block.push_str(&crate::backends::swift::template_env::render(
            "rust_phantom_vec_decl.rs.jinja",
            crate::alef_context! {
                type_snake => &type_snake,
                type_name => &ty.name,
            },
        ));
    }
    for en in visible_enums {
        let enum_snake = en.name.to_snake_case();
        block.push_str(&crate::backends::swift::template_env::render(
            "rust_phantom_vec_decl.rs.jinja",
            crate::alef_context! {
                type_snake => &enum_snake,
                type_name => &en.name,
            },
        ));
    }

    block.push_str("    }\n\n");
    block
}

/// Emit the phantom Vec accessor implementations OUTSIDE the swift-bridge module.
///
/// These paired with the extern declarations emitted by `emit_extern_block_for_vec_accessors`.
/// swift-bridge-build sees the extern declarations and generates the C ABI symbols,
/// and these implementations satisfy the linker.
pub(crate) fn emit_phantom_vec_impl(visible_types: &[&TypeDef], visible_enums: &[&EnumDef]) -> String {
    if visible_types.is_empty() && visible_enums.is_empty() {
        return String::new();
    }

    let mut out = String::new();
    for ty in visible_types {
        if let Some(cfg) = ty.cfg.as_deref() {
            out.push_str(&format!("#[cfg({cfg})]\n"));
        }
        let type_snake = ty.name.to_snake_case();
        out.push_str(&crate::backends::swift::template_env::render(
            "rust_phantom_vec_impl.rs.jinja",
            crate::alef_context! {
                type_snake => &type_snake,
                type_name => &ty.name,
            },
        ));
    }
    for en in visible_enums {
        if let Some(cfg) = en.cfg.as_deref() {
            out.push_str(&format!("#[cfg({cfg})]\n"));
        }
        let enum_snake = en.name.to_snake_case();
        out.push_str(&crate::backends::swift::template_env::render(
            "rust_phantom_vec_impl.rs.jinja",
            crate::alef_context! {
                type_snake => &enum_snake,
                type_name => &en.name,
            },
        ));
    }
    out
}

/// Emit a single `extern "Rust"` block declaring all streaming-adapter
/// `StreamHandle` opaque types and their `_start` + `next` bridge functions.
///
/// Each streaming adapter with an `owner_type` produces:
///
/// 1. An opaque `{Owner}{Adapter}StreamHandle` type declaration. swift-bridge
///    auto-generates a Swift `class` shadow with `deinit { *_free(ptr) }` so
///    Rust's `Drop` runs when the Swift handle goes out of scope — no manual
///    `_free` function is required.
/// 2. An `async` free function `{owner_snake}_{adapter}_start(client, params...) ->
///    Result<{HandleName}, String>` that opens the stream. HTTP-level errors
///    (e.g. 401) surface here before any chunks arrive.
/// 3. An `async` method `next(&self) -> Result<String, String>` on the handle.
///    Returns the JSON-encoded chunk or `""` on clean EOF; `Err(message)` on a
///    stream-level error.
///
/// Returns `None` when `adapters` contains no streaming entries.
pub(crate) fn emit_extern_block_for_streaming_adapters(
    adapters: &[AdapterConfig],
    declared_owner_types: &std::collections::HashSet<String>,
) -> Option<String> {
    use crate::core::config::AdapterPattern;

    let streaming: Vec<&AdapterConfig> = adapters
        .iter()
        .filter(|a| matches!(a.pattern, AdapterPattern::Streaming))
        .filter(|a| a.owner_type.is_some())
        .collect();

    if streaming.is_empty() {
        return None;
    }

    let mut block = String::new();
    block.push_str("    extern \"Rust\" {\n");

    let owner_types: BTreeSet<&str> = streaming
        .iter()
        .filter_map(|adapter| adapter.owner_type.as_deref())
        .collect();

    for owner_type in owner_types {
        if !declared_owner_types.contains(owner_type) {
            block.push_str(&crate::backends::swift::template_env::render(
                "extern_type_decl.jinja",
                crate::alef_context! {
                    name => owner_type,
                },
            ));
        }
    }

    for adapter in &streaming {
        let owner_type = adapter.owner_type.as_deref().unwrap_or("");
        let owner_pascal = owner_type.to_pascal_case();
        let adapter_pascal = adapter.name.to_pascal_case();
        let handle_name = format!("{owner_pascal}{adapter_pascal}StreamHandle");
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_type_decl.jinja",
            crate::alef_context! {
                name => &handle_name,
            },
        ));
    }
    block.push('\n');

    for adapter in &streaming {
        let owner_type = adapter.owner_type.as_deref().unwrap_or("");
        let owner_snake = owner_type.to_snake_case();
        let owner_pascal = owner_type.to_pascal_case();
        let adapter_pascal = adapter.name.to_pascal_case();
        let handle_name = format!("{owner_pascal}{adapter_pascal}StreamHandle");

        let fn_start = format!("{owner_snake}_{}_start", adapter.name);
        let swift_start = swift_ident(&fn_start.to_lower_camel_case());

        let mut start_params: Vec<String> = vec![format!("client: &{owner_type}")];
        for p in &adapter.params {
            let simple_ty = p.ty.rsplit("::").next().unwrap_or(&p.ty);
            let param_name = swift_ident(&p.name.to_snake_case());
            start_params.push(format!("{param_name}: &{simple_ty}"));
        }
        let start_params_str = start_params.join(", ");

        if swift_start != fn_start {
            block.push_str(&crate::backends::swift::template_env::render(
                "extern_swift_name_attr.jinja",
                crate::alef_context! { swift_name => &swift_start },
            ));
        }
        block.push_str(&crate::backends::swift::template_env::render(
            "extern_fn_decl.jinja",
            crate::alef_context! {
                fn_name => &fn_start,
                params => &start_params_str,
                return_type => result_type(&handle_name),
                is_async => true,
            },
        ));

        block.push_str(&crate::backends::swift::template_env::render(
            "extern_fn_decl.jinja",
            crate::alef_context! {
                fn_name => "next",
                params => format!("self: &{handle_name}"),
                return_type => result_type("String"),
                is_async => true,
            },
        ));
    }

    block.push_str("    }\n\n");
    Some(block)
}

#[cfg(test)]
mod async_extern_tests;
#[cfg(test)]
mod cfg_filtered_fields_tests;
#[cfg(test)]
mod writeback_tests;

#[cfg(test)]
mod streaming_extern_tests;

#[cfg(test)]
mod capsule_function_tests;

#[cfg(test)]
mod foreign_enum_tests;

#[cfg(test)]
mod type_method_enum_tests;

pub(crate) fn validate_legacy_constructor_fields(
    typ: &TypeDef,
    excluded: &HashSet<String>,
    features: &HashSet<&str>,
) -> anyhow::Result<()> {
    let visible = constructor_fields(typ, excluded, features);
    super::constructor_history::validate(typ, &visible)
}
