use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, TypeRef};

fn signature_params(
    func: &crate::core::ir::FunctionDef,
    options_param_idx: usize,
    ir_param_optional: bool,
    mapper: &dyn crate::codegen::type_mapper::TypeMapper,
    input_context: &crate::backends::napi::gen_bindings::containers::ContainerContext,
    opaque_types: &ahash::AHashSet<String>,
) -> String {
    let mut sig_parts = vec![];
    for (i, p) in func.params.iter().enumerate() {
        let ty = mapper.map_type(&input_context.binding_type_ref(&p.ty));
        // NAPI hands out a class instance by reference only.
        if matches!(&p.ty, TypeRef::Named(name) if opaque_types.contains(name.as_str())) {
            let ty = if p.optional {
                format!("Option<&{ty}>")
            } else {
                format!("&{ty}")
            };
            sig_parts.push(format!("{}: {ty}", p.name));
        } else if i == options_param_idx && !ir_param_optional {
            sig_parts.push(format!("{}: Option<{ty}>", p.name));
        } else {
            sig_parts.push(format!("{}: {ty}", p.name));
        }
    }
    sig_parts.join(", ")
}

fn core_call_args(
    func: &crate::core::ir::FunctionDef,
    options_param_idx: usize,
    opaque_types: &ahash::AHashSet<String>,
) -> String {
    func.params
        .iter()
        .enumerate()
        .map(|(idx, p)| {
            if idx == options_param_idx {
                format!("{}_core", func.params[options_param_idx].name)
            } else {
                match &p.ty {
                    TypeRef::Named(n) if opaque_types.contains(n.as_str()) => {
                        if p.optional {
                            crate::codegen::generators::binding_helpers::opaque_optional_arg(&p.name, p)
                        } else {
                            format!("&{}.inner", p.name)
                        }
                    }
                    TypeRef::Named(_) => format!("{}.into()", p.name),
                    TypeRef::Optional(inner) => {
                        if let TypeRef::Named(n) = inner.as_ref() {
                            if opaque_types.contains(n.as_str()) {
                                crate::codegen::generators::binding_helpers::opaque_optional_arg(&p.name, p)
                            } else {
                                format!("{}.map(Into::into)", p.name)
                            }
                        } else {
                            p.name.clone()
                        }
                    }
                    TypeRef::String | TypeRef::Char => {
                        if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.clone()
                        }
                    }
                    _ => p.name.clone(),
                }
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn return_wrap_expr(
    return_type: &TypeRef,
    opaque_types: &ahash::AHashSet<String>,
    mapper: &dyn crate::codegen::type_mapper::TypeMapper,
) -> String {
    match return_type {
        TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
            format!("{} {{ inner: std::sync::Arc::new(val) }}", mapper.named(name))
        }
        TypeRef::Named(_) => "val.into()".to_string(),
        TypeRef::String | TypeRef::Bytes => "val.into()".to_string(),
        _ => "val".to_string(),
    }
}

fn resolve_options_type<'a>(bridge_cfg: &'a TraitBridgeConfig, options_param_ty: &'a TypeRef) -> &'a str {
    bridge_cfg
        .options_type
        .as_deref()
        .unwrap_or_else(|| match options_param_ty {
            TypeRef::Named(name) => name.as_str(),
            TypeRef::Optional(inner) => match inner.as_ref() {
                TypeRef::Named(name) => name.as_str(),
                _ => "Options",
            },
            _ => "Options",
        })
}

fn wrap_bridge_function(func: &crate::core::ir::FunctionDef, params_str: &str, ret: &str, body: &str) -> String {
    let mut out = String::with_capacity(1024);
    if func.error_type.is_some() {
        out.push_str("#[allow(clippy::missing_errors_doc)]\n");
    }
    out.push_str("#[napi]\n");
    let func_name = &func.name;
    out.push_str(&crate::backends::napi::template_env::render(
        "trait_bridge_fn_wrapper.jinja",
        crate::alef_context! {
            func_name => func_name,
            params_str => params_str,
            return_type => ret,
            body => body,
        },
    ));

    out
}

fn core_function_path(func: &crate::core::ir::FunctionDef, core_import: &str) -> String {
    let path = func.rust_path.replace('-', "_");
    if path.starts_with(core_import) {
        path
    } else {
        format!("{core_import}::{}", func.name)
    }
}

#[allow(clippy::too_many_arguments)]
pub fn gen_options_field_bridge_function(
    api: &ApiSurface,
    func: &crate::core::ir::FunctionDef,
    options_param_idx: usize,
    bridge_cfg: &TraitBridgeConfig,
    mapper: &dyn crate::codegen::type_mapper::TypeMapper,
    _cfg: &crate::codegen::generators::RustBindingConfig<'_>,
    opaque_types: &ahash::AHashSet<String>,
    core_import: &str,
) -> String {
    let input_context = crate::backends::napi::gen_bindings::containers::ContainerContext::new(api, core_import);
    let inputs = Some(&input_context);
    let fallible_inputs = crate::backends::napi::gen_bindings::inputs::has_inputs(inputs, &func.params);

    let struct_name = crate::codegen::generators::trait_bridge::bridge_wrapper_name("Js", bridge_cfg);
    let handle_path = crate::codegen::generators::trait_bridge::bridge_handle_path(api, bridge_cfg, core_import);
    let options_param = &func.params[options_param_idx];
    let options_name = &options_param.name;

    let ir_param_optional = matches!(&options_param.ty, TypeRef::Optional(_));

    let visitor_kwarg = bridge_cfg.param_name.as_deref().unwrap_or("visitor");
    let field_name = bridge_cfg.resolved_options_field().unwrap_or(visitor_kwarg);
    let options_type = resolve_options_type(bridge_cfg, &options_param.ty);
    let options_path = format!("{core_import}::{options_type}");

    let params_str = signature_params(
        func,
        options_param_idx,
        ir_param_optional,
        mapper,
        &input_context,
        opaque_types,
    );

    let return_type = mapper.map_type(&func.return_type);
    let ret = mapper.wrap_return(&return_type, func.error_type.is_some() || fallible_inputs);

    let err_conv = ".map_err(alef_napi_err)";

    let call_args = core_call_args(func, options_param_idx, opaque_types);

    let call_args = crate::backends::napi::gen_bindings::inputs::call_args(call_args, inputs, &func.params);
    let core_fn_path = core_function_path(func, core_import);
    let core_call = format!("{core_fn_path}({call_args})");

    let wide_wrap = crate::backends::napi::wide_ints::wrap_core_value("val", &func.return_type, false);
    let core_call = match &wide_wrap {
        Some(wrap) if func.error_type.is_none() && !fallible_inputs => format!("{{ let val = {core_call}; {wrap} }}"),
        _ => core_call,
    };
    let return_wrap = wide_wrap.unwrap_or_else(|| return_wrap_expr(&func.return_type, opaque_types, mapper));

    let body = crate::backends::napi::template_env::render(
        "options_field_bridge_body.jinja",
        crate::alef_context! {
            has_error => func.error_type.is_some(),
            fallible_options => input_context.is_fallible(&TypeRef::Named(options_type.to_string())),
            fallible_inputs => fallible_inputs,
            input_err_conv => crate::backends::napi::gen_bindings::inputs::INVALID_ARG,
            maps_return => return_wrap != "val",
            visitor_kwarg => visitor_kwarg,
            handle_path => handle_path,
            struct_name => struct_name,
            options_name => options_name,
            options_path => options_path,
            field_name => field_name,
            core_call => core_call,
            err_conv => err_conv,
            map_argument => crate::backends::napi::wide_ints::map_argument(&return_wrap),
            return_wrap => return_wrap,
        },
    );

    let other_params: Vec<_> = func
        .params
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != options_param_idx)
        .map(|(_, parameter)| parameter.clone())
        .collect();
    let body =
        crate::backends::napi::gen_bindings::inputs::prepare_bindings(body, inputs, &other_params, &other_params, true);
    let body = crate::backends::napi::gen_bindings::inputs::wrap_body(body, fallible_inputs, func.error_type.is_some());

    wrap_bridge_function(func, &params_str, &ret, &body)
}
