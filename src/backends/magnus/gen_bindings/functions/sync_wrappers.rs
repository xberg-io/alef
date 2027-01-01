use super::scan_args_defaults::{
    gen_scan_args_prologue_with_defaults, last_param_is_default_struct, needs_variadic_arity,
};
use super::serde_bindings::{magnus_serde_let_bindings, magnus_serde_recoverable, params_need_fallible_deser};
use crate::backends::magnus::type_map::MagnusMapper;
use crate::codegen::generators;
use crate::codegen::shared::function_params;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{ApiSurface, FunctionDef, TypeRef};
use ahash::AHashSet;

/// Generate a free function binding.
pub(in crate::backends::magnus::gen_bindings) fn gen_function(
    func: &FunctionDef,
    mapper: &MagnusMapper,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    core_import: &str,
    api: &ApiSurface,
) -> String {
    let type_paths = crate::codegen::generators::type_paths::build_type_path_lookup(api);
    let is_default_config_func = last_param_is_default_struct(func, api);
    let variadic = needs_variadic_arity(&func.params) || is_default_config_func;

    let params = if variadic {
        "args: &[magnus::Value]".to_string()
    } else {
        function_params(&func.params, &|ty| {
            if let TypeRef::Named(name) = ty
                && !opaque_types.contains(name.as_str())
            {
                return "magnus::Value".to_string();
            }
            crate::backends::magnus::type_map::param_type(ty)
        })
    };
    let return_type = crate::backends::magnus::type_map::exposed_type(&func.return_type);
    let force_result_for_deser = !variadic
        && func.error_type.is_none()
        && !func.is_async
        && params_need_fallible_deser(&func.params, opaque_types);
    let busy_types = crate::backends::magnus::gen_bindings::classes::busy_types(api, mutex_types);
    let refuses_busy = func.params.iter().any(|p| {
        let ty = match &p.ty {
            TypeRef::Optional(inner) => inner.as_ref(),
            ty => ty,
        };
        p.is_ref && matches!(ty, TypeRef::Named(name) if busy_types.contains(name))
    });
    // Refusing a busy argument is a `?`, so the wrapper returns a `Result`.
    let force_result_for_deser =
        force_result_for_deser || (refuses_busy && func.error_type.is_none() && !func.is_async && !variadic);
    let require = crate::backends::magnus::gen_bindings::required_params::require_promoted(
        &func.params,
        |p| matches!(&p.ty, TypeRef::Named(name) if !opaque_types.contains(name.as_str())),
    );
    let force_result_for_deser =
        force_result_for_deser || (!require.is_empty() && func.error_type.is_none() && !func.is_async);
    let has_error = func.error_type.is_some() || func.is_async || variadic || force_result_for_deser;
    let return_annotation = mapper.wrap_return(&return_type, has_error);

    let can_delegate = crate::codegen::shared::can_auto_delegate_function(func, opaque_types);
    let serde_recoverable = !can_delegate && magnus_serde_recoverable(func, opaque_types, has_error);

    let needs_vec_named_let_binding = func.params.iter().any(|p| match &p.ty {
        TypeRef::Vec(inner) => matches!(inner.as_ref(), TypeRef::Named(name) if !opaque_types.contains(name.as_str())),
        _ => false,
    });

    let mut deser_lines = Vec::new();
    if serde_recoverable || needs_vec_named_let_binding {
        deser_lines.extend(magnus_serde_let_bindings(
            &func.params,
            opaque_types,
            core_import,
            mapper,
            is_default_config_func,
            &type_paths,
        ));
    } else {
        for (idx, p) in func.params.iter().enumerate() {
            let promoted = crate::codegen::shared::is_promoted_optional(&func.params, idx);
            if let TypeRef::Named(name) = &p.ty {
                if !opaque_types.contains(name.as_str()) {
                    let binding_ty = &p.name;
                    if p.optional {
                        deser_lines.push(crate::backends::magnus::template_env::render(
                            "function_named_binding.rs.jinja",
                            crate::alef_context! {
                                mode => "optional",
                                binding_name => binding_ty,
                                core_path => crate::codegen::generators::type_paths::resolve_type_path(name, core_import, &type_paths),
                                type_name => name,
                                is_mut => p.is_mut,
                                is_ref => p.is_ref,
                            },
                        ));
                    } else if promoted || (idx == func.params.len() - 1 && is_default_config_func) {
                        deser_lines.push(crate::backends::magnus::template_env::render(
                            "function_named_binding.rs.jinja",
                            crate::alef_context! {
                                mode => "default",
                                binding_name => binding_ty,
                                core_path => crate::codegen::generators::type_paths::resolve_type_path(name, core_import, &type_paths),
                                type_name => name,
                                is_mut => p.is_mut,
                                is_ref => p.is_ref,
                            },
                        ));
                    } else {
                        deser_lines.push(crate::backends::magnus::template_env::render(
                            "function_named_binding.rs.jinja",
                            crate::alef_context! {
                                mode => "required",
                                binding_name => binding_ty,
                                core_path => crate::codegen::generators::type_paths::resolve_type_path(name, core_import, &type_paths),
                                type_name => name,
                                is_mut => p.is_mut,
                                is_ref => p.is_ref,
                            },
                        ));
                    }
                }
            } else if let TypeRef::Vec(inner) = &p.ty
                && let TypeRef::Named(name) = inner.as_ref()
                && !opaque_types.contains(name.as_str())
            {
                let core_inner_ty =
                    crate::codegen::generators::type_paths::resolve_type_path(name, core_import, &type_paths);
                let vec_ty = format!("Vec<{core_inner_ty}>");
                deser_lines.push(crate::backends::magnus::template_env::render(
                    "function_named_vec_binding.rs.jinja",
                    crate::alef_context! {
                        name => &p.name,
                        vec_ty => &vec_ty,
                        optional => p.optional,
                    },
                ));
            } else if let Some(binding) =
                crate::backends::magnus::type_map::bytes_param_binding(&p.name, &p.ty, p.optional)
            {
                deser_lines.push(binding);
            }
        }
    }

    let scan_args_prologue = if variadic {
        format!(
            "{}\n    ",
            gen_scan_args_prologue_with_defaults(&func.params, mapper, opaque_types, is_default_config_func)
        )
    } else {
        String::new()
    };

    if (can_delegate || serde_recoverable || needs_vec_named_let_binding) && !require.is_empty() {
        deser_lines.insert(0, require.trim_end().to_string());
    }

    let deser_preamble = if deser_lines.is_empty() {
        String::new()
    } else {
        format!("{}\n    ", deser_lines.join("\n    "))
    };

    let body = if can_delegate || serde_recoverable || needs_vec_named_let_binding {
        let call_args = if serde_recoverable || needs_vec_named_let_binding {
            generators::gen_call_args_with_let_bindings_json_str_no_promote(&func.params, opaque_types)
        } else {
            generators::gen_call_args_no_promote(&func.params, opaque_types)
        };
        let core_fn_path = {
            let path = func.rust_path.replace('-', "_");
            if path.starts_with(core_import) {
                path
            } else {
                format!("{core_import}::{}", func.name)
            }
        };
        let plain_call = format!("{core_fn_path}({call_args})");
        // An async call records its locks and locks inside its future.
        let mut refusable_future = false;
        let core_call = if func.is_async {
            let locked = crate::codegen::handle_locks::held_await(&plain_call, &func.params, mutex_types, None);
            refusable_future = locked.is_some();
            locked.map_or(plain_call, |locked| format!("async move {{ {locked} }}"))
        } else {
            crate::codegen::handle_locks::locked_call_refusing(
                plain_call,
                &func.params,
                mutex_types,
                None,
                Some((crate::codegen::handle_locks::Busy::Ruby, &busy_types)),
            )
        };
        // Every argument has been converted to owned Rust data, so the core call never touches a
        // Ruby value and can release the GVL (the async wrapper already does). A borrowed return
        // cannot escape the closure and keeps the GVL. Zero-arg calls keep a closure so non-Rust
        // ABIs (such as `extern "C" fn`) still compile, with `#[allow(clippy::redundant_closure)]`
        // emitted on the wrapper function below. ~keep
        // A refused lock ends the closure with `None`, so it raises with the GVL held again.
        let core_call = if func.is_async {
            core_call
        } else if func.returns_ref || func.returns_cow {
            crate::codegen::handle_locks::raise_busy_ruby(&core_call)
        } else if refuses_busy {
            format!("alef_magnus_run_without_gvl(move || Some({core_call})).ok_or_else(alef_magnus_busy)?")
        } else {
            format!("alef_magnus_run_without_gvl(move || {core_call})")
        };
        if func.is_async {
            let wrap = super::super::method_result_wrap::function_bytes_result(func, "result").unwrap_or_else(|| {
                generators::wrap_return_with_mutex_mapped(
                    &generators::binding_helpers::apply_return_newtype_unwrap("result", &func.return_newtype_wrapper),
                    &func.return_type,
                    "",
                    opaque_types,
                    mutex_types,
                    false,
                    func.returns_ref,
                    false,
                    mapper,
                )
            });
            if func.error_type.is_some() {
                crate::backends::magnus::template_env::render(
                    "function_async_body.rs.jinja",
                    crate::alef_context! {
                        core_call => &core_call,
                        wrap => &wrap,
                        has_error => true,
                        refusable => refusable_future,
                    },
                )
            } else {
                crate::backends::magnus::template_env::render(
                    "function_async_body.rs.jinja",
                    crate::alef_context! {
                        core_call => &core_call,
                        wrap => &wrap,
                        has_error => false,
                        refusable => refusable_future,
                    },
                )
            }
        } else if func.error_type.is_some() {
            let wrap = super::super::method_result_wrap::function_bytes_result(func, "result").unwrap_or_else(|| {
                generators::wrap_return_with_mutex_mapped(
                    &generators::binding_helpers::apply_return_newtype_unwrap("result", &func.return_newtype_wrapper),
                    &func.return_type,
                    "",
                    opaque_types,
                    mutex_types,
                    false,
                    func.returns_ref,
                    false,
                    mapper,
                )
            });
            crate::backends::magnus::template_env::render(
                "function_result_body.rs.jinja",
                crate::alef_context! {
                    core_call => &core_call,
                    wrap => &wrap,
                },
            )
        } else if variadic || force_result_for_deser {
            let inner = super::super::method_result_wrap::function_bytes_result(func, &format!("({core_call})"))
                .unwrap_or_else(|| {
                    generators::wrap_return_with_mutex_mapped(
                        &generators::binding_helpers::apply_return_newtype_unwrap(
                            &core_call,
                            &func.return_newtype_wrapper,
                        ),
                        &func.return_type,
                        "",
                        opaque_types,
                        mutex_types,
                        false,
                        func.returns_ref,
                        false,
                        mapper,
                    )
                });
            crate::backends::magnus::template_env::render(
                "function_variadic_ok_body.rs.jinja",
                crate::alef_context! {
                    inner => &inner,
                },
            )
        } else {
            super::super::method_result_wrap::function_bytes_result(func, &format!("({core_call})")).unwrap_or_else(
                || {
                    generators::wrap_return_with_mutex_mapped(
                        &generators::binding_helpers::apply_return_newtype_unwrap(
                            &core_call,
                            &func.return_newtype_wrapper,
                        ),
                        &func.return_type,
                        "",
                        opaque_types,
                        mutex_types,
                        false,
                        func.returns_ref,
                        false,
                        mapper,
                    )
                },
            )
        }
    } else {
        gen_magnus_unimplemented_body(&func.return_type, &func.name, has_error)
    };
    // Add #[allow(unused_variables)] to functions with unimplemented bodies to suppress warnings for unused params,
    // and #[allow(clippy::redundant_closure)] on zero-arg detached wrappers so `move || core::fn()` stays clean
    // under `-D warnings` without breaking `extern "C" fn` items or emitting braced return blocks.
    let allow_attr = if !can_delegate && !serde_recoverable {
        "#[allow(unused_variables)]\n"
    } else if func.params.is_empty() && !func.is_async && !func.returns_ref && !func.returns_cow {
        "#[allow(clippy::redundant_closure)]\n"
    } else {
        ""
    };
    crate::backends::magnus::template_env::render(
        "function_wrapper.rs.jinja",
        crate::alef_context! {
            allow_attr => allow_attr,
            name => &func.name,
            params => &params,
            return_annotation => &return_annotation,
            scan_args_prologue => &scan_args_prologue,
            deser_preamble => &deser_preamble,
            body => &body,
        },
    )
}

/// Generate a type-appropriate unsupported body for Magnus.
pub(in crate::backends::magnus::gen_bindings) fn gen_magnus_unimplemented_body(
    return_type: &crate::core::ir::TypeRef,
    fn_name: &str,
    has_error: bool,
) -> String {
    use crate::core::ir::TypeRef;
    let err_msg = format!("Not implemented: {fn_name}");
    if has_error {
        crate::backends::magnus::template_env::render(
            "function_unimplemented_error.rs.jinja",
            crate::alef_context! {
                message => &err_msg,
            },
        )
    } else {
        match return_type {
            TypeRef::Unit => "()".to_string(),
            _ => crate::backends::magnus::template_env::render(
                "function_unimplemented_panic.rs.jinja",
                crate::alef_context! {
                    name => fn_name,
                },
            ),
        }
    }
}

#[cfg(test)]
mod gen_magnus_unimplemented_body_tests {
    use super::gen_magnus_unimplemented_body;
    use crate::core::ir::TypeRef;

    #[test]
    fn gen_magnus_unimplemented_body_string_return_fails_loudly() {
        let body = gen_magnus_unimplemented_body(&TypeRef::String, "process", false);
        assert!(body.contains("compile_error!"), "expected compile_error!, got: {body}");
        assert!(
            !body.contains("[unimplemented:"),
            "fabricated string literal leaked through: {body}"
        );
    }

    #[test]
    fn gen_magnus_unimplemented_body_unit_return_stays_void() {
        let body = gen_magnus_unimplemented_body(&TypeRef::Unit, "process", false);
        assert_eq!(body, "()");
    }

    #[test]
    fn gen_magnus_unimplemented_body_with_error_type_raises_runtime_error() {
        let body = gen_magnus_unimplemented_body(&TypeRef::String, "process", true);
        assert!(
            !body.contains("compile_error!"),
            "error branch must not emit compile_error!: {body}"
        );
        assert!(
            body.contains("exception_runtime_error"),
            "expected runtime error raise, got: {body}"
        );
    }

    #[test]
    fn named_param_let_binding_uses_real_module_path_for_non_root_type() {
        use super::gen_function;
        use crate::backends::magnus::type_map::MagnusMapper;
        use crate::core::ir::{ApiSurface, FunctionDef, ParamDef, TypeDef, TypeRef};
        let param = ParamDef {
            name: "annotation".to_string(),
            ty: TypeRef::Named("Input".to_string()),
            optional: true,
            ..ParamDef::default()
        };
        let func = FunctionDef {
            name: "append".to_string(),
            rust_path: "test_lib::deep::write::append".to_string(),
            params: vec![param],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let api = ApiSurface {
            docs_only: Default::default(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![TypeDef {
                name: "Input".to_string(),
                rust_path: "test_lib::deep::write::Input".to_string(),
                ..TypeDef::default()
            }],
            functions: vec![],
            enums: vec![],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
            unresolved_modules: Vec::new(),
        };
        let code = gen_function(
            &func,
            &MagnusMapper,
            &Default::default(),
            &Default::default(),
            "test_lib",
            &api,
        );
        assert!(
            code.contains("Option<test_lib::deep::write::Input>"),
            "let-binding must use the real module path, got: {code}"
        );
        assert!(
            !code.contains("Option<test_lib::Input>"),
            "crate-root fallback must not be emitted for a non-root type, got: {code}"
        );
    }
}
