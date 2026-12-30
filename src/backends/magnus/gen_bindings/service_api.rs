//! Service-API codegen for the Magnus (Ruby) backend.
//!
//! Emits `service.rb` wrappers and `service.rs` Magnus glue from the
//! [`ApiSurface`] IR without transport- or domain-specific assumptions.

use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, EntrypointKind, HandlerContractDef, ParamDef, RegistrationDef, ServiceDef, TypeRef};
use heck::{ToSnakeCase, ToUpperCamelCase};
use std::path::PathBuf;

mod rbs;
pub(crate) use rbs::gen_service_rbs;

fn render(template_name: &str, ctx: minijinja::Value) -> String {
    crate::backends::magnus::template_env::render(template_name, ctx)
}

/// Find the `HandlerContractDef` by trait name in the surface.
fn find_contract<'a>(api: &'a ApiSurface, trait_name: &str) -> Option<&'a HandlerContractDef> {
    api.handler_contracts.iter().find(|c| c.trait_name == trait_name)
}

/// Ruby positional parameters. Only a trailing run of optional ones may default to
/// `nil`: Ruby rejects optional parameters that are split by required ones.
fn ruby_params(params: &[ParamDef]) -> Vec<String> {
    let first_defaulted = params.iter().rposition(|p| !p.optional).map_or(0, |i| i + 1);
    params
        .iter()
        .enumerate()
        .map(|(i, p)| {
            if i >= first_defaulted {
                format!("{} = nil", p.name)
            } else {
                p.name.clone()
            }
        })
        .collect()
}

/// A parenthesised parameter list, or nothing when there are no parameters.
fn ruby_signature(params: &[String]) -> String {
    if params.is_empty() {
        String::new()
    } else {
        format!("({})", params.join(", "))
    }
}

/// Format a multi-line Rust doc comment as a Ruby block comment indented at
/// `indent` spaces. Every non-blank line is prefixed with `# `; blank lines
/// stay blank (so paragraph breaks survive). Trailing newline is included.
fn format_ruby_comment(text: &str, indent: usize) -> String {
    let trimmed = text.trim();
    let pad = " ".repeat(indent);
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for line in trimmed.lines() {
        if line.trim().is_empty() {
            out.push_str(&pad);
            out.push_str("#\n");
        } else {
            out.push_str(&pad);
            out.push_str("# ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Generate the idiomatic Ruby service class (`service.rb`).
///
/// Produces a Ruby module containing one class per service. Each class exposes:
/// - A constructor mirroring [`ServiceDef::constructor`].
/// - Configurator methods from [`ServiceDef::configurators`].
/// - Registration methods from [`ServiceDef::registrations`] that accept blocks.
/// - A `run(...)` method derived from the first [`EntrypointKind::Run`] entrypoint.
pub(super) fn gen_service_rb(api: &ApiSurface, native_module_name: &str, gem_require_name: &str) -> String {
    let mut out = String::new();

    out.push_str(&render(
        "service_rb_header.rb.jinja",
        crate::alef_context! {
            gem_require_name => gem_require_name,
            has_services => !api.services.is_empty(),
            native_module_name => native_module_name,
        },
    ));

    if !api.services.is_empty() {
        for service in &api.services {
            gen_service_class(&mut out, service, api, native_module_name);
        }
        while out.ends_with("\n\n") {
            out.pop();
        }
        out.push_str("end\n");
    }

    out
}

fn gen_service_class(out: &mut String, service: &ServiceDef, api: &ApiSurface, native_module_name: &str) {
    let class_name = &service.name;
    out.push_str(&render(
        "service_rb_class_header.rb.jinja",
        crate::alef_context! {
            doc_comment => format_ruby_comment(&service.doc, 2),
            class_name => class_name,
        },
    ));

    {
        let ctor = &service.constructor;
        let param_sig = ruby_signature(&ruby_params(&ctor.params));
        let stored_args: Vec<&str> = ctor.params.iter().map(|p| p.name.as_str()).collect();

        out.push_str(&render(
            "service_rb_initialize.rb.jinja",
            crate::alef_context! {
                param_sig => param_sig,
                doc_comment => format_ruby_comment(&ctor.doc, 6),
                stored_args => stored_args,
            },
        ));
    }

    for method in &service.configurators {
        let param_sig = ruby_signature(&ruby_params(&method.params));
        let method_name = &method.name;

        let params: Vec<&str> = method.params.iter().map(|p| p.name.as_str()).collect();
        out.push_str(&render(
            "service_rb_configurator.rb.jinja",
            crate::alef_context! {
                method_name => method_name,
                param_sig => param_sig,
                doc_comment => format_ruby_comment(&method.doc, 6),
                params => params,
            },
        ));
    }

    for reg in &service.registrations {
        gen_registration_method(out, reg, service, api, native_module_name);
    }

    for ep in &service.entrypoints {
        let param_sig = ruby_signature(&ruby_params(&ep.params));
        let ep_name = &ep.method;

        match ep.kind {
            EntrypointKind::Run => {
                let native_fn = format!("{service_snake}_{ep_name}", service_snake = class_name.to_snake_case());
                let call_args = ep.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
                out.push_str(&render(
                    "service_rb_entrypoint.rb.jinja",
                    crate::alef_context! {
                        method_name => ep_name,
                        param_sig => param_sig,
                        doc_comment => format_ruby_comment(&ep.doc, 6),
                        native_module_name => native_module_name,
                        native_fn => native_fn,
                        call_args => call_args,
                    },
                ));
            }
            EntrypointKind::Finalize => {
                let native_fn = format!("{service_snake}_{ep_name}", service_snake = class_name.to_snake_case());
                let call_args = ep.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");
                out.push_str(&render(
                    "service_rb_entrypoint.rb.jinja",
                    crate::alef_context! {
                        method_name => ep_name,
                        param_sig => param_sig,
                        doc_comment => format_ruby_comment(&ep.doc, 6),
                        native_module_name => native_module_name,
                        native_fn => native_fn,
                        call_args => call_args,
                    },
                ));
            }
        }
    }

    while out.ends_with("\n\n") {
        out.pop();
    }
    out.push_str("  end\n\n");
}

fn gen_registration_method(
    out: &mut String,
    reg: &RegistrationDef,
    _service: &ServiceDef,
    _api: &ApiSurface,
    _native_module_name: &str,
) {
    let method_name = &reg.method;

    let params = ruby_params(&reg.metadata_params);
    let mut block_params = params.clone();
    block_params.push("&block".to_owned());
    let param_sig = ruby_signature(&block_params);

    let meta_names: Vec<&str> = reg.metadata_params.iter().map(|p| p.name.as_str()).collect();
    let meta_tuple = if meta_names.is_empty() {
        "[]".to_owned()
    } else {
        format!("[{}]", meta_names.join(", "))
    };

    out.push_str(&render(
        "service_rb_registration_method.rb.jinja",
        crate::alef_context! {
            method_name => method_name,
            param_sig => param_sig,
            doc_comment => format_ruby_comment(&reg.doc, 6),
            meta_tuple => meta_tuple,
        },
    ));

    let direct_name = format!("register_{method_name}");
    if direct_name != *method_name {
        // The callback follows the metadata, so no metadata parameter may default. ~keep
        let mut direct_params: Vec<String> = reg.metadata_params.iter().map(|p| p.name.clone()).collect();
        direct_params.push(reg.callback_param.clone());
        let direct_param_sig = ruby_signature(&direct_params);
        out.push_str(&render(
            "service_rb_direct_registration_method.rb.jinja",
            crate::alef_context! {
                direct_name => direct_name,
                direct_param_sig => direct_param_sig,
                method_name => method_name,
                meta_tuple => meta_tuple,
                callback => reg.callback_param,
            },
        ));
    }

    for variant in &reg.variants {
        gen_registration_variant(out, variant);
    }
}

fn gen_registration_variant(out: &mut String, variant: &crate::core::ir::RegistrationVariant) {
    let variant_name = &variant.name;

    // Fixed arguments are Rust expressions that the glue supplies; Ruby passes only the rest,
    // in `signature_params` order. ~keep
    let meta_names: Vec<&str> = variant.signature_params.iter().map(|p| p.name.as_str()).collect();
    let meta_tuple = format!("[{}]", meta_names.join(", "));

    let mut params = ruby_params(&variant.signature_params);
    params.push("&block".to_owned());
    let param_sig = ruby_signature(&params);

    let doc_comment = if let Some(doc) = &variant.doc {
        format_ruby_comment(doc, 6)
    } else {
        format!("      # Register a handler for the {variant_name} variant.\n")
    };
    out.push_str(&render(
        "service_rb_registration_variant.rb.jinja",
        crate::alef_context! {
            variant_name => variant_name,
            param_sig => param_sig,
            doc_comment => doc_comment,
            meta_tuple => meta_tuple,
        },
    ));
}

/// Generate the Magnus Rust glue module (`service.rs`).
///
/// For each service this emits:
/// - A `Rb{ContractName}Bridge` struct that wraps a `Opaque<Value>` callable
///   and `impl`s the handler contract trait, acquiring the GVL (Global VM Lock)
///   to call the proc synchronously with JSON request/response.
/// - A `#[magnus::function]` `{snake_service}_{entrypoint}` that accepts
///   the collected registrations list and any entrypoint params, builds the
///   native service, and drives it.
pub(super) fn gen_service_rs(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let core_import = config.core_import_name();
    let mut out = String::new();

    out.push_str(&render("service_rs_header.rs.jinja", crate::alef_context! {}));

    let referenced_contracts: Vec<&HandlerContractDef> = {
        let mut names: Vec<&str> = api
            .services
            .iter()
            .flat_map(|s| s.registrations.iter())
            .map(|r| r.callback_contract.as_str())
            .collect();
        names.sort_unstable();
        names.dedup();
        names.iter().filter_map(|n| find_contract(api, n)).collect()
    };

    out.push_str(&render("service_rs_dispatch.rs.jinja", crate::alef_context! {}));

    for contract in &referenced_contracts {
        gen_handler_bridge(&mut out, contract, &core_import);
    }

    for service in &api.services {
        for ep in &service.entrypoints {
            gen_run_function(&mut out, service, ep, api, &core_import);
        }
    }

    out
}

/// Emit the `Rb{ContractName}Bridge` struct + trait impl.
///
/// The bridge wraps a Ruby proc (stored as `Opaque<Value>`) and implements
/// the handler contract trait. It acquires the GVL via `rb_sys::rb_thread_call_with_gvl()`
/// (when called from a non-GVL tokio worker) or directly when already on a Ruby thread.
/// The proc is called with JSON request/response serialization.
fn gen_handler_bridge(out: &mut String, contract: &HandlerContractDef, core_import: &str) {
    let trait_name = &contract.trait_name;
    let bridge_name = format!("Rb{}Bridge", trait_name.to_upper_camel_case());
    let dispatch_name = &contract.dispatch.name;

    let req_type = contract.wire_request_type.as_deref().unwrap_or("serde_json::Value");
    let resp_type = contract.wire_response_type.as_deref().unwrap_or("serde_json::Value");

    let req_type = if req_type.contains("::") {
        req_type.split("::").last().unwrap_or(req_type)
    } else {
        req_type
    };
    let resp_type = if resp_type.contains("::") {
        resp_type.split("::").last().unwrap_or(resp_type)
    } else {
        resp_type
    };

    let extra_param: String = contract
        .dispatch_extra_params
        .iter()
        .map(|p| format!(", {p}"))
        .collect();
    let wire_name = contract.wire_param_name.as_deref().unwrap_or("request");

    let req_path = if req_type == "Value" {
        "serde_json::Value".to_string()
    } else {
        format!("{core_import}::{req_type}")
    };
    let resp_path = if resp_type == "Value" {
        "serde_json::Value".to_string()
    } else {
        format!("{core_import}::{resp_type}")
    };

    let box_err = "Box<dyn std::error::Error + Send + Sync>";
    let wire_output = format!("Result<{resp_path}, {box_err}>");
    let output_type = contract
        .dispatch_return_type
        .clone()
        .unwrap_or_else(|| wire_output.clone());
    let tail = match &contract.response_adapter {
        Some(adapter) => format!("{adapter}(outcome)"),
        None => "outcome".to_string(),
    };

    out.push_str(&render(
        "service_rs_handler_bridge.rs.jinja",
        crate::alef_context! {
            trait_name => trait_name,
            bridge_name => bridge_name,
            core_import => core_import,
            dispatch_name => dispatch_name,
            extra_param => extra_param,
            wire_name => wire_name,
            req_path => req_path,
            resp_path => resp_path,
            output_type => output_type,
            wire_output => wire_output,
            box_err => box_err,
            tail => tail,
        },
    ));
}

/// Emit a match arm for a registration variant shortcut (e.g., "get", "post").
///
/// The variant may have a wrapper constructor call (e.g., `RouteBuilder::new(method, path)`)
/// with fixed and free arguments. Free arguments are extracted from the metadata array,
/// fixed arguments are verbatim Rust expressions.
fn gen_variant_match_arm(
    out: &mut String,
    variant: &crate::core::ir::RegistrationVariant,
    base_reg: &RegistrationDef,
    contract_name: &str,
    bridge_name: &str,
    core_import: &str,
    api: &ApiSurface,
) {
    let variant_name = &variant.name;
    let base_method = &base_reg.method;

    out.push_str(&render(
        "service_rs_variant_match_arm_header.rs.jinja",
        crate::alef_context! {
            variant_name => variant_name,
            bridge_name => bridge_name,
            core_import => core_import,
            contract_name => contract_name,
        },
    ));

    if !variant.signature_params.is_empty() {
        out.push_str(&render(
            "service_rs_meta_array_extract.rs.jinja",
            crate::alef_context! {},
        ));
        for (i, param) in variant.signature_params.iter().enumerate() {
            render_metadata_param_extract(out, param, i, core_import, api);
        }
    }

    let fixed = |name: &str| {
        variant
            .overrides
            .iter()
            .find(|o| o.param_name == name)
            .map(|o| o.value_expr.clone())
    };
    let wrapper = variant.wrapper_call.as_ref();
    if let Some(wc) = wrapper {
        let call_args: Vec<String> = wc
            .args
            .iter()
            .map(|arg| match arg {
                crate::core::ir::WrapperConstructorArg::Fixed { value_expr, .. } => value_expr.clone(),
                crate::core::ir::WrapperConstructorArg::Free { param } => param.name.clone(),
            })
            .collect();
        out.push_str(&render(
            "service_rs_wrapper_construct.rs.jinja",
            crate::alef_context! {
                metadata_param => &wc.metadata_param,
                wrapper_type_path => &wc.wrapper_type_path,
                constructor_method => &wc.constructor_method,
                args => call_args.join(", "),
            },
        ));
    }
    let args: Vec<String> = base_reg
        .metadata_params
        .iter()
        .map(|param| {
            if wrapper.is_some_and(|wc| wc.metadata_param == param.name) {
                param.name.clone()
            } else {
                fixed(&param.name).unwrap_or_else(|| param.name.clone())
            }
        })
        .collect();
    out.push_str(&render(
        "service_rs_owner_call.rs.jinja",
        crate::alef_context! {
            method_name => base_method,
            args => args.join(", "),
            fallible => base_reg.error_type.is_some(),
        },
    ));
    out.push_str("            }\n");
}

fn render_metadata_param_extract(
    out: &mut String,
    param: &crate::core::ir::ParamDef,
    index: usize,
    core_import: &str,
    api: &ApiSurface,
) {
    let rust_ty = typeref_to_rust_type(&param.ty, core_import);
    match &param.ty {
        TypeRef::String | TypeRef::Char => out.push_str(&render(
            "service_rs_metadata_extract_entry.rs.jinja",
            crate::alef_context! {
                param_name => &param.name,
                rust_ty => &rust_ty,
                extract_ty => "String",
                index => index as isize,
            },
        )),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            let extract_ty = match p {
                PrimitiveType::Bool => "bool",
                PrimitiveType::F32 | PrimitiveType::F64 => "f64",
                _ => "i64",
            };
            out.push_str(&render(
                "service_rs_metadata_extract_entry.rs.jinja",
                crate::alef_context! {
                    param_name => &param.name,
                    rust_ty => &rust_ty,
                    extract_ty => extract_ty,
                    index => index as isize,
                },
            ));
        }
        TypeRef::Named(n) if is_variant_wrapper_type(api, n) => {
            let clone_expr = format!("{}.inner.as_ref().clone()", param.name);
            out.push_str(&render(
                "service_rs_metadata_extract_try_convert.rs.jinja",
                crate::alef_context! {
                    param_name => &param.name,
                    binding_ty => format!("&crate::{n}"),
                    index => index as isize,
                    clone_expr => clone_expr,
                },
            ));
        }
        TypeRef::Named(_) => {
            let clone_expr = format!("(*{}).clone()", param.name);
            out.push_str(&render(
                "service_rs_metadata_extract_try_convert.rs.jinja",
                crate::alef_context! {
                    param_name => &param.name,
                    binding_ty => format!("&{rust_ty}"),
                    index => index as isize,
                    clone_expr => clone_expr,
                },
            ));
        }
        _ => out.push_str(&render(
            "service_rs_metadata_extract_try_convert.rs.jinja",
            crate::alef_context! {
                param_name => &param.name,
                binding_ty => &rust_ty,
                index => index as isize,
                clone_expr => "",
            },
        )),
    }
}

/// Check if a named type is a variant wrapper by looking up in the API surface.
fn is_variant_wrapper_type(api: &ApiSurface, type_name: &str) -> bool {
    api.types.iter().any(|t| t.name == type_name && t.is_variant_wrapper)
}

/// Emit the `#[magnus::function]` entry point for one service × entrypoint.
///
/// The function:
/// 1. Accepts the registrations array (each entry is `[method_name, metadata_array, proc]`).
/// 2. Constructs the native service owner via its constructor as a mutable owned value.
/// 3. Iterates registrations (within GVL), wraps each proc in the appropriate bridge,
///    and calls the owner's registration method with the handler trait object.
/// 4. Releases GVL and calls the owner's entrypoint (blocking if sync, driving async via block_on).
fn gen_run_function(
    out: &mut String,
    service: &ServiceDef,
    ep: &crate::core::ir::EntrypointDef,
    api: &ApiSurface,
    core_import: &str,
) {
    let service_snake = service.name.to_snake_case();
    let fn_name = format!("{service_snake}_{}", ep.method);
    let owner_path = &service.rust_path;
    let ep_method = &ep.method;

    let mut fn_params = vec!["registrations: Value".to_owned()];
    for p in &ep.params {
        let rust_ty = typeref_to_rust_type(&p.ty, core_import);
        fn_params.push(format!("{}: {}", p.name, rust_ty));
    }
    let fn_param_sig = fn_params.join(", ");

    let ctor_call = build_ctor_call(service, owner_path, core_import);
    out.push_str(&render(
        "service_rs_run_function_header.rs.jinja",
        crate::alef_context! {
            owner_path => owner_path,
            ep_method => ep_method,
            fn_name => fn_name,
            fn_param_sig => fn_param_sig,
            ctor_call => ctor_call,
        },
    ));
    for reg in &service.registrations {
        let reg_method = &reg.method;
        let contract_name = &reg.callback_contract;

        if let Some(contract) = find_contract(api, contract_name) {
            let bridge_name = format!("Rb{}Bridge", contract.trait_name.to_upper_camel_case());
            let meta_count = reg.metadata_params.len();

            out.push_str(&render(
                "service_rs_registration_match_arm_header.rs.jinja",
                crate::alef_context! {
                    reg_method => reg_method,
                    bridge_name => bridge_name,
                    core_import => core_import,
                    contract_name => contract_name,
                },
            ));

            if meta_count > 0 {
                out.push_str(&render(
                    "service_rs_meta_array_extract.rs.jinja",
                    crate::alef_context! {},
                ));

                for (i, meta_param) in reg.metadata_params.iter().enumerate() {
                    render_metadata_param_extract(out, meta_param, i, core_import, api);
                }

                let meta_args: Vec<String> = reg.metadata_params.iter().map(|p| p.name.clone()).collect();
                out.push_str(&render(
                    "service_rs_owner_call.rs.jinja",
                    crate::alef_context! {
                        method_name => reg_method,
                        args => meta_args.join(", "),
                        fallible => reg.error_type.is_some(),
                    },
                ));
            } else {
                out.push_str(&render(
                    "service_rs_owner_call.rs.jinja",
                    crate::alef_context! {
                        method_name => reg_method,
                        args => "",
                        fallible => reg.error_type.is_some(),
                    },
                ));
            }
            out.push_str("            }\n");

            for variant in &reg.variants {
                gen_variant_match_arm(&mut *out, variant, reg, contract_name, &bridge_name, core_import, api);
            }
        }
    }
    let ep_call = build_ep_call(ep);
    out.push_str(&render(
        "service_rs_run_function_footer.rs.jinja",
        crate::alef_context! {
            ep_call => ep_call,
        },
    ));
}

/// Build the Rust constructor call for the service owner.
fn build_ctor_call(service: &ServiceDef, owner_path: &str, _core_import: &str) -> String {
    if service.constructor.params.is_empty() {
        format!("{owner_path}::{}()", service.constructor.name)
    } else {
        format!("{owner_path}::{}()", service.constructor.name)
    }
}

/// Build the entrypoint invocation for a service method.
///
/// A `run` or async entrypoint runs on a server thread of its own, while the calling Ruby
/// thread waits without the GVL and starts one Ruby thread per handler call. Only Ruby
/// threads may call into Ruby, and a handler that blocks must not stop the server.
fn build_ep_call(ep: &crate::core::ir::EntrypointDef) -> String {
    let ep_method = &ep.method;
    let args_str = ep.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join(", ");

    if ep.is_async || ep.kind == EntrypointKind::Run {
        render(
            "service_rs_dispatch_entrypoint_call.rs.jinja",
            crate::alef_context! {
                ep_method => ep_method,
                args_str => args_str,
                is_async => ep.is_async,
                fallible => ep.error_type.is_some(),
            },
        )
    } else {
        render(
            "service_rs_inline_entrypoint_call.rs.jinja",
            crate::alef_context! {
                ep_method => ep_method,
                args_str => args_str,
                bind => if matches!(ep.return_type, TypeRef::Unit) { "" } else { "let _ = " },
                fallible => ep.error_type.is_some(),
            },
        )
    }
}

/// Map a `TypeRef` to a Rust type string for use in generated function signatures.
fn typeref_to_rust_type(ty: &TypeRef, core_import: &str) -> String {
    match ty {
        TypeRef::String | TypeRef::Char => "String".to_owned(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "bool".to_owned(),
                PrimitiveType::U8 => "u8".to_owned(),
                PrimitiveType::U16 => "u16".to_owned(),
                PrimitiveType::U32 => "u32".to_owned(),
                PrimitiveType::U64 => "u64".to_owned(),
                PrimitiveType::I8 => "i8".to_owned(),
                PrimitiveType::I16 => "i16".to_owned(),
                PrimitiveType::I32 => "i32".to_owned(),
                PrimitiveType::I64 => "i64".to_owned(),
                PrimitiveType::F32 => "f32".to_owned(),
                PrimitiveType::F64 => "f64".to_owned(),
                PrimitiveType::Usize => "usize".to_owned(),
                PrimitiveType::Isize => "isize".to_owned(),
            }
        }
        TypeRef::Bytes => "Vec<u8>".to_owned(),
        TypeRef::Optional(inner) => format!("Option<{}>", typeref_to_rust_type(inner, core_import)),
        TypeRef::Vec(inner) => format!("Vec<{}>", typeref_to_rust_type(inner, core_import)),
        TypeRef::Map(k, v) => format!(
            "std::collections::HashMap<{}, {}>",
            typeref_to_rust_type(k, core_import),
            typeref_to_rust_type(v, core_import)
        ),
        TypeRef::Unit => "()".to_owned(),
        TypeRef::Named(n) => format!("{core_import}::{n}"),
        TypeRef::Json => "serde_json::Value".to_owned(),
        TypeRef::Path => "std::path::PathBuf".to_owned(),
        TypeRef::Duration => "std::time::Duration".to_owned(),
    }
}

/// Generate all service-API files for the Magnus backend.
///
/// Returns up to two `GeneratedFile`s per non-empty service list:
/// - `{output_dir}/service.rs`   — Magnus Rust glue
/// - `{ruby_pkg}/service.rb`     — idiomatic Ruby class
pub fn generate(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(vec![]);
    }

    use crate::core::config::resolve_output_dir;

    let output_dir = resolve_output_dir(config.output_paths.get("ruby"), &config.name, "crates/{name}-rb/src/");
    // The extension defines its module from the gem name. ~keep
    let native_module_name = super::get_module_name(&config.ruby_gem_name());

    let service_rs = gen_service_rs(api, config);

    let gem_name = config.ruby_gem_name();
    let gem_name_snake = gem_name.replace('-', "_");
    let service_rb = gen_service_rb(api, &native_module_name, &gem_name_snake);

    let lib_dir = resolve_output_dir(config.output_paths.get("ruby_lib"), &config.name, "packages/ruby/lib/");
    let output_base = PathBuf::from(&lib_dir).join(&gem_name_snake);

    let files = vec![
        GeneratedFile {
            path: PathBuf::from(&output_dir).join("service.rs"),
            content: service_rs,
            generated_header: true,
        },
        GeneratedFile {
            path: output_base.join("service.rb"),
            content: service_rb,
            generated_header: true,
        },
    ];

    Ok(files)
}

#[cfg(test)]
mod tests;
