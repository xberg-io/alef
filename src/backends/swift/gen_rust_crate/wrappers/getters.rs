//! Emits the swift-bridge wrapper newtype structs for IR struct types.
//!
//! `emit_type_wrapper` produces:
//!   - `pub struct T(pub SourceT)` newtype
//!   - `impl T { pub fn new(…) → T }` constructor
//!   - `impl T { pub fn field(&self) → BridgeType }` getters
//!
//! Enum wrappers live in `enums.rs`.

use super::shaped_getters::{shaped_getter_expr, shared_newtype_clone};
use crate::backends::swift::gen_rust_crate::type_bridge::{
    bridge_type_enum_aware_ref, field_needs_json_bridge, is_enum_named, is_vec_of_enum, needs_json_bridge,
    text_projected_getter_type,
};
use crate::codegen::conversions::helpers::{
    apply_explicit_field_newtype_from_core, is_explicit_newtype, is_legacy_scalar_newtype,
};
use crate::core::ir::{CoreWrapper, FieldDef, TypeDef, TypeRef};
use crate::core::keywords::swift_ident;
use heck::ToSnakeCase;
use std::collections::{HashMap, HashSet};

/// Returns true when the wrapper getter for `field` cannot be safely bridged
/// to swift-bridge.
///
/// Used by `extern_block::emit_extern_block_for_type` to skip the extern
/// declaration *and* by `wrappers::emit_getters` to skip the impl. Keeping
/// these in lockstep means the swift-bridge surface never contains a callable
/// function with no valid bridge implementation.
///
/// Six cases qualify:
/// 1. Explicitly excluded fields (`[swift].exclude_fields` config).
/// 2. Fields whose `#[cfg(...)]` condition is not satisfied by the configured features.
/// 3. JSON-bridged container with inner Named that is excluded from codegen
///    or marked as non-serde — round-trip cannot reconstruct the type.
/// 4. `Vec<Named>` field on a non-serde struct — IR cannot guarantee the
///    Named wrapper matches the actual Rust field type (different type may
///    appear in Rust source vs IR).
pub(crate) fn is_unbridgeable_getter(
    ty: &TypeDef,
    field: &FieldDef,
    exclude_fields: &HashSet<String>,
    type_paths: &HashMap<String, String>,
    no_serde_names: &HashSet<&str>,
    configured_features: &std::collections::HashSet<&str>,
) -> bool {
    if !super::super::feature_gate::cfg_satisfied(field.cfg.as_deref(), configured_features) {
        return true;
    }

    let name = field.name.to_snake_case();
    let field_key = format!("{}.{}", ty.name, name);
    if field.binding_excluded || exclude_fields.contains(&field_key) {
        return true;
    }
    let locked = matches!(field.core_wrapper, CoreWrapper::ArcMutex)
        || ty.serde_deserialization.opaque_fields.contains(&field.name);
    let leaf = match &field.ty {
        TypeRef::Vec(element) => element.as_ref(),
        other => other,
    };
    // Only text and a whole-value JSON getter read through a lock.
    if locked && !field_needs_json_bridge(&field.ty, field.optional) && !matches!(leaf, TypeRef::String | TypeRef::Json)
    {
        return true;
    }
    if needs_json_bridge(&field.ty) {
        let inner_named = match &field.ty {
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => match inner.as_ref() {
                TypeRef::Named(n) => Some(n.as_str()),
                _ => None,
            },
            TypeRef::Named(n) => Some(n.as_str()),
            _ => None,
        };
        if let Some(n) = inner_named
            && (!type_paths.contains_key(n) || no_serde_names.contains(n))
        {
            return true;
        }
    }
    if let TypeRef::Vec(inner) = &field.ty {
        if !ty.has_serde && !matches!(inner.as_ref(), TypeRef::Primitive(_) | TypeRef::Bytes) {
            return true;
        }
        if field.sanitized && !matches!(inner.as_ref(), TypeRef::Primitive(_) | TypeRef::Bytes) {
            return true;
        }
    }
    false
}

/// Per-field derived context reused across getter emitters.
struct GetterCtx {
    name: String,
    getter_name: String,
    bridge_ty_owned: String,
}

/// Emit getter methods for all fields of a type wrapper.
#[allow(clippy::too_many_arguments)]
pub(super) fn emit_getters(
    ty: &TypeDef,
    type_paths: &HashMap<String, String>,
    enum_names: &HashSet<&str>,
    unit_enum_names: &HashSet<&str>,
    no_serde_names: &HashSet<&str>,
    first_class_names: &HashSet<&str>,
    exclude_fields: &HashSet<String>,
    configured_features: &std::collections::HashSet<&str>,
    text_types: &HashSet<&str>,
    serde_text_types: &HashSet<&str>,
    out: &mut String,
) {
    let parent_first_class = first_class_names.contains(ty.name.as_str());
    for field in &ty.fields {
        let bridge_ty = bridge_type_enum_aware_ref(&field.ty, enum_names);
        let bridge_ty_owned = if let Some(projected) = text_projected_getter_type(field, text_types) {
            projected.to_string()
        } else if field_needs_json_bridge(&field.ty, field.optional) {
            "String".to_string()
        } else if field.optional {
            if is_vec_of_enum(&field.ty, enum_names) {
                "String".to_string()
            } else {
                format!("Option<{bridge_ty}>")
            }
        } else {
            bridge_ty
        };
        let name = field.name.to_snake_case();
        let getter_name = swift_ident(&name);
        if is_unbridgeable_getter(
            ty,
            field,
            exclude_fields,
            type_paths,
            no_serde_names,
            configured_features,
        ) {
            if field.binding_excluded {
                continue;
            }
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_skip_comment.jinja",
                crate::alef_context! {
                    name => &name,
                },
            ));
            continue;
        }
        let ctx = GetterCtx {
            name,
            getter_name,
            bridge_ty_owned,
        };
        let getter_start = out.len();
        if text_projected_getter_type(field, text_types).is_some() {
            super::super::text_projection::emit_getters(
                field,
                &ctx.getter_name,
                &ctx.name,
                &ctx.bridge_ty_owned,
                ty.has_serde && !field.serde_skip && text_projected_getter_type(field, serde_text_types).is_some(),
                out,
            );
        } else if let Some(expr) = shaped_getter_expr(ty, field, &ctx.name) {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_expression.jinja",
                crate::alef_context! {
                    getter_name => &ctx.getter_name,
                    return_type => &ctx.bridge_ty_owned,
                    expr => expr,
                },
            ));
        } else if let Some(rendered) = newtype_field_getter(ty, field, &ctx) {
            out.push_str(&rendered);
        } else if field_needs_json_bridge(&field.ty, field.optional) {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_json_bridge.jinja",
                crate::alef_context! {
                    getter_name => &ctx.getter_name,
                    return_type => &ctx.bridge_ty_owned,
                    name => &ctx.name,
                },
            ));
        } else if is_enum_named(&field.ty, enum_names) {
            emit_enum_string_getter(field, &ctx, enum_names, unit_enum_names, out);
        } else if is_vec_of_enum(&field.ty, enum_names) {
            emit_vec_enum_string_getter(field, &ctx, enum_names, unit_enum_names, out);
        } else if let TypeRef::Named(wrapper) = &field.ty {
            emit_named_getter(field, wrapper, &ctx, enum_names, out);
        } else if let TypeRef::Vec(inner) = &field.ty {
            emit_vec_getter(
                ty,
                field,
                inner,
                &ctx,
                enum_names,
                no_serde_names,
                parent_first_class,
                first_class_names,
                out,
            );
        } else if matches!(
            field.ty,
            TypeRef::String | TypeRef::Path | TypeRef::Char | TypeRef::Json
        ) {
            emit_string_like_getter(ty, field, &ctx, out);
        } else {
            emit_remaining_getter(field, &ctx, out);
        }
        // A carried private-field value is read through the core's public accessor.
        if crate::codegen::private_accessors::is_private_accessor_field(ty, field) {
            let getter = out.split_off(getter_start);
            out.push_str(&crate::codegen::private_accessors::borrow_through_accessor(
                &getter,
                "self.0",
                ty,
                &field.name,
            ));
        }
    }
}

/// Render the getter for a field whose bridge type is not the wrapper.
///
/// Returns `None` for a field with no newtype metadata and for a legacy scalar wrapper that still
/// crosses as JSON, so the caller falls through to its ordinary getter. Keeping both newtype
/// shapes in one branch leaves the getter dispatch's decision count unchanged. ~keep
fn newtype_field_getter(ty: &TypeDef, field: &FieldDef, ctx: &GetterCtx) -> Option<String> {
    let wrapper = field.newtype_wrapper.as_deref()?;
    if is_explicit_newtype(wrapper) {
        let core_expr = shared_newtype_clone(ty, field, wrapper, &ctx.name)
            .unwrap_or_else(|| format!("self.0.{}.clone()", ctx.name));
        let converted =
            apply_explicit_field_newtype_from_core(&core_expr, field).expect("explicit newtype metadata checked above");
        let converted = crate::codegen::conversions::helpers::sort_map_keys(converted, &field.ty);
        let return_expr = if field_needs_json_bridge(&field.ty, field.optional) {
            format!(
                "serde_json::to_string(&({converted})).expect(\"serializable {}\")",
                ctx.name
            )
        } else {
            converted
        };
        return Some(format!(
            "    pub fn {}(&self) -> {} {{\n        {}\n    }}\n",
            ctx.getter_name, ctx.bridge_ty_owned, return_expr
        ));
    }
    if !field_needs_json_bridge(&field.ty, field.optional) && is_legacy_scalar_newtype(wrapper, &field.ty) {
        return Some(legacy_scalar_newtype_getter(field, ctx));
    }
    None
}

/// Render the getter for a legacy tuple newtype over a scalar.
///
/// `resolve_newtypes` maps `NodeIndex(u32)` to `u32` in the bridge signature but leaves the core
/// field typed `NodeIndex`, and the legacy metadata carries no container path. The resolved
/// `field.ty`/`optional` say whether the wrapper sits at the leaf, inside `Option`, or inside
/// `Vec`, so the unwrap is emitted at exactly that position. `char` is the one scalar whose bridge
/// type is `String`, so it also converts to string. ~keep
fn legacy_scalar_newtype_getter(field: &FieldDef, ctx: &GetterCtx) -> String {
    let name = &ctx.name;
    let field_access = format!("self.0.{name}");
    let leaf = |ty: &TypeRef| {
        if matches!(ty, TypeRef::Char) {
            ".to_string()"
        } else {
            ""
        }
    };
    let expr = match &field.ty {
        TypeRef::Optional(inner) => format!("{field_access}.as_ref().map(|v| v.0{})", leaf(inner)),
        TypeRef::Vec(inner) => format!("{field_access}.iter().map(|v| v.0{}).collect()", leaf(inner)),
        ty if field.optional => format!("{field_access}.as_ref().map(|v| v.0{})", leaf(ty)),
        ty => format!("{field_access}.0{}", leaf(ty)),
    };
    format!(
        "    pub fn {}(&self) -> {} {{\n        {}\n    }}\n",
        ctx.getter_name, ctx.bridge_ty_owned, expr
    )
}

/// Emit the getter for the field shapes with no dedicated emitter: bytes, durations, serde-backed
/// vectors and primitives, and plain clones.
fn emit_remaining_getter(field: &crate::core::ir::FieldDef, ctx: &GetterCtx, out: &mut String) {
    let template = if matches!(field.ty, TypeRef::Bytes) {
        if field.optional {
            "getter_optional_bytes.jinja"
        } else {
            "getter_bytes.jinja"
        }
    } else if matches!(field.ty, TypeRef::Duration) {
        if field.optional {
            "getter_optional_duration.jinja"
        } else {
            "getter_duration.jinja"
        }
    } else if matches!(&field.ty, TypeRef::Primitive(_)) {
        // A primitive is `Copy`, so read it directly. The serde round-trip this replaces went
        // through `serde_json::Value`, which turned a NaN or infinite float into `null` and then
        // `unwrap_or_default()` silently returned 0. ~keep
        "getter_primitive.jinja"
    } else {
        "getter_simple_clone.jinja"
    };
    out.push_str(&crate::backends::swift::template_env::render(
        template,
        crate::alef_context! {
            getter_name => &ctx.getter_name,
            return_type => &ctx.bridge_ty_owned,
            name => &ctx.name,
        },
    ));
}

/// Emit a `String`-returning getter for an enum-typed `Named` field.
///
/// Returns the opaque enum as a `String` (avoids swift-bridge's `Vec<EnumType>
/// Vectorizable` generation). The encoding depends on the enum kind:
/// - Unit enums (all variants fieldless): the bridge wrapper's `to_string()` yields the
///   bare serde raw value (e.g. `stop`), which Swift reconstructs via `Type(rawValue:)`.
/// - Tagged enums (some variant carries data): the discriminant-only wrapper drops the
///   payload, so the source value is serialized with `serde_json::to_string` and Swift
///   decodes it via `JSONDecoder` (matching the bidirectional `*_from_json` representation).
fn emit_enum_string_getter(
    field: &crate::core::ir::FieldDef,
    ctx: &GetterCtx,
    enum_names: &HashSet<&str>,
    unit_enum_names: &HashSet<&str>,
    out: &mut String,
) {
    let TypeRef::Named(wrapper) = &field.ty else {
        return;
    };
    let is_enum = enum_names.contains(wrapper.as_str());
    debug_assert!(is_enum, "emit_enum_string_getter called with non-enum Named type");
    let is_unit = unit_enum_names.contains(wrapper.as_str());

    let name = &ctx.name;
    let getter_name = &ctx.getter_name;

    if field.optional {
        let map_expr = if is_unit {
            if field.is_boxed {
                format!("self.0.{name}.clone().map(|w| {wrapper}::from(*w).to_string())")
            } else if matches!(field.core_wrapper, CoreWrapper::Arc) {
                format!("self.0.{name}.clone().map(|w| {wrapper}::from((*w).clone()).to_string())")
            } else {
                format!("self.0.{name}.clone().map(|w| {wrapper}::from(w).to_string())")
            }
        } else if field.is_boxed || matches!(field.core_wrapper, CoreWrapper::Arc) {
            format!(
                "self.0.{name}.clone().map(|w| serde_json::to_string(&*w).unwrap_or_else(|_| \"null\".to_string()))"
            )
        } else {
            format!("self.0.{name}.clone().map(|w| serde_json::to_string(&w).unwrap_or_else(|_| \"null\".to_string()))")
        };
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_enum_string_optional.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                map_expr => map_expr,
            },
        ));
    } else {
        let expr = if is_unit {
            if field.is_boxed {
                format!("{wrapper}::from(*self.0.{name}.clone()).to_string()")
            } else if matches!(field.core_wrapper, CoreWrapper::Arc) {
                format!("{wrapper}::from((*self.0.{name}).clone()).to_string()")
            } else {
                format!("{wrapper}::from(self.0.{name}.clone()).to_string()")
            }
        } else if field.is_boxed || matches!(field.core_wrapper, CoreWrapper::Arc) {
            format!("serde_json::to_string(&*self.0.{name}).unwrap_or_else(|_| \"null\".to_string())")
        } else {
            format!("serde_json::to_string(&self.0.{name}).unwrap_or_else(|_| \"null\".to_string())")
        };
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_enum_string.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                expr => expr,
            },
        ));
    }
}

/// Emit a `Vec<String>`-returning getter for a `Vec<Named(enum)>` field.
///
/// Maps each enum element to a `String`: the bridge wrapper's `to_string()` raw value for
/// unit enums, or `serde_json::to_string` of the source value for tagged enums (see
/// `emit_enum_string_getter` for the encoding rationale).
fn emit_vec_enum_string_getter(
    field: &crate::core::ir::FieldDef,
    ctx: &GetterCtx,
    enum_names: &HashSet<&str>,
    unit_enum_names: &HashSet<&str>,
    out: &mut String,
) {
    let TypeRef::Vec(inner) = &field.ty else {
        return;
    };
    let TypeRef::Named(wrapper) = inner.as_ref() else {
        return;
    };
    let is_enum = enum_names.contains(wrapper.as_str());
    debug_assert!(is_enum, "emit_vec_enum_string_getter called with non-enum Vec<Named>");
    let is_unit = unit_enum_names.contains(wrapper.as_str());

    let name = &ctx.name;
    let getter_name = &ctx.getter_name;

    let elem_expr = if is_unit {
        match field.vec_inner_core_wrapper {
            CoreWrapper::Arc => format!("{wrapper}::from((**elem).clone()).to_string()"),
            _ => format!("{wrapper}::from(elem.clone()).to_string()"),
        }
    } else {
        match field.vec_inner_core_wrapper {
            CoreWrapper::Arc => "serde_json::to_string(&**elem).unwrap_or_else(|_| \"null\".to_string())".to_string(),
            _ => "serde_json::to_string(elem).unwrap_or_else(|_| \"null\".to_string())".to_string(),
        }
    };

    if field.optional {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_vec_enum_string_optional.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                name => name,
                elem_expr => elem_expr,
            },
        ));
    } else {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_vec_enum_string.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                name => name,
                elem_expr => elem_expr,
            },
        ));
    }
}

/// Emit a `Vec<String>`-returning getter for a `Vec<Named(struct)>` field with serde.
///
/// Serializes each struct element to JSON string to avoid swift-bridge's broken
/// `Vec<OpaqueRustType>` Vectorizable codegen. Mirrors the enum case which already
/// avoids the same issue (see `emit_vec_enum_string_getter` comment).
///
/// The getter returns `Vec<String>` where each element is the serde JSON representation
/// of the struct. Swift can call `.count` and iterate without issues.
fn emit_vec_struct_serde_getter(field: &crate::core::ir::FieldDef, ctx: &GetterCtx, out: &mut String) {
    let name = &ctx.name;
    let getter_name = &ctx.getter_name;

    let elem_expr = "serde_json::to_string(elem).unwrap_or_else(|_| \"null\".to_string())".to_string();

    if field.optional {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_vec_enum_string_optional.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                name => name,
                elem_expr => elem_expr,
            },
        ));
    } else {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_vec_enum_string.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                name => name,
                elem_expr => elem_expr,
            },
        ));
    }
}

fn emit_named_getter(
    field: &crate::core::ir::FieldDef,
    wrapper: &str,
    ctx: &GetterCtx,
    enum_names: &HashSet<&str>,
    out: &mut String,
) {
    let name = &ctx.name;
    let getter_name = &ctx.getter_name;
    let is_enum = enum_names.contains(wrapper);
    if field.optional {
        let getter_expr = if field.is_boxed {
            if is_enum {
                format!("self.0.{name}.clone().map(|w| {wrapper}::from(*w))")
            } else {
                format!("self.0.{name}.clone().map(|w| {wrapper}(*w))")
            }
        } else if matches!(field.core_wrapper, CoreWrapper::Arc) {
            if is_enum {
                format!("self.0.{name}.clone().map(|w| {wrapper}::from((*w).clone()))")
            } else {
                format!("self.0.{name}.clone().map(|w| {wrapper}((*w).clone()))")
            }
        } else if is_enum {
            format!("self.0.{name}.clone().map({wrapper}::from)")
        } else {
            format!("self.0.{name}.clone().map({wrapper})")
        };
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_optional_named.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                wrapper => wrapper,
                getter_expr => &getter_expr,
            },
        ));
    } else {
        let expr = if field.is_boxed {
            if is_enum {
                format!("{wrapper}::from(*self.0.{name}.clone())")
            } else {
                format!("{wrapper}(*self.0.{name}.clone())")
            }
        } else if matches!(field.core_wrapper, CoreWrapper::Arc) {
            if is_enum {
                format!("{wrapper}::from((*self.0.{name}).clone())")
            } else {
                format!("{wrapper}((*self.0.{name}).clone())")
            }
        } else if is_enum {
            format!("{wrapper}::from(self.0.{name}.clone())")
        } else {
            format!("{wrapper}(self.0.{name}.clone())")
        };
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_named.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                wrapper => wrapper,
                expr => &expr,
            },
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_vec_getter(
    ty: &TypeDef,
    field: &crate::core::ir::FieldDef,
    inner: &TypeRef,
    ctx: &GetterCtx,
    enum_names: &HashSet<&str>,
    no_serde_names: &HashSet<&str>,
    parent_first_class: bool,
    first_class_names: &HashSet<&str>,
    out: &mut String,
) {
    let _name = &ctx.name;
    let _getter_name = &ctx.getter_name;
    let _bridge_ty_owned = &ctx.bridge_ty_owned;
    if let TypeRef::Named(wrapper) = inner {
        let is_enum = enum_names.contains(wrapper.as_str());
        let has_serde = !no_serde_names.contains(wrapper.as_str());
        // ~keep A first-class element bridges as the real `Vec<Wrapper>`, so the wrapper maps each
        // handle. Only an element with no first-class Swift form needs the JSON degradation.
        let json_degraded =
            !is_enum && has_serde && parent_first_class && !first_class_names.contains(wrapper.as_str());
        if json_degraded {
            emit_vec_struct_serde_getter(field, ctx, out);
        } else {
            let elem_expr = match field.vec_inner_core_wrapper {
                CoreWrapper::Arc if !is_enum => format!("{wrapper}((**elem).clone())"),
                CoreWrapper::Arc => format!("{wrapper}::from((**elem).clone())"),
                _ if is_enum => format!("{wrapper}::from(elem.clone())"),
                _ => format!("{wrapper}(elem.clone())"),
            };
            if field.optional {
                out.push_str(&crate::backends::swift::template_env::render(
                    "getter_vec_named_optional.jinja",
                    crate::alef_context! {
                        getter_name => &ctx.getter_name,
                        wrapper => wrapper,
                        name => &ctx.name,
                        elem_expr => &elem_expr,
                    },
                ));
            } else {
                out.push_str(&crate::backends::swift::template_env::render(
                    "getter_vec_named.jinja",
                    crate::alef_context! {
                        getter_name => &ctx.getter_name,
                        wrapper => wrapper,
                        name => &ctx.name,
                        elem_expr => &elem_expr,
                    },
                ));
            }
        }
    } else if !matches!(inner, TypeRef::Primitive(_) | TypeRef::Bytes) {
        if ty.has_serde {
            if field.optional {
                out.push_str(&crate::backends::swift::template_env::render(
                    "getter_vec_complex_serde_optional.jinja",
                    crate::alef_context! {
                        getter_name => &ctx.getter_name,
                        return_type => &ctx.bridge_ty_owned,
                        name => &ctx.name,
                    },
                ));
            } else {
                out.push_str(&crate::backends::swift::template_env::render(
                    "getter_vec_complex_serde.jinja",
                    crate::alef_context! {
                        getter_name => &ctx.getter_name,
                        return_type => &ctx.bridge_ty_owned,
                        name => &ctx.name,
                    },
                ));
            }
        } else {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_vec_complex_skip.jinja",
                crate::alef_context! {
                    name => &ctx.name,
                },
            ));
        }
    } else {
        // The bridge type of a primitive is the core primitive itself, so cloning the vector
        // preserves NaN/inf and skips building a temporary `Vec<Value>` element by element. ~keep
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_vec_primitive_clone.jinja",
            crate::alef_context! {
                getter_name => &ctx.getter_name,
                return_type => &ctx.bridge_ty_owned,
                name => &ctx.name,
            },
        ));
    }
}

fn emit_string_like_getter(ty: &TypeDef, field: &crate::core::ir::FieldDef, ctx: &GetterCtx, out: &mut String) {
    let name = &ctx.name;
    let getter_name = &ctx.getter_name;
    let bridge_ty_owned = &ctx.bridge_ty_owned;
    if matches!(field.ty, TypeRef::Char) {
        if field.optional {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_char_optional.jinja",
                crate::alef_context! {
                    getter_name => getter_name,
                    return_type => bridge_ty_owned,
                    name => name,
                },
            ));
        } else {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_char.jinja",
                crate::alef_context! {
                    getter_name => getter_name,
                    return_type => bridge_ty_owned,
                    name => name,
                },
            ));
        }
        return;
    }
    // `Path` is bridged as a plain `String` (`swift_bridge_rust_type`), not a JSON payload, so
    // its getter must convert the value directly (`to_string_lossy`) rather than fall through to
    // the `serde_json::to_string`/`{:?}` branches below — both of those wrap the path in an extra
    // pair of JSON/Debug quote characters that the Swift side never decodes back out. ~keep
    if matches!(field.ty, TypeRef::Path) {
        if field.optional {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_path_optional.jinja",
                crate::alef_context! {
                    getter_name => getter_name,
                    return_type => bridge_ty_owned,
                    name => name,
                },
            ));
        } else {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_path.jinja",
                crate::alef_context! {
                    getter_name => getter_name,
                    return_type => bridge_ty_owned,
                    name => name,
                },
            ));
        }
        return;
    }
    // NOTE: TypeRef::Bytes is NOT included here — it maps to Vec<u8> in the
    if !ty.has_serde {
        if field.optional {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_string_like_debug_optional.jinja",
                crate::alef_context! {
                    getter_name => getter_name,
                    return_type => bridge_ty_owned,
                    name => name,
                },
            ));
        } else {
            out.push_str(&crate::backends::swift::template_env::render(
                "getter_string_like_debug.jinja",
                crate::alef_context! {
                    getter_name => getter_name,
                    return_type => bridge_ty_owned,
                    name => name,
                },
            ));
        }
    } else if matches!(field.ty, TypeRef::String)
        && !field.sanitized
        && matches!(field.core_wrapper, crate::core::ir::CoreWrapper::None)
        && !ty.serde_deserialization.opaque_fields.contains(&field.name)
    {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_simple_clone.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                return_type => bridge_ty_owned,
                name => name,
            },
        ));
    } else if matches!(field.ty, TypeRef::String)
        && matches!(field.core_wrapper, crate::core::ir::CoreWrapper::Cow)
        && !field.optional
    {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_string_cow.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                return_type => bridge_ty_owned,
                name => name,
            },
        ));
    } else if matches!(field.ty, TypeRef::String)
        && matches!(field.core_wrapper, crate::core::ir::CoreWrapper::Cow)
        && field.optional
    {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_string_cow_optional.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                return_type => bridge_ty_owned,
                name => name,
            },
        ));
    } else if field.optional {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_string_like_serde_optional.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                return_type => bridge_ty_owned,
                name => name,
            },
        ));
    } else {
        out.push_str(&crate::backends::swift::template_env::render(
            "getter_string_like_serde.jinja",
            crate::alef_context! {
                getter_name => getter_name,
                return_type => bridge_ty_owned,
                name => name,
            },
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path_field(name: &str, optional: bool) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty: TypeRef::Path,
            optional,
            ..Default::default()
        }
    }

    fn serde_struct(name: &str, fields: Vec<FieldDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: format!("demo::{name}"),
            has_serde: true,
            fields,
            ..Default::default()
        }
    }

    /// GH#438: a required `PathBuf` config field getter must return the plain path string.
    /// The pre-fix routing fell through to the generic string-like `serde_json::to_string`
    /// branch, which JSON-quotes the value (`"\"/tmp/out.warc\""`) — Swift never decodes that
    /// back out, so callers of the generated getter would see the literal quote characters.
    #[test]
    fn should_emit_a_plain_string_conversion_for_a_required_path_field() {
        let ty = serde_struct("CrawlConfig", vec![path_field("warc_output", false)]);
        let mut out = String::new();
        emit_getters(
            &ty,
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &mut out,
        );

        assert!(
            out.contains("self.0.warc_output.to_string_lossy().into_owned()"),
            "a required Path field getter must return the plain path string via to_string_lossy, \
             not a JSON round-trip:\n{out}"
        );
        assert!(
            !out.contains("serde_json::to_string(&self.0.warc_output)"),
            "the getter must not JSON-encode a scalar Path field (produces literal quote \
             characters the Swift side never decodes):\n{out}"
        );
    }

    /// Same defect, `Option<PathBuf>` shape (e.g. a newly added `chrome_path` field).
    #[test]
    fn should_emit_a_plain_string_conversion_for_an_optional_path_field() {
        let ty = serde_struct("CrawlConfig", vec![path_field("chrome_path", true)]);
        let mut out = String::new();
        emit_getters(
            &ty,
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &mut out,
        );

        assert!(
            out.contains("self.0.chrome_path.as_ref().map(|v| v.to_string_lossy().into_owned())"),
            "an optional Path field getter must map to the plain path string, not JSON-encode \
             it:\n{out}"
        );
        assert!(
            !out.contains("serde_json::to_string(v)"),
            "the optional getter must not JSON-encode the inner Path value:\n{out}"
        );
    }

    fn emit_message_getters(optional: bool, text_types: &HashSet<&str>) -> String {
        let field = FieldDef {
            name: "content".to_string(),
            ty: TypeRef::Named("BodyValue".to_string()),
            optional,
            ..Default::default()
        };
        let ty = serde_struct("Message", vec![field]);
        let enum_names: HashSet<&str> = ["BodyValue"].into_iter().collect();
        let mut out = String::new();
        emit_getters(
            &ty,
            &HashMap::new(),
            &enum_names,
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            text_types,
            text_types,
            &mut out,
        );
        out
    }

    /// A field whose enum is in `untagged_union_text_types` returns the reply text. The pre-fix
    /// getter serialized the enum to JSON, so a text reply carried JSON quotes and a reply made of
    /// parts came back as the JSON array.
    #[test]
    fn should_return_plain_text_for_an_optional_text_type_field() {
        let text_types: HashSet<&str> = ["BodyValue"].into_iter().collect();
        let out = emit_message_getters(true, &text_types);

        assert!(
            out.contains("self.0.content.as_ref().map(|v| v.to_string())"),
            "a text-type field getter must return the text of the value:\n{out}"
        );
        assert!(
            !out.contains(
                "pub fn content(&self) -> Option<String> {\n        self.0.content.as_ref().map(|v| serde_json"
            ),
            "the text getter must not return JSON text:\n{out}"
        );
    }

    #[test]
    fn should_return_plain_text_for_a_required_text_type_field() {
        let text_types: HashSet<&str> = ["BodyValue"].into_iter().collect();
        let out = emit_message_getters(false, &text_types);

        assert!(
            out.contains("self.0.content.to_string()"),
            "a required text-type field getter must return the text of the value:\n{out}"
        );
        assert!(
            !out.contains("pub fn content(&self) -> String {\n        serde_json"),
            "the text getter must not return JSON text:\n{out}"
        );
    }

    /// The text getter joins the parts of a reply, so a second getter returns the whole value as
    /// JSON for the Swift side to decode into the union type.
    #[test]
    fn should_return_the_whole_value_as_json_beside_the_text_of_an_optional_text_type_field() {
        let text_types: HashSet<&str> = ["BodyValue"].into_iter().collect();
        let out = emit_message_getters(true, &text_types);

        assert!(
            out.contains(
                "pub fn __alef_json_content(&self) -> Result<String, AlefBridgeError> {\n        serde_json::to_string(&self.0.content)"
            ),
            "an optional text-type field needs a JSON getter beside the text getter:\n{out}"
        );
    }

    #[test]
    fn should_return_the_whole_value_as_json_beside_the_text_of_a_required_text_type_field() {
        let text_types: HashSet<&str> = ["BodyValue"].into_iter().collect();
        let out = emit_message_getters(false, &text_types);

        assert!(
            out.contains(
                "pub fn __alef_json_content(&self) -> Result<String, AlefBridgeError> {\n        serde_json::to_string(&self.0.content)"
            ),
            "a required text-type field needs a JSON getter beside the text getter:\n{out}"
        );
    }

    #[test]
    fn should_not_add_a_json_getter_for_an_enum_outside_the_text_types() {
        let out = emit_message_getters(true, &HashSet::new());

        assert!(
            !out.contains("content_json"),
            "only text-type fields get the extra JSON getter:\n{out}"
        );
    }

    /// An enum that is not a text type keeps the JSON encoding that Swift decodes.
    #[test]
    fn should_keep_json_for_an_enum_outside_the_text_types() {
        let out = emit_message_getters(true, &HashSet::new());

        assert!(
            out.contains("serde_json::to_string"),
            "an enum outside the text types keeps the JSON getter:\n{out}"
        );
    }
}
