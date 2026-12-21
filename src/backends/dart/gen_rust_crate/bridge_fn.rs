#[path = "bridge_fn/borrow_shapes.rs"]
mod borrow_shapes;
#[path = "bridge_fn/borrowed_error_inputs.rs"]
pub(super) mod borrowed_error_inputs;
#[path = "bridge_fn/newtypes.rs"]
mod newtypes;

use crate::codegen::mut_writeback;
use crate::core::ir::{FunctionDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

use super::conversions::{
    dart_call_arg, dart_call_arg_checked, frb_rust_type_inner, frb_widens_primitive, primitive_name,
};
use super::helpers::emit_cleaned_dartdoc;

/// Plan for the single `&mut T` DTO parameter a writeback binding must hand back to its caller.
///
/// Built once per function so both the call-argument closure and the final body construction
/// agree on the same core-typed intermediate variable. ~keep
struct WritebackPlan {
    param_name: String,
    core_var: String,
    mirror_name: String,
    init_expr: String,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_bridge_fn(
    out: &mut String,
    f: &FunctionDef,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    types_needing_from_conversion: &std::collections::HashSet<String>,
    opaque_type_names: &std::collections::HashSet<String>,
    stub_methods: &[String],
    types: &[TypeDef],
    errors: &[crate::core::ir::ErrorDef],
) -> anyhow::Result<()> {
    borrowed_error_inputs::validate(f, errors, types)?;
    newtypes::validate(f)?;
    borrow_shapes::validate_opaque(f, opaque_type_names)?;
    let opaque_ahash: ahash::AHashSet<String> = opaque_type_names.iter().cloned().collect();
    mut_writeback::reject_unsupported_writeback(&f.name, &f.params, &f.return_type, &opaque_ahash)?;
    let writeback_plan: Option<WritebackPlan> =
        mut_writeback::writeback_param(&f.params, &f.return_type, &opaque_ahash).map(|p| {
            let mirror_name = mut_writeback::writeback_type_name(p)
                .expect("writeback param is Named")
                .to_string();
            let core_ty = resolve_core_type(&mirror_name, source_crate_name, type_paths);
            let init_expr = if types_needing_from_conversion.contains(mirror_name.as_str()) {
                format!("{core_ty}::from({})", p.name)
            } else {
                format!(
                    "unsafe {{ std::mem::transmute::<{mirror_name}, {core_ty}>({}) }}",
                    p.name
                )
            };
            WritebackPlan {
                param_name: p.name.clone(),
                core_var: format!("{}_core", p.name),
                mirror_name,
                init_expr,
            }
        });
    let effective_return_type: TypeRef = mut_writeback::effective_return_type(&f.params, &f.return_type, &opaque_ahash)
        .unwrap_or_else(|| f.return_type.clone());

    emit_cleaned_dartdoc(out, &f.doc, "");

    let fn_name = &f.name;
    let async_kw = if f.is_async { "async " } else { "" };

    // though they are layout-identical via `#[frb(mirror(T))]`.
    let params: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            let mut rust_ty = frb_rust_type_mirror(&p.ty, p.optional);
            let is_opaque_handle = if let TypeRef::Named(type_name) = &p.ty {
                opaque_type_names.contains(type_name.as_str())
            } else {
                false
            };
            if is_opaque_handle && p.is_ref {
                rust_ty = format!("&{}{rust_ty}", if p.is_mut { "mut " } else { "" });
            }
            let mut_prefix = if p.is_mut && is_opaque_handle && !p.is_ref {
                "mut "
            } else {
                ""
            };
            format!("{mut_prefix}{}: {rust_ty}", p.name)
        })
        .collect();

    let has_error = f.error_type.is_some();
    let error_type = super::error_bridge::result_error_type(f.error_type.as_deref(), errors);
    let error_mapper = super::error_bridge::error_mapper(f.error_type.as_deref(), errors);
    let conversion_is_fallible = has_error
        && f.params
            .iter()
            .any(|param| parameter_needs_checked_conversion(param, types));
    let (return_ty, has_explicit_return) = if has_error {
        (
            format!(
                "Result<{}, {}>",
                frb_rust_type_mirror(&effective_return_type, false),
                error_type
            ),
            true,
        )
    } else if matches!(effective_return_type, TypeRef::Unit) {
        (String::new(), false)
    } else {
        (frb_rust_type_mirror(&effective_return_type, false), true)
    };

    out.push_str(&crate::backends::dart::template_env::render(
        "rust_bridge_fn_open.jinja",
        crate::alef_context! {
            async_kw => async_kw,
            fn_name => fn_name.as_str(),
            params => params.join(", "),
            return_ty => return_ty.as_str(),
            has_explicit_return => has_explicit_return,
            source_cfg => f.cfg.as_deref().unwrap_or(""),
        },
    ));

    if stub_methods.contains(fn_name) {
        out.push_str(&crate::backends::dart::template_env::render(
            "rust_bridge_stub_body.rs.jinja",
            crate::alef_context! {
                fn_name => fn_name.as_str(),
            },
        ));
        return Ok(());
    }

    let resolved_path = if f.rust_path.is_empty() {
        format!("{source_crate_name}::{fn_name}")
    } else {
        f.rust_path.replace('-', "_")
    };

    if f.return_sanitized {
        out.push_str(&sanitized_return_body(&f.return_type, fn_name, has_error, &f.params));
        out.push_str("}\n");
        return Ok(());
    }

    let mut pre_call_bindings: Vec<String> = Vec::new();

    // `#[frb(mirror(T))]`) are received as the local mirror type but the core fn
    let call_args: Vec<String> = f
        .params
        .iter()
        .map(|p| {
            if let Some(plan) = &writeback_plan
                && plan.param_name == p.name
            {
                if conversion_is_fallible {
                    append_unsigned_field_checks(&mut pre_call_bindings, p, types);
                    append_json_param_check(&mut pre_call_bindings, p);
                }
                return format!("&mut {}", plan.core_var);
            }
            if let TypeRef::Map(_, _) = &p.ty
                && p.newtype_wrapper.is_none()
            {
                if p.map_is_ahash && p.map_key_is_cow {
                    let bound_name = format!("__{}_ahash", p.name);
                    pre_call_bindings.push(format!(
                        "    let {bound_name} = {}.map(|m| m.into_iter().map(|(k, v)| (std::borrow::Cow::Owned(k), serde_json::Value::String(v))).collect::<ahash::AHashMap<std::borrow::Cow<'static, str>, serde_json::Value>>());",
                        p.name
                    ));
                    return if p.optional && p.is_ref {
                        format!("{bound_name}.as_ref()")
                    } else if p.is_ref {
                        format!("{bound_name}.as_ref().unwrap()")
                    } else {
                        bound_name
                    };
                }
                if p.map_is_btree {
                    let bound_name = format!("__{}_btree", p.name);
                    if p.optional {
                        pre_call_bindings.push(format!(
                            "    let {bound_name} = {}.map(|m| m.into_iter().collect::<std::collections::BTreeMap<String, String>>());",
                            p.name
                        ));
                        return if p.is_ref {
                            format!("{bound_name}.as_ref()")
                        } else {
                            bound_name
                        };
                    }
                    pre_call_bindings.push(format!(
                        "    let {bound_name} = {}.into_iter().collect::<std::collections::BTreeMap<String, String>>();",
                        p.name
                    ));
                    return if p.is_ref {
                        format!("&{bound_name}")
                    } else {
                        bound_name
                    };
                }
            }
            if conversion_is_fallible {
                append_unsigned_field_checks(&mut pre_call_bindings, p, types);
                append_json_param_check(&mut pre_call_bindings, p);
            }
            dart_call_arg_with_mirror_transmute(
                p,
                source_crate_name,
                type_paths,
                types_needing_from_conversion,
                opaque_type_names,
                conversion_is_fallible,
            )
        })
        .collect();

    let call = format!("{resolved_path}({})", call_args.join(", "));

    let body = if let Some(plan) = &writeback_plan {
        crate::backends::dart::template_env::render(
            "rust_bridge_writeback_body.rs.jinja",
            crate::alef_context! {
                core_var => &plan.core_var,
                init_expr => &plan.init_expr,
                call => &call,
                is_async => f.is_async,
                has_error => has_error,
                error_mapper => error_mapper,
                return_expr => format!("{}::from({})", plan.mirror_name, plan.core_var),
            },
        )
    } else {
        let ret_transform = if let Some(wrapper) = &f.return_newtype_wrapper {
            RetTransform::Newtype(f.return_type.clone(), wrapper.clone(), f.returns_ref)
        } else {
            return_transform(
                &f.return_type,
                source_crate_name,
                type_paths,
                opaque_type_names,
                f.returns_ref,
            )
        };

        let result_cast = if matches!(ret_transform, RetTransform::None) {
            build_primitive_result_cast(&f.return_type, f.returns_ref)
        } else {
            String::new()
        };

        build_body(
            &call,
            &result_cast,
            &ret_transform,
            has_error,
            f.is_async,
            matches!(f.return_type, TypeRef::Unit),
            error_mapper,
        )
    };

    if !pre_call_bindings.is_empty() {
        for binding in &pre_call_bindings {
            out.push_str(binding);
            out.push('\n');
        }
    }
    out.push_str(&body);
    out.push_str("}\n");
    Ok(())
}

/// Build the FRB-friendly parameter type using **local mirror names** (no source-crate prefix).
/// FRB decodes wire bytes into local `crate::T` mirror types and passes them to bridge fns.
pub(crate) fn frb_rust_type_mirror(ty: &TypeRef, optional: bool) -> String {
    let inner = frb_rust_type_mirror_inner(ty);
    if optional { format!("Option<{inner}>") } else { inner }
}

fn frb_rust_type_mirror_inner(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Primitive(p) => frb_rust_type_inner(&TypeRef::Primitive(p.clone())),
        TypeRef::String | TypeRef::Char => "String".to_string(),
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::Optional(inner) => format!("Option<{}>", frb_rust_type_mirror_inner(inner)),
        TypeRef::Vec(inner) => format!("Vec<{}>", frb_rust_type_mirror_inner(inner)),
        TypeRef::Map(k, v) => format!(
            "std::collections::HashMap<{}, {}>",
            frb_rust_type_mirror_inner(k),
            frb_rust_type_mirror_inner(v)
        ),
        TypeRef::Named(name) => name.clone(),
        TypeRef::Path => "String".to_string(),
        TypeRef::Unit => "()".to_string(),
        TypeRef::Json => "String".to_string(),
        TypeRef::Duration => "i64".to_string(),
    }
}

/// Build call-site expression for one parameter, transmuting Named mirror types to core types.
///
/// For Named types without sanitized fields, the bridge fn receives the local mirror type
/// (`crate::T`) but the core function expects source-crate `T`. Since `#[frb(mirror(T))]`
/// guarantees identical layout for non-sanitized structs, `unsafe { std::mem::transmute }`
/// is sound and zero-cost for those.
///
/// For Named types with sanitized fields (e.g. a config DTO with `Option<String>`
/// in the mirror but different-sized types in core),
/// we use `SourceT::from(name)` instead to avoid UB from layout mismatches.
fn dart_call_arg_with_mirror_transmute(
    p: &ParamDef,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
    types_needing_from_conversion: &std::collections::HashSet<String>,
    opaque_type_names: &std::collections::HashSet<String>,
    checked: bool,
) -> String {
    if p.newtype_wrapper.is_some() {
        return newtypes::argument(p, checked);
    }
    let name = &p.name;
    let original = p.original_type.as_deref().unwrap_or("");
    let stripped_orig = original
        .trim()
        .trim_start_matches('&')
        .trim_start_matches("mut ")
        .trim();

    if !stripped_orig.is_empty() && stripped_orig.starts_with("Vec(") && stripped_orig.contains("Named(\"(") {
        let tuple_inner = stripped_orig
            .find("Named(\"(")
            .and_then(|start| {
                let rest = &stripped_orig[start + 8..];
                rest.find(")\")")
                    .map(|end| rest[..end].trim_end_matches(')').to_string())
            })
            .unwrap_or_default();
        if tuple_inner.starts_with("PathBuf,") || tuple_inner.starts_with("PathBuf ,") {
            return format!("{name}.into_iter().map(|p| (std::path::PathBuf::from(p), None)).collect::<Vec<_>>()");
        }
        if tuple_inner.starts_with("Vec<u8>,") || tuple_inner.starts_with("Vec<u8> ,") {
            return format!(
                "{{ let _ = {name}; compile_error!(\"alef cannot bridge Vec<(Vec<u8>, ...)> through Dart FRB; configure dart.exclude_functions for this item\") }}"
            );
        }
    }

    if matches!(p.ty, TypeRef::Path) {
        if p.optional {
            if p.is_ref {
                return format!("{name}.as_ref().map(std::path::Path::new)");
            }
            return format!("{name}.map(std::path::PathBuf::from)");
        }
        if p.is_ref {
            return format!("&std::path::PathBuf::from({name})");
        }
        return format!("std::path::PathBuf::from({name})");
    }

    if let TypeRef::Primitive(prim) = &p.ty {
        let target = primitive_name(prim);
        if frb_widens_primitive(prim) {
            if checked
                && matches!(
                    prim,
                    PrimitiveType::U8
                        | PrimitiveType::U16
                        | PrimitiveType::U32
                        | PrimitiveType::U64
                        | PrimitiveType::Usize
                )
            {
                return dart_call_arg_checked(p, true);
            }
            if p.optional {
                return format!("{name}.map(|v| v as {target})");
            }
            return if p.is_ref {
                format!("&({name} as {target})")
            } else {
                format!("{name} as {target}")
            };
        }
    }

    if let TypeRef::Vec(inner) = &p.ty
        && let TypeRef::Primitive(prim) = inner.as_ref()
    {
        let target = primitive_name(prim);
        if frb_widens_primitive(prim) {
            if p.optional {
                if p.is_ref {
                    return format!(
                        "{name}.as_ref().map(|v| v.iter().map(|x| *x as {target}).collect::<Vec<_>>()).as_deref()"
                    );
                }
                return format!("{name}.map(|v| v.into_iter().map(|x| x as {target}).collect::<Vec<_>>())");
            }
            if p.is_ref {
                return format!("{name}.iter().map(|x| *x as {target}).collect::<Vec<_>>().as_slice()");
            }
            return format!("{name}.into_iter().map(|x| x as {target}).collect::<Vec<_>>()");
        }
    }

    // These use #[frb(opaque)] struct { inner: source::T } pattern, so the bridge fn
    if let TypeRef::Named(type_name) = &p.ty
        && opaque_type_names.contains(type_name.as_str())
    {
        if p.optional {
            if p.is_ref {
                return format!("{name}.as_ref().map(|h| &h.inner)");
            }
            return format!("{name}.map(|h| h.inner)");
        }
        if p.is_mut {
            return format!("&mut {name}.inner");
        }
        if p.is_ref {
            return format!("&{name}.inner");
        }
        return format!("{name}.inner");
    }

    if let TypeRef::Named(type_name) = &p.ty {
        let core_ty = resolve_core_type(type_name, source_crate_name, type_paths);
        if types_needing_from_conversion.contains(type_name.as_str()) {
            return build_named_in_from(name, type_name, &core_ty, p.is_ref, p.is_mut, p.optional);
        }
        return build_named_in_transmute(name, type_name, &core_ty, p.is_ref, p.is_mut, p.optional);
    }

    if let TypeRef::Vec(inner) = &p.ty
        && p.is_ref
        && !p.optional
        && !matches!(inner.as_ref(), TypeRef::Named(_))
    {
        if matches!(inner.as_ref(), TypeRef::String) && p.vec_inner_is_ref {
            return format!("&{name}.iter().map(|s| s.as_str()).collect::<Vec<_>>()");
        }
        return format!("&{name}");
    }

    if let TypeRef::Vec(inner) = &p.ty
        && let TypeRef::Named(type_name) = inner.as_ref()
    {
        let core_ty = resolve_core_type(type_name, source_crate_name, type_paths);
        if types_needing_from_conversion.contains(type_name.as_str()) {
            if p.optional {
                return format!("{name}.map(|v| v.into_iter().map({core_ty}::from).collect::<Vec<_>>())");
            }
            let collected = format!("{name}.into_iter().map({core_ty}::from).collect::<Vec<_>>()");
            return if p.is_ref { format!("&{collected}") } else { collected };
        }
        if p.optional {
            return format!(
                "{name}.map(|v| v.into_iter().map(|x| unsafe {{ std::mem::transmute::<{type_name}, {core_ty}>(x) }}).collect::<Vec<_>>())"
            );
        }
        if p.is_ref {
            return format!(
                "unsafe {{ std::slice::from_raw_parts(\
                        std::mem::transmute::<*const {type_name}, *const {core_ty}>({name}.as_ptr()), \
                        {name}.len()) }}"
            );
        }
        if p.is_mut {
            return format!(
                "unsafe {{ std::slice::from_raw_parts_mut(\
                        std::mem::transmute::<*mut {type_name}, *mut {core_ty}>({name}.as_mut_ptr()), \
                        {name}.len()) }}"
            );
        }
        return format!(
            "{name}.into_iter().map(|x| unsafe {{ std::mem::transmute::<{type_name}, {core_ty}>(x) }}).collect::<Vec<_>>()"
        );
    }

    if let TypeRef::Optional(inner) = &p.ty
        && matches!(inner.as_ref(), TypeRef::Bytes)
        && p.is_ref
    {
        return format!("{name}.as_deref()");
    }

    if let TypeRef::Optional(inner) = &p.ty
        && let TypeRef::Named(type_name) = inner.as_ref()
    {
        let core_ty = resolve_core_type(type_name, source_crate_name, type_paths);
        if types_needing_from_conversion.contains(type_name.as_str()) {
            return format!("{name}.map({core_ty}::from)");
        }
        return format!("{name}.map(|v| unsafe {{ std::mem::transmute::<{type_name}, {core_ty}>(v) }})");
    }

    if matches!(p.ty, TypeRef::Json) {
        if p.optional {
            return format!("{name}.as_deref().and_then(|s| serde_json::from_str(s).ok())");
        } else {
            return format!("serde_json::from_str(&{name}).unwrap_or(serde_json::Value::Null)");
        }
    }

    dart_call_arg(p)
}

fn append_unsigned_field_checks(bindings: &mut Vec<String>, param: &ParamDef, types: &[TypeDef]) {
    let Some((type_name, many, type_optional)) = dto_parameter_shape(&param.ty) else {
        return;
    };
    let Some(type_def) = types.iter().find(|candidate| candidate.name == *type_name) else {
        return;
    };
    let mut counter = 0usize;
    let mut visited = std::collections::HashSet::new();
    visited.insert(type_def.name.clone());
    let body = collect_unsigned_checks(type_def, "item", types, &mut counter, &mut visited);
    if body.is_empty() {
        return;
    }
    let body = body.join(" ");
    let optional = param.optional || type_optional;
    if many && optional {
        bindings.push(format!(
            "    if let Some(values) = &{} {{ for item in values {{ {body} }} }}",
            param.name
        ));
    } else if many {
        bindings.push(format!("    for item in &{} {{ {body} }}", param.name));
    } else if optional {
        bindings.push(format!("    if let Some(item) = &{} {{ {body} }}", param.name));
    } else {
        bindings.push(format!("    let item = &{}; {body}", param.name));
    }
}

/// Build range checks for every unsigned primitive reachable from `type_def`, recursively through
/// nested mirrored structs, optionals, vectors and maps. Mirrors and Dart carry most unsigned
/// integers as widened `i64`; converting them with `as` would wrap, so fallible bridge calls
/// reject out-of-range values before the mirror-to-core `From` conversion runs.
fn collect_unsigned_checks(
    type_def: &TypeDef,
    base: &str,
    types: &[TypeDef],
    counter: &mut usize,
    visited: &mut std::collections::HashSet<String>,
) -> Vec<String> {
    let mut checks = Vec::new();
    for field in crate::codegen::shared::binding_fields(&type_def.fields) {
        let expr = format!("{base}.{}", field.name);
        let is_copy = unsigned_primitive(&field.ty).is_some();
        let field_ty = if field.optional && !matches!(field.ty, TypeRef::Optional(_)) {
            std::borrow::Cow::Owned(TypeRef::Optional(Box::new(field.ty.clone())))
        } else {
            std::borrow::Cow::Borrowed(&field.ty)
        };
        checks.extend(emit_value_unsigned_checks(
            &field_ty,
            &expr,
            !is_copy,
            &type_def.name,
            &field.name,
            types,
            counter,
            visited,
        ));
    }
    checks
}

#[allow(clippy::too_many_arguments)]
fn emit_value_unsigned_checks(
    ty: &TypeRef,
    expr: &str,
    is_ref: bool,
    owner_type: &str,
    field_path: &str,
    types: &[TypeDef],
    counter: &mut usize,
    visited: &mut std::collections::HashSet<String>,
) -> Vec<String> {
    let deref_expr = if is_ref { format!("*{expr}") } else { expr.to_string() };
    match ty {
        TypeRef::Primitive(prim) if is_unsigned_primitive(prim) => {
            let target = primitive_name(prim);
            vec![format!(
                "{target}::try_from({deref_expr}).map_err(|_| \"{owner_type}.{field_path} is outside the valid {target} range\".to_string())?;"
            )]
        }
        TypeRef::Optional(inner) => {
            let name = next_counter_name("value", counter);
            let inner_checks =
                emit_value_unsigned_checks(inner, &name, is_ref, owner_type, field_path, types, counter, visited);
            if inner_checks.is_empty() {
                return Vec::new();
            }
            let body = inner_checks.join(" ");
            if is_ref {
                vec![format!("if let Some({name}) = {expr}.as_ref() {{ {body} }}")]
            } else {
                vec![format!("if let Some({name}) = {expr} {{ {body} }}")]
            }
        }
        TypeRef::Vec(inner) => {
            let item_name = next_counter_name("item", counter);
            let item_checks =
                emit_value_unsigned_checks(inner, &item_name, true, owner_type, field_path, types, counter, visited);
            if item_checks.is_empty() {
                return Vec::new();
            }
            vec![format!(
                "for {item_name} in {expr}.iter() {{ {} }}",
                item_checks.join(" ")
            )]
        }
        TypeRef::Map(_, value) => {
            let item_name = next_counter_name("item", counter);
            let item_checks =
                emit_value_unsigned_checks(value, &item_name, true, owner_type, field_path, types, counter, visited);
            if item_checks.is_empty() {
                return Vec::new();
            }
            vec![format!(
                "for {item_name} in {expr}.values() {{ {} }}",
                item_checks.join(" ")
            )]
        }
        TypeRef::Named(name) => {
            if visited.contains(name) {
                return Vec::new();
            }
            let Some(nested) = types.iter().find(|candidate| candidate.name == *name) else {
                return Vec::new();
            };
            visited.insert(name.clone());
            let checks = collect_unsigned_checks(nested, expr, types, counter, visited);
            visited.remove(name);
            checks
        }
        _ => Vec::new(),
    }
}

fn next_counter_name(prefix: &str, counter: &mut usize) -> String {
    *counter += 1;
    if *counter == 1 {
        prefix.to_string()
    } else {
        format!("{prefix}_{}", *counter)
    }
}

fn is_unsigned_primitive(prim: &PrimitiveType) -> bool {
    matches!(
        prim,
        PrimitiveType::U8 | PrimitiveType::U16 | PrimitiveType::U32 | PrimitiveType::U64 | PrimitiveType::Usize
    )
}

/// A JSON-typed parameter arrives as a string. The call converts it with `from_str(..).ok()`
/// or `unwrap_or(Null)`, so invalid text would reach the core call as `None` or `null`. This
/// binding rejects the text first and names the parameter.
fn append_json_param_check(bindings: &mut Vec<String>, param: &ParamDef) {
    if !is_json_param(&param.ty) {
        return;
    }
    let name = &param.name;
    let check = format!(
        "serde_json::from_str::<serde_json::Value>(text).map_err(|e| format!(\"{name} is not valid JSON: {{e}}\"))?;"
    );
    if param.optional || matches!(param.ty, TypeRef::Optional(_)) {
        bindings.push(format!("    if let Some(text) = {name}.as_deref() {{ {check} }}"));
    } else {
        bindings.push(format!("    {{ let text = {name}.as_str(); {check} }}"));
    }
}

fn is_json_param(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Json => true,
        TypeRef::Optional(inner) => is_json_param(inner),
        _ => false,
    }
}

fn parameter_needs_checked_conversion(param: &ParamDef, types: &[TypeDef]) -> bool {
    if unsigned_primitive(&param.ty).is_some() || is_json_param(&param.ty) {
        return true;
    }
    let Some((type_name, _, _)) = dto_parameter_shape(&param.ty) else {
        return false;
    };
    let Some(type_def) = types.iter().find(|candidate| candidate.name == *type_name) else {
        return false;
    };
    let mut counter = 0usize;
    let mut visited = std::collections::HashSet::new();
    visited.insert(type_def.name.clone());
    !collect_unsigned_checks(type_def, "item", types, &mut counter, &mut visited).is_empty()
}

fn dto_parameter_shape(ty: &TypeRef) -> Option<(&str, bool, bool)> {
    match ty {
        TypeRef::Named(type_name) => Some((type_name, false, false)),
        TypeRef::Optional(inner) => dto_parameter_shape(inner).map(|(name, many, _)| (name, many, true)),
        TypeRef::Vec(inner) => {
            dto_parameter_shape(inner).and_then(|(name, _, optional)| (!optional).then_some((name, true, false)))
        }
        _ => None,
    }
}

fn unsigned_primitive(ty: &TypeRef) -> Option<&PrimitiveType> {
    match ty {
        TypeRef::Primitive(
            primitive @ (PrimitiveType::U8
            | PrimitiveType::U16
            | PrimitiveType::U32
            | PrimitiveType::U64
            | PrimitiveType::Usize),
        ) => Some(primitive),
        TypeRef::Optional(inner) => unsigned_primitive(inner),
        _ => None,
    }
}

fn resolve_core_type(
    type_name: &str,
    source_crate_name: &str,
    type_paths: &std::collections::HashMap<String, String>,
) -> String {
    match type_paths.get(type_name) {
        Some(path) => path.clone(),
        None => format!("{source_crate_name}::{type_name}"),
    }
}

/// Emit a From-based conversion for a single Named parameter going INTO the core fn.
///
/// Used when the mirror type has sanitized fields that make transmute unsound.
/// Relies on the generated `From<MirrorT> for CoreT` impl from `emit_from_mirror_to_core_struct`.
fn build_named_in_from(
    name: &str,
    _mirror_name: &str,
    core_ty: &str,
    is_ref: bool,
    is_mut: bool,
    optional: bool,
) -> String {
    if optional {
        return format!("{name}.map({core_ty}::from)");
    }
    if is_mut {
        return format!("&mut {core_ty}::from({name})");
    }
    if is_ref {
        return format!("&{core_ty}::from({name})");
    }
    format!("{core_ty}::from({name})")
}

/// Emit the transmute call for a single Named parameter going INTO the core fn.
fn build_named_in_transmute(
    name: &str,
    mirror_name: &str,
    core_ty: &str,
    is_ref: bool,
    is_mut: bool,
    optional: bool,
) -> String {
    if optional {
        return format!("{name}.map(|v| unsafe {{ std::mem::transmute::<{mirror_name}, {core_ty}>(v) }})");
    }
    if is_mut {
        // SAFETY: MirrorT and CoreT are guaranteed layout-compatible (same fields, repr(C) or
        return format!("unsafe {{ std::mem::transmute::<&mut {mirror_name}, &mut {core_ty}>(&mut {name}) }}");
    }
    if is_ref {
        return format!("unsafe {{ std::mem::transmute::<&{mirror_name}, &{core_ty}>(&{name}) }}");
    }
    format!("unsafe {{ std::mem::transmute::<{mirror_name}, {core_ty}>({name}) }}")
}

/// Describes how to transform the raw core-fn return value into the bridge return value.
///
/// Variants are chosen to keep generated Rust clean under clippy 1.95:
/// no `(|v| ...)(expr)` shapes (`clippy::redundant_closure_call`) and no
/// `.into_iter()` on `&[T]` (`clippy::into_iter_on_ref`).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum RetTransform {
    /// No mirror transform needed; the raw call value is used as-is (with optional
    /// `result_cast` suffix appended for primitive/string casts).
    None,
    /// Apply `.map(callable)` to the raw call value. Used for scalar `Named` returns
    /// and for `Result<Named, _>` (the `Ok` arm is mapped). The callable is a bare
    /// path like `MirrorName::from` so clippy::redundant_closure is also satisfied.
    Map(String),
    /// Append a suffix expression directly to the raw call value (e.g.
    /// `.into_iter().map(X::from).collect::<Vec<_>>()`). Used for `Vec<Named>` and
    /// `Option<Named>` returns so the emitted Rust never wraps a closure literal
    /// around the call site.
    Suffix(String),
    /// Unwrap core newtypes before converting their primitive/container representation.
    Newtype(TypeRef, String, bool),
}

/// Decide how to convert the core-fn return into the bridge return.
///
/// Mirror types may differ in layout from core types (e.g. `Cow<'static, str>` in
/// core vs `String` in mirror), so we rely on the generated `From<CoreT> for MirrorT`
/// impl rather than `mem::transmute`.
fn return_transform(
    ty: &TypeRef,
    _source_crate_name: &str,
    _type_paths: &std::collections::HashMap<String, String>,
    opaque_type_names: &std::collections::HashSet<String>,
    returns_ref: bool,
) -> RetTransform {
    match ty {
        TypeRef::Named(mirror_name) => {
            if opaque_type_names.contains(mirror_name.as_str()) {
                // (never `(closure)(expr)`), so clippy::redundant_closure_call is
                RetTransform::Map(format!("|inner| {mirror_name} {{ inner }}"))
            } else {
                // generated From impl. Emit the bare path so clippy::redundant_closure
                RetTransform::Map(format!("{mirror_name}::from"))
            }
        }
        TypeRef::Vec(inner) => {
            if let TypeRef::Named(mirror_name) = inner.as_ref() {
                if returns_ref {
                    if opaque_type_names.contains(mirror_name.as_str()) {
                        RetTransform::Suffix(
                            ".iter().map(|inner| ".to_string()
                                + mirror_name
                                + " { inner: inner.clone() }).collect::<Vec<_>>()",
                        )
                    } else {
                        RetTransform::Suffix(format!(
                            ".iter().map(|x| {mirror_name}::from(x.clone())).collect::<Vec<_>>()"
                        ))
                    }
                } else if opaque_type_names.contains(mirror_name.as_str()) {
                    RetTransform::Suffix(format!(
                        ".into_iter().map(|inner| {mirror_name} {{ inner }}).collect::<Vec<_>>()"
                    ))
                } else {
                    RetTransform::Suffix(format!(".into_iter().map({mirror_name}::from).collect::<Vec<_>>()"))
                }
            } else {
                RetTransform::None
            }
        }
        TypeRef::Optional(inner) => {
            if let TypeRef::Named(mirror_name) = inner.as_ref() {
                if opaque_type_names.contains(mirror_name.as_str()) {
                    RetTransform::Suffix(format!(".map(|inner| {mirror_name} {{ inner }})"))
                } else {
                    RetTransform::Suffix(format!(".map({mirror_name}::from)"))
                }
            } else {
                RetTransform::None
            }
        }
        _ => RetTransform::None,
    }
}

/// Build the body of a bridge fn whose return type was sanitized away.
///
/// ~keep A sanitized return means the core function's real return type could not be
/// mirrored into the frb crate, so the bridge has no way to call the core function and
/// convert its value. This used to emit a fabricated default (`String::new()`, `0`,
/// `None`, `Vec::new()`, `Default::default()`, wrapped in `Ok(..)` when fallible), which
/// produced a binding that compiles, never calls the core function, and hands every
/// caller a value indistinguishable from a genuine empty result — a Dart e2e fixture
/// asserting empty/null/false then passes while exercising nothing. Two facts make the
/// fabrication indefensible rather than a tolerated degradation: `validate_api_surface`
/// already reports a sanitized return as a `LossySanitizedSurface` **error**, and the
/// very loop that reaches here already drops functions with an unbridgeable *parameter*
/// (`opaque::has_unbridgeable_param`) instead of faking them, so the return side was the
/// odd one out. Fail the way the sibling emitters this function used to mirror now do
/// (`gen_magnus_unimplemented_body`, `php_stub_unsupported_return`): `compile_error!` in
/// the generated crate for an infallible function, and a real `Err` for a fallible one so
/// the crate still builds and the failure surfaces — catchably — at the call site that
/// needs it (alef task #83).
fn sanitized_return_body(ty: &TypeRef, fn_name: &str, has_error: bool, params: &[ParamDef]) -> String {
    let suppress = if params.is_empty() {
        String::new()
    } else {
        let names: Vec<&str> = params.iter().map(|p| p.name.as_str()).collect();
        if names.len() == 1 {
            format!("    let _ = {};\n", names[0])
        } else {
            format!("    let _ = ({});\n", names.join(", "))
        }
    };

    if has_error {
        let message = format!(
            "alef: the Dart binding for `{fn_name}` is unavailable because its return type was \
             sanitized away and cannot be mirrored into the flutter_rust_bridge crate; configure \
             `dart.exclude_functions`, or expose a return type alef can mirror"
        );
        return format!("{suppress}    Err({message:?}.to_string())\n");
    }

    match ty {
        // ~keep A unit return carries no value to fabricate, so an empty body is honest
        // rather than vacuous. The sanitizer never marks a `()` return lossy today; this
        // arm keeps the genuinely-void case working if it ever does, and matches the
        // `TypeRef::Unit` arm `gen_magnus_unimplemented_body` kept for the same reason.
        TypeRef::Unit => format!("{suppress}    ()\n"),
        _ => {
            let message = format!(
                "alef cannot generate the Dart flutter_rust_bridge binding for `{fn_name}`: its \
                 return type was sanitized away, so the bridge cannot call the core function. \
                 Configure `dart.exclude_functions`, or expose a return type alef can mirror"
            );
            format!("{suppress}    compile_error!({message:?})\n")
        }
    }
}

/// Build primitive/string result cast (suffix after the raw value).
/// Skips the cast if source and target types are identical (e.g., bool -> bool).
fn build_primitive_result_cast(ty: &TypeRef, returns_ref: bool) -> String {
    match ty {
        TypeRef::Primitive(prim) => {
            let source = primitive_name(prim);
            let target = frb_rust_type_inner(ty);
            if source == target {
                String::new()
            } else {
                format!(" as {target}")
            }
        }
        TypeRef::Path => ".display().to_string()".to_string(),
        TypeRef::String | TypeRef::Char => ".to_string()".to_string(),
        TypeRef::Optional(inner)
            if matches!(inner.as_ref(), TypeRef::String | TypeRef::Path | TypeRef::Char) && returns_ref =>
        {
            ".map(|v| v.to_string())".to_string()
        }
        TypeRef::Vec(inner) => {
            let iter_method = if returns_ref { "iter" } else { "into_iter" };
            match inner.as_ref() {
                TypeRef::Primitive(prim) => {
                    if !frb_widens_primitive(prim) {
                        String::new()
                    } else {
                        format!(
                            ".{iter_method}().map(|x| x as {}).collect::<Vec<_>>()",
                            frb_rust_type_inner(inner)
                        )
                    }
                }
                TypeRef::Path => {
                    format!(".{iter_method}().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>()")
                }
                TypeRef::String | TypeRef::Char => {
                    format!(".{iter_method}().map(|s| s.to_string()).collect::<Vec<_>>()")
                }
                TypeRef::Vec(inner2) => {
                    if let TypeRef::Primitive(prim) = inner2.as_ref() {
                        let target = primitive_name(prim);
                        let frb_target = frb_rust_type_inner(inner2);
                        if target != frb_target.as_str() {
                            format!(
                                ".{iter_method}().map(|row| row.into_iter().map(|x| x as {frb_target}).collect::<Vec<_>>()).collect::<Vec<_>>()"
                            )
                        } else {
                            String::new()
                        }
                    } else {
                        String::new()
                    }
                }
                _ => String::new(),
            }
        }
        TypeRef::Optional(inner) => match inner.as_ref() {
            TypeRef::String | TypeRef::Path | TypeRef::Char => ".map(|s| s.to_string())".to_string(),
            _ => String::new(),
        },
        _ => String::new(),
    }
}

/// Build the function body string.
///
/// `ret_transform` describes how to convert the raw call value into the bridge
/// return value. When `ret_transform == RetTransform::None`, `result_cast` is used
/// as a plain suffix (for primitives / String).
///
/// The `RetTransform::Suffix(_)` and `RetTransform::Map(_)` branches both produce
/// expressions of the form `<call><suffix>` or `<call>.map(<callable>)` — never
/// `(<closure>)(<call>)` — so the emitted Rust stays clean under clippy 1.95's
/// `redundant_closure_call` lint.
fn build_body(
    call: &str,
    result_cast: &str,
    ret_transform: &RetTransform,
    has_error: bool,
    is_async: bool,
    is_unit_return: bool,
    error_mapper: &str,
) -> String {
    let call = if is_async {
        format!("{call}.await")
    } else {
        call.to_string()
    };
    let (success_map, result_expr) = match ret_transform {
        RetTransform::Map(callable) => (callable.clone(), call_callable(callable, &call)),
        RetTransform::Suffix(suffix) => (format!("|v| v{suffix}"), format!("{call}{suffix}")),
        RetTransform::None => (format!("|v| v{result_cast}"), format!("{call}{result_cast}")),
        RetTransform::Newtype(ty, wrapper, borrowed) => (
            format!("|v| {}", newtypes::result("v", ty, wrapper, *borrowed)),
            newtypes::result(&call, ty, wrapper, *borrowed),
        ),
    };
    crate::backends::dart::template_env::render(
        "rust_bridge_result_body.jinja",
        crate::alef_context! {
            call => call, success_map => success_map, error_mapper => error_mapper,
            result_expr => result_expr, has_error => has_error, is_unit_return => is_unit_return,
        },
    )
}

/// Apply a callable string to a bound identifier without producing a
/// `(closure)(ident)` shape that would trigger `clippy::redundant_closure_call`.
///
/// Recognizes the two shapes `return_transform` emits for `RetTransform::Map`:
/// a bare path (`MirrorName::from`) → `MirrorName::from(v)`, and an opaque-wrap
/// closure (`|inner| MirrorName { inner }`) → `MirrorName { inner: v }`.
fn call_callable(callable: &str, ident: &str) -> String {
    if let Some(rest) = callable.strip_prefix("|inner| ") {
        // direct struct literal so clippy::redundant_closure_call does not fire.
        if let Some(name) = rest.strip_suffix(" { inner }") {
            return format!("{name} {{ inner: {ident} }}");
        }
    }
    format!("{callable}({ident})")
}

#[cfg(test)]
mod primitive_cast_tests;
#[cfg(test)]
mod tests;
