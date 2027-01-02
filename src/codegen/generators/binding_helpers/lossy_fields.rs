use crate::codegen::checked_int::checked_r_number_expr;
use crate::codegen::conversions::containers::{self, Ints};
use crate::codegen::conversions::helpers::{needs_f64_cast, needs_i32_cast};
use crate::codegen::conversions::{ConversionConfig, host_numbers};
use crate::core::ir::{CoreWrapper, PrimitiveType, TypeDef, TypeRef};
use ahash::AHashSet;

/// Generate a lossy binding→core struct literal for non-opaque delegation.
/// Sanitized fields use `Default::default()`, non-sanitized fields are cloned and converted.
/// Fields are accessed via `self.` (behind &self), so all non-Copy types need `.clone()`.
///
/// `opaque_types` is the set of opaque type names (Arc-wrapped handles, trait bridge aliases,
/// etc.). Fields whose `TypeRef::Named` type is in this set have no `From` impl in the binding
/// layer, so `Default::default()` is emitted for them instead of `.clone().into()`.
///
/// NOTE: This assumes all binding struct fields implement Clone. If a field type does not
/// implement Clone (e.g., `Mutex<T>`), it should be marked as `sanitized=true` so that
/// `Default::default()` is used instead of calling `.clone()`. Backends that exclude types
/// should mark such fields appropriately.
pub fn gen_lossy_binding_to_core_fields(
    typ: &TypeDef,
    core_import: &str,
    option_duration_on_defaults: bool,
    opaque_types: &AHashSet<String>,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
    skip_types: &[String],
) -> String {
    gen_lossy_binding_to_core_fields_inner(
        typ,
        core_import,
        false,
        option_duration_on_defaults,
        opaque_types,
        cast_uints_to_i32,
        cast_large_ints_to_f64,
        skip_types,
    )
}

/// Same as `gen_lossy_binding_to_core_fields` but declares `core_self` as mutable.
pub fn gen_lossy_binding_to_core_fields_mut(
    typ: &TypeDef,
    core_import: &str,
    option_duration_on_defaults: bool,
    opaque_types: &AHashSet<String>,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
    skip_types: &[String],
) -> String {
    gen_lossy_binding_to_core_fields_inner(
        typ,
        core_import,
        true,
        option_duration_on_defaults,
        opaque_types,
        cast_uints_to_i32,
        cast_large_ints_to_f64,
        skip_types,
    )
}

#[allow(clippy::too_many_arguments)]
fn gen_lossy_binding_to_core_fields_inner(
    typ: &TypeDef,
    core_import: &str,
    needs_mut: bool,
    option_duration_on_defaults: bool,
    opaque_types: &AHashSet<String>,
    cast_uints_to_i32: bool,
    cast_large_ints_to_f64: bool,
    skip_types: &[String],
) -> String {
    let core_path = crate::codegen::conversions::core_type_path(typ, core_import);
    let mut_kw = if needs_mut { "mut " } else { "" };

    if typ.has_lifetime_params {
        return format!("let {mut_kw}core_self = {core_path}::from(self.clone());\n        ");
    }

    // clippy::needless_update because the trailer is intentionally emitted even
    let allow = if typ.has_stripped_cfg_fields || typ.has_default {
        "#[allow(clippy::needless_update)]\n        "
    } else {
        ""
    };
    let carried_fields: Vec<&crate::core::ir::FieldDef> =
        crate::codegen::skipped_fields::carried_skipped_fields(typ).collect();
    let has_carried = !carried_fields.is_empty();
    let mut out = if has_carried {
        format!("{allow}let {mut_kw}core_self = {{\n            let mut __alef_core_self = {core_path} {{\n")
    } else {
        format!("{allow}let {mut_kw}core_self = {core_path} {{\n")
    };
    let core_has_default = typ.has_default;
    for field in &typ.fields {
        if field.binding_excluded {
            if !core_has_default {
                out.push_str(&crate::codegen::template_env::render(
                    "binding_helpers/struct_field_default.jinja",
                    crate::alef_context! {
                        name => &field.name,
                    },
                ));
                out.push('\n');
            }
            continue;
        }
        if field.cfg.is_some() {
            continue;
        }
        let name = &field.name;
        if field.sanitized && field.core_wrapper != CoreWrapper::Cow {
            out.push_str(&crate::codegen::template_env::render(
                "binding_helpers/struct_field_default.jinja",
                crate::alef_context! {
                    name => &field.name,
                },
            ));
            out.push('\n');
            continue;
        }
        let is_opaque_named = match &field.ty {
            TypeRef::Named(n) => opaque_types.contains(n.as_str()),
            TypeRef::Optional(inner) => {
                matches!(inner.as_ref(), TypeRef::Named(n) if opaque_types.contains(n.as_str()))
            }
            _ => false,
        };
        if is_opaque_named {
            out.push_str(&crate::codegen::template_env::render(
                "binding_helpers/struct_field_default.jinja",
                crate::alef_context! {
                    name => &field.name,
                },
            ));
            out.push('\n');
            continue;
        }
        let numbers = ConversionConfig {
            cast_uints_to_i32,
            cast_large_ints_to_f64,
            ..ConversionConfig::default()
        };
        let source = format!("self.{name}.clone()");
        let host_numbers = host_numbers::value_to_core(&source, name, &field.ty, field.optional, &numbers);
        let is_skip_named = match &field.ty {
            TypeRef::Named(n) => skip_types.contains(n),
            TypeRef::Optional(inner) => {
                matches!(inner.as_ref(), TypeRef::Named(n) if skip_types.contains(n))
            }
            _ => false,
        };
        if is_skip_named {
            out.push_str(&crate::codegen::template_env::render(
                "binding_helpers/default_field.jinja",
                crate::alef_context! {
                    name => &name,
                },
            ));
            continue;
        }
        let millis = if cast_large_ints_to_f64 {
            checked_r_number_expr("v", &PrimitiveType::U64, name)
        } else {
            "v".to_string()
        };
        let element = format!("std::time::Duration::from_millis({millis})");
        let durations = containers::from_self(name, &field.ty, field.optional, &element, Ints::Kept);
        let expr = match &field.ty {
            _ if let Some(converted) = host_numbers => converted,
            _ if let Some(durations) = durations => durations,
            TypeRef::Primitive(p) if cast_uints_to_i32 && needs_i32_cast(p) => {
                if field.optional {
                    format!("self.{name}.map(|v| {})", checked_r_number_expr("v", p, name))
                } else {
                    checked_r_number_expr(&format!("self.{name}"), p, name)
                }
            }
            TypeRef::Primitive(p) if cast_large_ints_to_f64 && needs_f64_cast(p) => {
                if field.optional {
                    format!("self.{name}.map(|v| {})", checked_r_number_expr("v", p, name))
                } else {
                    checked_r_number_expr(&format!("self.{name}"), p, name)
                }
            }
            TypeRef::Primitive(_) => format!("self.{name}"),
            TypeRef::Duration => {
                // A host that counts milliseconds as a double narrows them with a range check. ~keep
                let from_millis = if cast_large_ints_to_f64 {
                    format!("|v| {element}")
                } else {
                    "std::time::Duration::from_millis".to_string()
                };
                if field.optional {
                    format!("self.{name}.map({from_millis})")
                } else if option_duration_on_defaults && typ.has_default {
                    format!("self.{name}.map({from_millis}).unwrap_or_default()")
                } else if cast_large_ints_to_f64 {
                    let millis = checked_r_number_expr(&format!("self.{name}"), &PrimitiveType::U64, name);
                    format!("std::time::Duration::from_millis({millis})")
                } else {
                    format!("std::time::Duration::from_millis(self.{name})")
                }
            }
            TypeRef::String => {
                if matches!(field.core_wrapper, CoreWrapper::Cow | CoreWrapper::Box) {
                    if field.optional {
                        format!("self.{name}.clone().map(Into::into)")
                    } else {
                        format!("self.{name}.clone().into()")
                    }
                } else {
                    format!("self.{name}.clone()")
                }
            }
            TypeRef::Bytes => {
                if field.core_wrapper == CoreWrapper::Bytes && field.optional {
                    format!("self.{name}.clone().map(Into::into)")
                } else if field.core_wrapper == CoreWrapper::Bytes {
                    format!("self.{name}.clone().into()")
                } else {
                    format!("self.{name}.clone()")
                }
            }
            TypeRef::Char => {
                if field.optional {
                    format!("self.{name}.as_ref().and_then(|s| s.chars().next())")
                } else {
                    format!("self.{name}.chars().next().unwrap_or('*')")
                }
            }
            TypeRef::Path => {
                if field.optional {
                    format!("self.{name}.clone().map(Into::into)")
                } else {
                    format!("self.{name}.clone().into()")
                }
            }
            TypeRef::Named(_) => {
                if field.optional {
                    if field.is_boxed {
                        format!("self.{name}.clone().map(|v| Box::new(v.into()))")
                    } else {
                        format!("self.{name}.clone().map(Into::into)")
                    }
                } else {
                    format!("self.{name}.clone().into()")
                }
            }
            TypeRef::Vec(inner) => match inner.as_ref() {
                // `Arc` elements are wrapped afterwards by `wrap_self_field_in_arc`. ~keep
                TypeRef::Bytes if field.vec_inner_core_wrapper == CoreWrapper::None => {
                    let collect = "into_iter().map(|v| Vec::<u8>::from(v).into()).collect()";
                    if field.optional {
                        format!("self.{name}.clone().map(|v| v.{collect})")
                    } else {
                        format!("self.{name}.clone().{collect}")
                    }
                }
                TypeRef::Named(_) => {
                    if field.optional {
                        format!("self.{name}.clone().map(|v| v.into_iter().map(Into::into).collect())")
                    } else {
                        format!("self.{name}.clone().into_iter().map(Into::into).collect()")
                    }
                }
                TypeRef::Primitive(p) if cast_uints_to_i32 && needs_i32_cast(p) => {
                    if field.optional {
                        let element = checked_r_number_expr("x", p, name);
                        format!("self.{name}.clone().map(|v| v.into_iter().map(|x| {element}).collect())")
                    } else {
                        let element = checked_r_number_expr("v", p, name);
                        format!("self.{name}.clone().into_iter().map(|v| {element}).collect()")
                    }
                }
                TypeRef::Primitive(p) if cast_large_ints_to_f64 && needs_f64_cast(p) => {
                    if field.optional {
                        let element = checked_r_number_expr("x", p, name);
                        format!("self.{name}.clone().map(|v| v.into_iter().map(|x| {element}).collect())")
                    } else {
                        let element = checked_r_number_expr("v", p, name);
                        format!("self.{name}.clone().into_iter().map(|v| {element}).collect()")
                    }
                }
                _ => format!("self.{name}.clone()"),
            },
            TypeRef::Optional(inner) => {
                let base = match inner.as_ref() {
                    TypeRef::Named(_) => {
                        if field.is_boxed {
                            format!("self.{name}.clone().map(|v| Box::new(v.into()))")
                        } else {
                            format!("self.{name}.clone().map(Into::into)")
                        }
                    }
                    TypeRef::Duration => {
                        format!("self.{name}.map(|v| std::time::Duration::from_millis(v as u64))")
                    }
                    TypeRef::Vec(vi) if matches!(vi.as_ref(), TypeRef::Named(_)) => {
                        format!("self.{name}.clone().map(|v| v.into_iter().map(Into::into).collect())")
                    }
                    TypeRef::Vec(vi) => match vi.as_ref() {
                        TypeRef::Primitive(p) if cast_uints_to_i32 && needs_i32_cast(p) => {
                            let element = checked_r_number_expr("x", p, name);
                            format!("self.{name}.clone().map(|v| v.into_iter().map(|x| {element}).collect())")
                        }
                        TypeRef::Primitive(p) if cast_large_ints_to_f64 && needs_f64_cast(p) => {
                            let element = checked_r_number_expr("x", p, name);
                            format!("self.{name}.clone().map(|v| v.into_iter().map(|x| {element}).collect())")
                        }
                        _ => format!("self.{name}.clone()"),
                    },
                    _ => format!("self.{name}.clone()"),
                };
                if field.optional {
                    format!("({base}).map(Some)")
                } else {
                    base
                }
            }
            TypeRef::Map(_, v) => match v.as_ref() {
                TypeRef::Json => {
                    if field.optional {
                        format!(
                            "self.{name}.clone().map(|m| m.into_iter().map(|(k, v)| \
                                 (k.into(), serde_json::from_str(&v).unwrap_or(serde_json::Value::String(v)))).collect())"
                        )
                    } else {
                        format!(
                            "self.{name}.clone().into_iter().map(|(k, v)| \
                                 (k.into(), serde_json::from_str(&v).unwrap_or(serde_json::Value::String(v)))).collect()"
                        )
                    }
                }
                TypeRef::Named(_) => {
                    if field.optional {
                        format!(
                            "self.{name}.clone().map(|m| m.into_iter().map(|(k, v)| (k.into(), v.into())).collect())"
                        )
                    } else {
                        format!("self.{name}.clone().into_iter().map(|(k, v)| (k.into(), v.into())).collect()")
                    }
                }
                TypeRef::Primitive(p) if cast_uints_to_i32 && needs_i32_cast(p) => {
                    let element = checked_r_number_expr("v", p, name);
                    if field.optional {
                        format!(
                            "self.{name}.clone().map(|m| m.into_iter().map(|(k, v)| (k.into(), {element})).collect())"
                        )
                    } else {
                        format!("self.{name}.clone().into_iter().map(|(k, v)| (k.into(), {element})).collect()")
                    }
                }
                TypeRef::Primitive(p) if cast_large_ints_to_f64 && needs_f64_cast(p) => {
                    let element = checked_r_number_expr("v", p, name);
                    if field.optional {
                        format!(
                            "self.{name}.clone().map(|m| m.into_iter().map(|(k, v)| (k.into(), {element})).collect())"
                        )
                    } else {
                        format!("self.{name}.clone().into_iter().map(|(k, v)| (k.into(), {element})).collect()")
                    }
                }
                _ => {
                    if field.optional {
                        format!("self.{name}.clone().map(|m| m.into_iter().map(|(k, v)| (k.into(), v)).collect())")
                    } else {
                        format!("self.{name}.clone().into_iter().map(|(k, v)| (k.into(), v)).collect()")
                    }
                }
            },
            TypeRef::Unit => format!("self.{name}.clone()"),
            TypeRef::Json => {
                if field.optional {
                    format!("self.{name}.as_ref().and_then(|s| serde_json::from_str(s).ok())")
                } else {
                    format!("serde_json::from_str(&self.{name}).unwrap_or_default()")
                }
            }
        };
        let expr = if let Some(wrapper) = &field.newtype_wrapper {
            crate::codegen::conversions::helpers::apply_field_newtype_to_core(&expr, &field.ty, field.optional, wrapper)
        } else {
            expr
        };
        let expr = crate::codegen::conversions::wrap_self_field_in_arc(expr, field);
        // ~keep Convert the binding value before boxing because Box<Core> cannot convert from Binding.
        let expr = if field.is_boxed && matches!(&field.ty, TypeRef::Named(_)) {
            if field.optional {
                expr
            } else {
                format!("Box::new({expr})")
            }
        } else {
            expr
        };
        out.push_str(&crate::codegen::template_env::render(
            "binding_helpers/struct_field_line.jinja",
            crate::alef_context! {
                name => &field.name,
                expr => &expr,
            },
        ));
        out.push('\n');
    }
    // cfg-stripped trailer stays unconditional because the `#[cfg(...)]` gates
    if typ.has_stripped_cfg_fields || typ.has_default {
        out.push_str("            ..Default::default()\n");
    }
    if has_carried {
        out.push_str("            };\n");
        for field in carried_fields {
            let carry_name = crate::codegen::skipped_fields::carried_field_name(&field.name);
            out.push_str(&format!(
                "            if let Some(__alef_carried_value) = self.{carry_name}.clone() {{ __alef_core_self.{} = __alef_carried_value; }}\n",
                field.name
            ));
        }
        out.push_str("            __alef_core_self\n        };\n        ");
        return out;
    }
    out.push_str("        };\n        ");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::FieldDef;

    #[test]
    fn optional_boxed_named_field_boxes_after_conversion() {
        let typ = TypeDef {
            name: "Container".into(),
            rust_path: "sample::Container".into(),
            fields: vec![FieldDef {
                name: "child".into(),
                ty: TypeRef::Optional(Box::new(TypeRef::Named("Child".into()))),
                optional: false,
                is_boxed: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let output = gen_lossy_binding_to_core_fields(&typ, "sample", false, &AHashSet::new(), false, false, &[]);
        assert!(output.contains("child: self.child.clone().map(|v| Box::new(v.into()))"));
    }
}

#[cfg(test)]
mod carried_field_tests {
    use super::*;
    use crate::core::ir::FieldDef;

    #[test]
    fn carried_field_is_restored_from_cloned_private_storage_in_lossy_conversion() {
        let typ = TypeDef {
            name: "Config".into(),
            rust_path: "sample::Config".into(),
            has_default: false,
            fields: vec![
                FieldDef {
                    name: "label".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                },
                FieldDef {
                    name: "internal".into(),
                    ty: TypeRef::Primitive(crate::core::ir::PrimitiveType::U64),
                    binding_excluded: true,
                    binding_exclusion_reason: Some("alef(skip)".into()),
                    carried_core_eligible: Some(true),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let output = gen_lossy_binding_to_core_fields(&typ, "sample", false, &AHashSet::new(), false, false, &[]);
        assert!(
            output.contains(
                "if let Some(__alef_carried_value) = self.__alef_carried_internal.clone() { __alef_core_self.internal = __alef_carried_value; }"
            ),
            "{output}"
        );
        assert!(output.contains("internal: Default::default()"), "{output}");
        syn::parse_file(&format!(
            "impl Config {{ fn build_self(&self) -> sample::Config {{ {output} core_self }} }}"
        ))
        .expect("lossy carried restore must be valid Rust");
    }

    #[test]
    fn a_method_receiver_converts_every_container_of_durations() {
        let list = TypeRef::Vec(Box::new(TypeRef::Duration));
        let field = |name: &str, ty: TypeRef, optional: bool| FieldDef {
            name: name.into(),
            ty,
            optional,
            ..Default::default()
        };
        let typ = TypeDef {
            name: "Schedule".into(),
            rust_path: "sample::Schedule".into(),
            fields: vec![
                field("delays", list.clone(), false),
                field("maybe", list.clone(), true),
                field("wrapped", TypeRef::Optional(Box::new(list)), false),
                field(
                    "named",
                    TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Duration)),
                    false,
                ),
            ],
            ..Default::default()
        };
        let output = gen_lossy_binding_to_core_fields(&typ, "sample", false, &AHashSet::new(), false, false, &[]);

        let element = "std::time::Duration::from_millis(v)";
        for expected in [
            format!("delays: self.delays.clone().into_iter().map(|v| {element}).collect()"),
            format!("maybe: self.maybe.clone().map(|v| v.into_iter().map(|v| {element}).collect())"),
            format!("wrapped: self.wrapped.clone().map(|v| v.into_iter().map(|v| {element}).collect())"),
            format!("named: self.named.clone().into_iter().map(|(k, v)| (k.into(), {element})).collect()"),
        ] {
            assert!(output.contains(&expected), "{expected}\n{output}");
        }
    }
}
