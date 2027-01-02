use crate::codegen::conversions::ConversionConfig;
use crate::codegen::conversions::bytes_vec::{bytes_list_from_core, is_bytes_list, jsvalue_bytes_list_from_core};
use crate::codegen::conversions::helpers::{
    PlainLeaves, apply_field_newtype_from_core, convert_plain_leaves, core_type_path_remapped,
    explicit_newtype_replaces_base_conversion, explicit_newtype_uses_wasm_jsvalue, field_references_excluded_type,
    has_ordered_keys, is_newtype, is_tuple_type_name, needs_clippy_allow, sort_map_keys, text_value_companion,
    text_value_field_is_optional,
};
use crate::core::ir::{CoreWrapper, FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

use super::fields::field_conversion_from_core_cfg;
use super::wrappers::apply_core_wrapper_from_core;

/// Generate `impl From<core::Type> for BindingType` (core -> binding).
pub fn gen_from_core_to_binding(typ: &TypeDef, core_import: &str, opaque_types: &AHashSet<String>) -> String {
    gen_from_core_to_binding_cfg(typ, core_import, opaque_types, &ConversionConfig::default())
}

/// Generate `impl From<core::Type> for BindingType` with backend-specific config.
pub fn gen_from_core_to_binding_cfg(
    typ: &TypeDef,
    core_import: &str,
    opaque_types: &AHashSet<String>,
    config: &ConversionConfig,
) -> String {
    let core_path = core_type_path_remapped(typ, core_import, config.source_crate_remaps);
    let binding_name = format!("{}{}", config.type_name_prefix, typ.name);

    if is_newtype(typ) {
        let field = &typ.fields[0];
        let newtype_inner_expr = match &field.ty {
            // An identity/tuple-passthrough Named type is never actually converted (no
            // separate binding-side type exists for it), so `.into()` would be a no-op.
            TypeRef::Named(name) if is_tuple_type_name(name) => "val.0".to_string(),
            TypeRef::Named(_) => "val.0.into()".to_string(),
            TypeRef::Path => "val.0.to_string_lossy().to_string()".to_string(),
            TypeRef::Duration => "val.0.as_millis() as u64".to_string(),
            _ => "val.0".to_string(),
        };
        let (needs_redundant_closure_allow, needs_useless_conversion_allow) =
            needs_clippy_allow(std::iter::once(newtype_inner_expr.as_str()));
        return crate::codegen::template_env::render(
            "conversions/core_to_binding_impl",
            crate::alef_context! {
                core_path => core_path,
                binding_name => binding_name,
                has_lifetime_params => typ.has_lifetime_params,
                is_newtype => true,
                newtype_inner_expr => newtype_inner_expr,
                fields => vec![] as Vec<String>,
                needs_redundant_closure_allow => needs_redundant_closure_allow,
                needs_useless_conversion_allow => needs_useless_conversion_allow,
            },
        );
    }

    let mut fields = Vec::new();
    let mut carried_fields = Vec::new();
    let mut skipped_carried_fields = Vec::new();
    for field in &typ.fields {
        let carries_skipped = crate::codegen::skipped_fields::is_carried_skipped_field(field)
            && (config.exclude_types.is_empty() || !field_references_excluded_type(&field.ty, config.exclude_types));
        if field.binding_excluded && !carries_skipped {
            continue;
        }
        if !config.exclude_types.is_empty() && field_references_excluded_type(&field.ty, config.exclude_types) {
            continue;
        }
        if field.cfg.is_some()
            && !config.never_skip_cfg_field_names.contains(&field.name)
            && config.strip_cfg_fields_from_binding_struct
        {
            continue;
        }
        if carries_skipped {
            skipped_carried_fields.push(format!(
                "{}: Some(val.{}.clone())",
                crate::codegen::skipped_fields::carried_field_name(&field.name),
                field.name
            ));
            continue;
        }
        let transparent_wrapper = field
            .newtype_wrapper
            .as_deref()
            .filter(|wrapper| crate::codegen::conversions::helpers::is_explicit_newtype(wrapper));
        let base_conversion = transparent_wrapper.map_or_else(
            || {
                field_conversion_from_core_cfg(
                    &field.name,
                    &field.ty,
                    field.optional,
                    field.sanitized,
                    opaque_types,
                    config,
                )
            },
            |wrapper| {
                let wasm_jsvalue =
                    config.wasm_explicit_newtype_containers_use_jsvalue && explicit_newtype_uses_wasm_jsvalue(wrapper);
                // Behind a pointer the value is cloned out: the conversion consumes it. ~keep
                let held = format!("val.{}", field.name);
                // A required field is cloned out below, with every other shared one.
                let held = if field.optional && field.core_wrapper == CoreWrapper::Arc {
                    format!("{held}.map(|value| (*value).clone())")
                } else {
                    held
                };
                let source = apply_field_newtype_from_core(&held, &field.ty, field.optional, wrapper);
                if wasm_jsvalue {
                    let source = sort_map_keys(source, &field.ty);
                    let map = if has_ordered_keys(&field.ty) {
                        "std::collections::BTreeMap"
                    } else {
                        "std::collections::HashMap"
                    };
                    let value = if field.optional { "value" } else { &source };
                    let source = match convert_plain_leaves(value, &field.ty, PlainLeaves::FromCore, map) {
                        Some(converted) if field.optional => format!("({source}).map(|value| {converted})"),
                        Some(converted) => converted,
                        None => source,
                    };
                    if field.optional {
                        format!(
                            "{}: ({source}).map(|value| serde_wasm_bindgen::to_value(&value).unwrap_or_else(|error| \
                             wasm_bindgen::throw_val(wasm_bindgen::JsValue::from_str(&error.to_string()))))",
                            field.name
                        )
                    } else {
                        format!(
                            "{}: serde_wasm_bindgen::to_value(&{source}).unwrap_or_else(|error| \
                             wasm_bindgen::throw_val(wasm_bindgen::JsValue::from_str(&error.to_string())))",
                            field.name
                        )
                    }
                } else if explicit_newtype_replaces_base_conversion(&field.ty, field.optional, wrapper, config) {
                    format!("{}: {source}", field.name)
                } else {
                    field_conversion_from_core_cfg(
                        &field.name,
                        &field.ty,
                        field.optional,
                        field.sanitized,
                        opaque_types,
                        config,
                    )
                    .replace(&format!("val.{}", field.name), &source)
                }
            },
        );
        let base_conversion = if field.is_boxed && matches!(&field.ty, TypeRef::Named(_)) {
            if field.optional {
                if let Some(expr) = base_conversion.strip_prefix(&format!("{}: ", field.name)) {
                    let src = format!("val.{}.map(Into::into)", field.name);
                    if expr == src {
                        // Exact byte-for-byte output for the common (non-opaque) case that
                        // already works across every generated binding today.
                        format!("{}: val.{}.map(|v| (*v).into())", field.name, field.name)
                    } else if let Some(rest) = expr.strip_prefix(&format!("val.{}", field.name)) {
                        // Structural fallback for any other producer (e.g. an opaque handle
                        // whose base conversion wraps the unboxed value in
                        // `Wrapper { inner: Arc::new(v) }`): unbox the `Option<Box<T>>` to
                        // `Option<T>` first, then apply whatever the rest of the expression
                        // already does to that value. ~keep
                        format!("{}: val.{}.map(|v| *v){rest}", field.name, field.name)
                    } else {
                        base_conversion.clone()
                    }
                } else {
                    base_conversion.clone()
                }
            } else {
                base_conversion.replace(&format!("val.{}", field.name), &format!("(*val.{})", field.name))
            }
        } else {
            base_conversion
        };
        let base_conversion = if field
            .newtype_wrapper
            .as_deref()
            .is_some_and(|wrapper| !crate::codegen::conversions::helpers::is_explicit_newtype(wrapper))
        {
            match &field.ty {
                TypeRef::Optional(_) => base_conversion.replace(
                    &format!("val.{}", field.name),
                    &format!("val.{}.map(|v| v.0)", field.name),
                ),
                // By value: the wrapped type need not be `Copy`. ~keep
                TypeRef::Vec(_) if field.optional => base_conversion.replace(
                    &format!("val.{}", field.name),
                    &format!(
                        "val.{}.map(|values| values.into_iter().map(|v| v.0).collect::<Vec<_>>())",
                        field.name
                    ),
                ),
                TypeRef::Vec(_) => base_conversion.replace(
                    &format!("val.{}", field.name),
                    &format!("val.{}.into_iter().map(|v| v.0).collect::<Vec<_>>()", field.name),
                ),
                _ if field.optional => base_conversion.replace(
                    &format!("val.{}", field.name),
                    &format!("val.{}.map(|v| v.0)", field.name),
                ),
                _ => base_conversion.replace(&format!("val.{}", field.name), &format!("val.{}.0", field.name)),
            }
        } else {
            base_conversion
        };
        let is_flattened_optional = field.optional && matches!(field.ty, TypeRef::Optional(_));
        let base_conversion = if is_flattened_optional {
            if let TypeRef::Optional(inner) = &field.ty {
                let inner_conv = field_conversion_from_core_cfg(
                    &field.name,
                    inner.as_ref(),
                    true,
                    field.sanitized,
                    opaque_types,
                    config,
                );
                inner_conv.replace(&format!("val.{}", field.name), &format!("val.{}.flatten()", field.name))
            } else {
                base_conversion
            }
        } else {
            base_conversion
        };
        let needs_some_wrap = !is_flattened_optional
            && (config.field_is_optionalized(typ, field) || config.duration_field_is_optionalized(typ, field));
        let conversion = if needs_some_wrap {
            if let Some(expr) = base_conversion.strip_prefix(&format!("{}: ", field.name)) {
                format!("{}: Some({})", field.name, expr)
            } else {
                base_conversion
            }
        } else {
            base_conversion
        };
        let is_opaque_no_wrapper_field = field.core_wrapper == CoreWrapper::None
            && matches!(&field.ty, TypeRef::Named(n) if config
                .opaque_types
                .is_some_and(|opaque| opaque.contains(n.as_str())));
        let conversion = if is_opaque_no_wrapper_field {
            if config.trait_bridge_field_is_arc_wrapper(&field.name) {
                if let TypeRef::Named(name) = &field.ty {
                    let wrapper = format!("{}{}", config.type_name_prefix, name);
                    if field.optional {
                        format!(
                            "{}: val.{}.map(|v| {wrapper} {{ inner: std::sync::Arc::new(v) }})",
                            field.name, field.name
                        )
                    } else {
                        format!(
                            "{}: {wrapper} {{ inner: std::sync::Arc::new(val.{}) }}",
                            field.name, field.name
                        )
                    }
                } else {
                    format!("{}: Default::default()", field.name)
                }
            } else {
                format!("{}: Default::default()", field.name)
            }
        } else if !field.sanitized || field.core_wrapper == crate::core::ir::CoreWrapper::Cow {
            apply_core_wrapper_from_core(
                &conversion,
                &field.name,
                &field.ty,
                &field.core_wrapper,
                &field.vec_inner_core_wrapper,
                field.optional,
            )
        } else {
            conversion
        };
        // The `From` impl consumes the core value, so an owned `String` field can move out of it.
        // `to_string()` allocates and copies the whole value, which for a document/page/chunk
        // `content` is a full extra copy per node. A `Cow`, `&'static str` or borrowed field keeps
        // the string conversion (its wrapper is applied above or the core value is not owned). ~keep
        let conversion = if field.core_wrapper == CoreWrapper::None
            && matches!(&field.ty, TypeRef::String)
            && !typ.has_lifetime_params
        {
            conversion.replace(
                &format!("val.{}.to_string()", field.name),
                &format!("val.{}", field.name),
            )
        } else {
            conversion
        };
        // The same move applies to an owned `Vec<u8>`: the binding's byte payload can take the
        // vector instead of `to_vec()` copying an image, attachment or file body. A
        // `bytes::Bytes` field keeps the copy because its allocation may be shared. ~keep
        let conversion = if field.core_wrapper == CoreWrapper::None
            && (matches!(&field.ty, TypeRef::Bytes)
                || matches!(&field.ty, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Bytes)))
            && !typ.has_lifetime_params
        {
            conversion
                .replace(
                    &format!("val.{}.to_vec().into()", field.name),
                    &format!("val.{}.into()", field.name),
                )
                .replace(
                    &format!("val.{}.map(|v| v.to_vec().into())", field.name),
                    &format!("val.{}.map(Into::into)", field.name),
                )
        } else {
            conversion
        };
        let conversion = if is_bytes_list(field) {
            let list = if config.map_uses_jsvalue {
                jsvalue_bytes_list_from_core(&field.name, field, is_flattened_optional)
            } else if is_flattened_optional {
                bytes_list_from_core(&format!("val.{}.flatten()", field.name), field)
            } else {
                bytes_list_from_core(&format!("val.{}", field.name), field)
            };
            let list = if needs_some_wrap { format!("Some({list})") } else { list };
            format!("{}: {list}", field.name)
        } else {
            conversion
        };
        let binding_field = config.binding_field_name_owned(&typ.name, &field.name);
        let conversion = if binding_field != field.name {
            if let Some(expr) = conversion.strip_prefix(&format!("{}: ", field.name)) {
                format!("{binding_field}: {expr}")
            } else {
                conversion
            }
        } else {
            conversion
        };
        let carried = crate::codegen::private_accessors::is_private_accessor_field(typ, field);
        let conversion = if carried {
            crate::codegen::private_accessors::read_through_accessor(&conversion, "val", typ, &field.name)
        } else {
            conversion
        };
        // A cfg-gated field (`field.cfg`) was stripped from the binding struct's own
        // declaration above only when `strip_cfg_fields_from_binding_struct` is set; backends
        // that keep the field (Magnus) must repeat its gate on this struct-literal entry too,
        // or the field no longer exists on `Self` under a reduced feature set while this `From`
        // impl still tries to initialize it -- a `E0560`/`E0609` mismatch between the struct
        // declaration and its own conversion. ~keep
        let conversion = match field.cfg.as_deref() {
            Some(gate) if !gate.is_empty() => {
                let gate = config.restrict_field_gate(gate);
                format!("#[cfg({gate})]\n            {conversion}")
            }
            _ => conversion,
        };
        // An accessor borrows the whole of `val`, so a carried value is read before any other
        // field moves out of it (Rust evaluates a struct literal's fields in written order).
        let entries = if carried { &mut carried_fields } else { &mut fields };
        entries.push(conversion);
        if let Some(companion) = config
            .text_value_enum_names
            .and_then(|names| text_value_companion(&typ.fields, field, names))
        {
            entries.push(text_value_conversion(field, &companion));
        }
    }
    carried_fields.append(&mut fields);
    carried_fields.extend(skipped_carried_fields);
    let fields = carried_fields;

    let (needs_redundant_closure_allow, needs_useless_conversion_allow) =
        needs_clippy_allow(fields.iter().map(String::as_str));

    crate::codegen::template_env::render(
        "conversions/core_to_binding_impl",
        crate::alef_context! {
            core_path => core_path,
            binding_name => binding_name,
            has_lifetime_params => typ.has_lifetime_params,
            is_newtype => false,
            newtype_inner_expr => "",
            fields => fields,
            needs_redundant_closure_allow => needs_redundant_closure_allow,
            needs_useless_conversion_allow => needs_useless_conversion_allow,
        },
    )
}

/// The struct-literal entry that fills a text-projected field's `JsValue` companion with the
/// whole union. A value that cannot be serialized leaves the companion empty, so the getter
/// falls back to the display text.
fn text_value_conversion(field: &FieldDef, companion: &str) -> String {
    let name = &field.name;
    if text_value_field_is_optional(field) {
        format!("{companion}: val.{name}.as_ref().and_then(|v| serde_wasm_bindgen::to_value(v).ok())")
    } else {
        format!("{companion}: serde_wasm_bindgen::to_value(&val.{name}).ok()")
    }
}
