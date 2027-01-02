use super::args::{element_conversion, handle_type, json_arg, opaque_argument, string_slice_argument};
use super::default_deserialization::{render_fallible_deser_line, render_term_deser_line, vec_deser_lines};
use super::shared::{hoist_opaque_argument_locks, render_async_body, render_preamble, resolve_core_type_path};
use crate::backends::rustler::gen_bindings::types::gen_rustler_wrap_return;
use crate::backends::rustler::template_env;
use crate::backends::rustler::type_map::RustlerMapper;
use crate::codegen::doc_emission;
use crate::codegen::generators::binding_helpers::map_argument;
use crate::codegen::generators::core_bytes_from_owned;
use crate::codegen::shared;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{CoreWrapper, FunctionDef, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

/// Generate a Rustler NIF async free function (sync wrapper scheduled on DirtyCpu).
pub(in crate::backends::rustler::gen_bindings) fn gen_nif_async_function(
    func: &FunctionDef,
    mapper: &RustlerMapper,
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_import: &str,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> String {
    let nif_fn_name = if func.name.ends_with("_async") {
        func.name.clone()
    } else {
        format!("{}_async", func.name)
    };

    let params_str = func
        .params
        .iter()
        .map(|p| {
            if let TypeRef::Named(n) = &p.ty {
                if opaque_types.contains(n) {
                    return format!("{}: {}", p.name, handle_type(p, n));
                }
                if default_types.contains(n) {
                    return if term_decoded_types.contains(n) {
                        format!("{}: rustler::Term", p.name)
                    } else {
                        format!("{}: Option<String>", p.name)
                    };
                }
                if p.optional {
                    return format!("{}: Option<{}>", p.name, n);
                }
            }
            if let TypeRef::Vec(inner) = &p.ty
                && let TypeRef::Named(inner_name) = inner.as_ref()
                && !opaque_types.contains(inner_name.as_str())
            {
                return if term_decoded_types.contains(inner_name) {
                    format!("{}: rustler::Term", p.name)
                } else {
                    format!("{}: Option<String>", p.name)
                };
            }
            if matches!(&p.ty, TypeRef::Bytes) {
                return if p.optional {
                    format!("{}: Option<rustler::Binary>", p.name)
                } else {
                    format!("{}: rustler::Binary", p.name)
                };
            }
            let mapped = mapper.map_type(&p.ty);
            if p.optional {
                format!("{}: Option<{mapped}>", p.name)
            } else {
                format!("{}: {mapped}", p.name)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let return_type =
        crate::backends::rustler::gen_bindings::helpers::map_return_type(&func.return_type, mapper, opaque_types);
    let return_annotation = mapper.wrap_nif_return(&return_type, true);

    let has_default_params = func
        .params
        .iter()
        .any(|p| matches!(&p.ty, TypeRef::Named(n) if default_types.contains(n)));

    let has_batch_vec_params = func.params.iter().any(|p| {
        if let TypeRef::Vec(inner) = &p.ty
            && let TypeRef::Named(inner_name) = inner.as_ref()
        {
            return !opaque_types.contains(inner_name.as_str());
        }
        false
    });

    let can_delegate = shared::can_auto_delegate_function(func, opaque_types)
        || crate::backends::rustler::gen_bindings::public_api_args::function_delegates_by_borrow(func, opaque_types)
        || has_default_params
        || has_batch_vec_params;

    let mut guard_held_across_await = false;
    let body = if can_delegate {
        let mut deser_lines: Vec<String> = Vec::new();
        for p in &func.params {
            if matches!(&p.ty, TypeRef::Bytes) {
                deser_lines.push(
                    template_env::render(
                        "bytes_to_vec.rs.jinja",
                        crate::alef_context! { name => &p.name, optional => p.optional },
                    )
                    .trim_end()
                    .to_string(),
                );
            }
        }
        let call_args: Vec<String> = func
            .params
            .iter()
            .map(|p| {
                let argument = (|| {
                    if p.newtype_wrapper.is_some()
                        && let Some(argument) =
                            crate::codegen::generators::binding_helpers::apply_param_newtype_argument(&p.name, p, false)
                    {
                        return argument;
                    }
                    if let TypeRef::Named(n) = &p.ty
                        && default_types.contains(n)
                    {
                        let core_ty = resolve_core_type_path(n, types_by_name, core_import);
                        if term_decoded_types.contains(n) {
                            deser_lines.push(render_term_deser_line(&p.name, n, &core_ty, &nif_fn_name));
                        } else {
                            deser_lines.push(render_fallible_deser_line(
                                &p.name,
                                &format!("{}_core", p.name),
                                &core_ty,
                                true,
                                &nif_fn_name,
                            ));
                        }
                        if p.optional && p.is_ref {
                            return format!("{}_core.as_ref()", p.name);
                        } else if p.optional {
                            return format!("{}_core", p.name);
                        } else if p.is_ref && p.is_mut {
                            let mut_name = format!("{}_mut", p.name);
                            deser_lines.push(format!("let mut {mut_name} = {}_core.unwrap_or_default();", p.name));
                            return format!("&mut {mut_name}");
                        } else if p.is_ref {
                            return format!("{}_core.as_ref().unwrap_or(&Default::default())", p.name);
                        } else {
                            return format!("{}_core.unwrap_or_default()", p.name);
                        }
                    }
                    if let TypeRef::Vec(inner) = &p.ty
                        && let TypeRef::Named(inner_name) = inner.as_ref()
                        && !opaque_types.contains(inner_name.as_str())
                    {
                        deser_lines.extend(vec_deser_lines(
                            p,
                            inner_name,
                            term_decoded_types.contains(inner_name),
                            core_import,
                            &nif_fn_name,
                            types_by_name,
                        ));
                        return if p.optional && p.is_ref {
                            format!("{}_core.as_deref()", p.name)
                        } else if p.is_ref && p.is_mut {
                            format!("&mut {}_core", p.name)
                        } else if p.is_ref {
                            format!("&{}_core", p.name)
                        } else {
                            format!("{}_core", p.name)
                        };
                    }
                    if let Some(argument) = map_argument(p, &p.name, true) {
                        return argument;
                    }
                    if let Some(argument) = element_conversion(p) {
                        return argument;
                    }
                    if let Some(argument) = string_slice_argument(p) {
                        return argument;
                    }
                    match &p.ty {
                        TypeRef::Named(name) if opaque_types.contains(name.as_str()) => opaque_argument(p),
                        TypeRef::Named(_) => {
                            if p.optional {
                                if p.is_ref {
                                    format!("{}.clone().map(Into::into).as_ref()", p.name)
                                } else {
                                    format!("{}.map(Into::into)", p.name)
                                }
                            } else if p.is_ref {
                                format!("&{}.clone().into()", p.name)
                            } else {
                                format!("{}.into()", p.name)
                            }
                        }
                        TypeRef::String | TypeRef::Char if p.optional && p.is_ref => {
                            format!("{}.as_deref()", p.name)
                        }
                        TypeRef::String | TypeRef::Char if p.optional => p.name.to_string(),
                        TypeRef::String | TypeRef::Char if p.is_ref => {
                            format!("&{}", p.name)
                        }
                        TypeRef::String | TypeRef::Char => p.name.clone(),
                        TypeRef::Path => {
                            if p.is_ref {
                                format!("&std::path::PathBuf::from({})", p.name)
                            } else {
                                format!("std::path::PathBuf::from({})", p.name)
                            }
                        }
                        TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => {
                            core_bytes_from_owned(&p.name, p.optional, p.is_ref)
                        }
                        TypeRef::Bytes => {
                            if p.is_ref {
                                format!("&{}", p.name)
                            } else {
                                p.name.clone()
                            }
                        }
                        TypeRef::Json => {
                            if p.optional {
                                deser_lines.push(render_fallible_deser_line(
                                    &p.name,
                                    &format!("{}_json", p.name),
                                    "serde_json::Value",
                                    true,
                                    &nif_fn_name,
                                ));
                            } else {
                                deser_lines.push(render_fallible_deser_line(
                                    &p.name,
                                    &format!("{}_json", p.name),
                                    "serde_json::Value",
                                    false,
                                    &nif_fn_name,
                                ));
                            }
                            json_arg(p)
                        }
                        TypeRef::Duration => format!("std::time::Duration::from_millis({})", p.name),
                        TypeRef::Vec(inner) => {
                            if let TypeRef::Named(elem_name) = inner.as_ref() {
                                if !opaque_types.contains(elem_name.as_str()) {
                                    if p.is_ref && p.is_mut {
                                        let mut_name = format!("{}_mut", p.name);
                                        deser_lines.push(format!(
                                            "let mut {mut_name} = {}.iter().map(|e| e.into()).collect::<Vec<_>>();",
                                            p.name
                                        ));
                                        format!("&mut {mut_name}")
                                    } else if p.is_ref {
                                        format!("&{}.iter().map(|e| e.into()).collect::<Vec<_>>()", p.name)
                                    } else {
                                        format!("{}.into_iter().map(Into::into).collect()", p.name)
                                    }
                                } else if p.is_ref && p.is_mut {
                                    let mut_name = format!("{}_mut", p.name);
                                    deser_lines.push(format!("let mut {mut_name} = {};", p.name));
                                    format!("&mut {mut_name}")
                                } else if p.is_ref {
                                    format!("&{}", p.name)
                                } else {
                                    p.name.to_string()
                                }
                            } else if p.is_ref && p.is_mut {
                                let mut_name = format!("{}_mut", p.name);
                                deser_lines.push(format!("let mut {mut_name} = {};", p.name));
                                format!("&mut {mut_name}")
                            } else if p.is_ref {
                                format!("&{}", p.name)
                            } else {
                                p.name.to_string()
                            }
                        }
                        _ => p.name.clone(),
                    }
                })();
                crate::codegen::borrow_shapes::rewrap(p, opaque_types, argument)
            })
            .collect();

        let mut preamble = render_preamble(&deser_lines);

        let core_fn_path = {
            let path = func.rust_path.replace('-', "_");
            if path.starts_with(core_import) {
                path
            } else {
                format!("{core_import}::{}", func.name)
            }
        };
        let mut core_call = format!("{core_fn_path}({})", call_args.join(", "));
        guard_held_across_await =
            hoist_opaque_argument_locks(&func.params, opaque_types, types_by_name, &mut preamble, &mut core_call);
        let result_wrap = gen_rustler_wrap_return(
            &crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap(
                "result",
                &func.return_newtype_wrapper,
            ),
            &func.return_type,
            "",
            opaque_types,
            func.returns_ref,
            func.returns_cow,
        );
        if func.error_type.is_some() {
            render_async_body("async_result_body.rs.jinja", &preamble, &core_call, &result_wrap)
        } else {
            render_async_body("async_infallible_body.rs.jinja", &preamble, &core_call, &result_wrap)
        }
    } else {
        crate::backends::rustler::gen_bindings::helpers::gen_rustler_unimplemented_body(
            &func.return_type,
            &nif_fn_name,
            true,
        )
    };
    let function_template = if guard_held_across_await {
        "dirty_cpu_nif_function_allow_lock.rs.jinja"
    } else {
        "dirty_cpu_nif_function.rs.jinja"
    };
    let mut out = String::new();
    doc_emission::emit_rustdoc(&mut out, &func.doc, "");
    out.push_str(&template_env::render(
        function_template,
        crate::alef_context! {
            func_name => &nif_fn_name,
            params_str => &params_str,
            ret => &return_annotation,
            body => &body,
        },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::ParamDef;

    #[test]
    fn async_string_slice_arguments_match_the_core_element_ownership() {
        let collect = "iter().map(String::as_str).collect::<Vec<_>>()";
        for (optional, inner_is_ref, expected) in [
            (false, true, format!("sample::run(&texts.{collect}, ")),
            (true, false, "sample::run(texts.as_deref(), ".to_string()),
        ] {
            let texts = ParamDef {
                name: "texts".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::String)),
                is_ref: true,
                optional,
                vec_inner_is_ref: inner_is_ref,
                ..ParamDef::default()
            };
            // A default-config parameter is what makes an async function with a slice delegate.
            let config = ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("Options".to_string()),
                ..ParamDef::default()
            };
            let func = FunctionDef {
                name: "run".to_string(),
                rust_path: "sample::run".to_string(),
                is_async: true,
                params: vec![texts, config],
                return_type: TypeRef::Unit,
                ..FunctionDef::default()
            };
            let rendered = gen_nif_async_function(
                &func,
                &RustlerMapper,
                &AHashSet::new(),
                &AHashSet::from_iter(["Options".to_string()]),
                &AHashSet::new(),
                "sample",
                &AHashMap::new(),
            );
            assert!(rendered.contains(&expected), "{rendered}");
        }
    }
}
