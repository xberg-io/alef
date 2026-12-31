//! Service-API codegen for the Go backend.
//!
//! Generates one output per `ApiSurface` with non-empty services:
//!
//! **`service.go`** — Go service wrapper that:
//! - Declares C FFI function imports (service `_new`/`_free`, registration, entrypoint functions).
//! - Defines Go handler registry (a map of opaque context indices → Go handler functions).
//! - Exports a cgo trampoline that looks up handlers in the registry and invokes them.
//! - Provides Go service struct with:
//!   - Constructor
//!   - Registration methods that store Go handlers in the registry and call C registration
//!   - `Run`/`Finalize` entrypoint methods that call C entrypoints
//!
//! All names and signatures are derived from the `ApiSurface` IR — alef is generic.

use crate::backends::go::c_symbols;
use crate::codegen::naming::{go_param_name, go_type_name};
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, HandlerContractDef, RegistrationDef, ServiceDef, TypeRef, WrapperConstructorArg};
use heck::ToUpperCamelCase;
pub(super) use params::needs_last_error_wrapper;
use params::{cgo_cast, enum_param_setup, is_enum};
use start_background::{gen_start_background_method, start_background_config};
use std::path::PathBuf;

/// Find the `HandlerContractDef` by trait name in the surface.
#[allow(dead_code)]
fn find_contract<'a>(api: &'a ApiSurface, trait_name: &str) -> Option<&'a HandlerContractDef> {
    api.handler_contracts.iter().find(|c| c.trait_name == trait_name)
}

/// Convert a TypeRef to a Go type string for signatures.
fn typeref_to_go_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "string".to_owned(),
        TypeRef::Char => "byte".to_owned(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "bool".to_owned(),
                PrimitiveType::U8 => "uint8".to_owned(),
                PrimitiveType::U16 => "uint16".to_owned(),
                PrimitiveType::U32 => "uint32".to_owned(),
                PrimitiveType::U64 => "uint64".to_owned(),
                PrimitiveType::I8 => "int8".to_owned(),
                PrimitiveType::I16 => "int16".to_owned(),
                PrimitiveType::I32 => "int32".to_owned(),
                PrimitiveType::I64 => "int64".to_owned(),
                PrimitiveType::F32 => "float32".to_owned(),
                PrimitiveType::F64 => "float64".to_owned(),
                PrimitiveType::Usize => "uintptr".to_owned(),
                PrimitiveType::Isize => "intptr".to_owned(),
            }
        }
        TypeRef::Bytes => "[]byte".to_owned(),
        TypeRef::Unit => "".to_owned(),
        TypeRef::Named(n) => go_type_name(n),
        TypeRef::Optional(inner) => format!("*{}", typeref_to_go_type(inner)),
        TypeRef::Vec(inner) => format!("[]{}", typeref_to_go_type(inner)),
        TypeRef::Map(k, v) => format!("map[{}]{}", typeref_to_go_type(k), typeref_to_go_type(v)),
        TypeRef::Json => "interface{}".to_owned(),
        TypeRef::Path => "string".to_owned(),
        TypeRef::Duration => "time.Duration".to_owned(),
    }
}

/// Whether an entrypoint's return type can be represented in Go.
///
/// Unit/primitives/strings map to zero values or are implicit; a `Named` type is representable only
/// when this surface wraps it (so it can cross as an opaque pointer wrapper). Anything else
/// is not representable and the entrypoint should be skipped.
fn entrypoint_return_representable(ep: &crate::core::ir::EntrypointDef, api: &ApiSurface) -> bool {
    match &ep.return_type {
        TypeRef::Unit | TypeRef::String | TypeRef::Char | TypeRef::Primitive(_) | TypeRef::Bytes => true,
        TypeRef::Named(n) => api.types.iter().any(|t| t.name == *n),
        _ => false,
    }
}

/// Generate the Go service module (`service.go`).
///
/// For each service this emits:
/// - C FFI imports for service `_new`/`_free`, registration, and entrypoint functions.
/// - A handler registry map keyed by context index.
/// - A cgo trampoline function matching the C callback typedef signature.
/// - A Go struct mirroring the service (constructor, registration methods, entrypoints).
/// - Phase C: Config struct, error types, lifecycle hooks, WebSocket/SSE methods, Run() method, helpers.
fn gen_service_go(api: &ApiSurface, config: &ResolvedCrateConfig, pkg_name: &str, ffi_prefix: &str) -> String {
    let mut out = String::new();
    let ffi_header = config.ffi_header_name();

    out.push_str("// ──────────────────────────────────────────── Service Definitions ──\n\n");
    for service in &api.services {
        gen_service_c_imports_comment(&mut out, service, api, ffi_prefix);
    }

    out.push_str("// ──────────────────────────────────────────── Handler Registry ──\n\n");
    gen_handler_registry(&mut out);

    out.push_str("// ──────────────────────────────────────────── Go Service API ──\n\n");
    for service in &api.services {
        gen_service_struct(&mut out, service, api, ffi_prefix, api);
    }

    // Go rejects an unused import, and which of these the body needs depends on the surface. ~keep
    let imports: Vec<&str> = ["encoding/json", "errors", "fmt", "net", "sync", "time", "unsafe"]
        .into_iter()
        .filter(|import| {
            let package = import.rsplit('/').next().unwrap_or(import);
            let qualified = format!("{package}.");
            out.lines()
                .any(|line| line.split("//").next().is_some_and(|code| code.contains(&qualified)))
        })
        .collect();
    let preamble = crate::backends::go::template_env::render(
        "service_file_preamble.jinja",
        crate::alef_context! {
            pkg_name => pkg_name,
            ffi_header => ffi_header,
            imports => imports,
        },
    );

    preamble + &out
}

/// Generate documentation comments for one service's C FFI functions.
///
/// This is purely informational — the actual C declarations come from the header
/// included in the cgo preamble. We emit a comment block for readability.
fn gen_service_c_imports_comment(out: &mut String, service: &ServiceDef, _api: &ApiSurface, ffi_prefix: &str) {
    let registrations = service
        .registrations
        .iter()
        .map(|reg| {
            let params = reg
                .metadata_params
                .iter()
                .map(|meta_param| {
                    crate::alef_context! {
                        c_type => typeref_to_c_type(&meta_param.ty),
                        name => &meta_param.name,
                    }
                })
                .collect::<Vec<_>>();
            crate::alef_context! {
                symbol => c_symbols::service_register_symbol(ffi_prefix, &service.name, &reg.method),
                params => params,
            }
        })
        .collect::<Vec<_>>();
    let entrypoints = service
        .entrypoints
        .iter()
        .map(|ep| {
            let params = ep
                .params
                .iter()
                .map(|ep_param| {
                    crate::alef_context! {
                        c_type => typeref_to_c_type(&ep_param.ty),
                        name => &ep_param.name,
                    }
                })
                .collect::<Vec<_>>();
            crate::alef_context! {
                return_c_type => typeref_to_c_type(&ep.return_type),
                symbol => c_symbols::service_entrypoint_symbol(ffi_prefix, &service.name, &ep.method),
                params => params,
            }
        })
        .collect::<Vec<_>>();

    out.push_str(&crate::backends::go::template_env::render(
        "service_c_imports_comment.jinja",
        crate::alef_context! {
            service_name => &service.name,
            new_symbol => c_symbols::service_new_symbol(ffi_prefix, &service.name),
            free_symbol => c_symbols::service_free_symbol(ffi_prefix, &service.name),
            registrations => registrations,
            entrypoints => entrypoints,
        },
    ));
}

/// Map TypeRef to C type for function signatures in comments.
fn typeref_to_c_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "const char*".to_owned(),
        TypeRef::Char => "char".to_owned(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "bool".to_owned(),
                PrimitiveType::U8 => "uint8_t".to_owned(),
                PrimitiveType::U16 => "uint16_t".to_owned(),
                PrimitiveType::U32 => "uint32_t".to_owned(),
                PrimitiveType::U64 => "uint64_t".to_owned(),
                PrimitiveType::I8 => "int8_t".to_owned(),
                PrimitiveType::I16 => "int16_t".to_owned(),
                PrimitiveType::I32 => "int32_t".to_owned(),
                PrimitiveType::I64 => "int64_t".to_owned(),
                PrimitiveType::F32 => "float".to_owned(),
                PrimitiveType::F64 => "double".to_owned(),
                PrimitiveType::Usize => "uintptr_t".to_owned(),
                PrimitiveType::Isize => "intptr_t".to_owned(),
            }
        }
        TypeRef::Bytes => "const uint8_t*".to_owned(),
        TypeRef::Unit => "void".to_owned(),
        _ => "void*".to_owned(),
    }
}

/// Generate a C argument expression for a parameter.
/// For opaque types and primitives, returns just the expression.
/// For DTOs in configurators, use service_c_arg_expr_with_marshal instead.
fn service_c_arg_expr(param_name: &str, ty: &TypeRef, api: &ApiSurface) -> String {
    if is_enum(ty, api) {
        return go_param_name(&format!("c_{param_name}"));
    }
    let param_name = &go_param_name(param_name);
    match ty {
        TypeRef::String => format!("C.CString({param_name})"),
        TypeRef::Named(type_name) if api.types.iter().any(|t| t.name == *type_name) => {
            format!("{param_name}.ptr")
        }
        _ => cgo_cast(param_name, ty),
    }
}

/// Generate a C argument expression for a parameter with preprocessing support for DTOs.
///
/// Returns a tuple of (preprocessing_code, argument_expr) where preprocessing_code
/// is any setup needed before the call (e.g., JSON marshaling), and argument_expr
/// is the expression to pass to the C function.
fn service_c_arg_expr_with_marshal(
    param_name: &str,
    ty: &TypeRef,
    api: &ApiSurface,
    ffi_prefix: &str,
) -> (String, String) {
    if is_enum(ty, api) {
        return (String::new(), service_c_arg_expr(param_name, ty, api));
    }
    let param_name = &go_param_name(param_name);
    match ty {
        TypeRef::String => (String::new(), format!("C.CString({param_name})")),
        TypeRef::Named(type_name) => {
            if let Some(typedef) = api.types.iter().find(|t| t.name == *type_name) {
                if typedef.is_opaque {
                    (String::new(), format!("{param_name}.ptr"))
                } else {
                    let var_name = format!("c_{param_name}");
                    let type_name_snake = crate::backends::go::c_symbols::type_component(type_name);
                    let mut preprocessing = format!(
                        "\t{var_name}JSON, err := json.Marshal({param_name})\n\
                        \tif err != nil {{\n\
                        \t\treturn err\n\
                        \t}}\n\
                        \t{var_name} := C.{ffi_prefix}_{type_name_snake}_from_json(C.CString(string({var_name}JSON)))\n\
                        \tif {var_name} == 0 {{\n\
                        \t\treturn errors.New(\"{type_name} config failed\")\n\
                        \t}}\n\
                        \tdefer C.{ffi_prefix}_{type_name_snake}_free({var_name})\n"
                    );
                    preprocessing = preprocessing
                        .replace("{var_name}", &var_name)
                        .replace("{param_name}", param_name)
                        .replace("{ffi_prefix}", ffi_prefix)
                        .replace("{type_name_snake}", &type_name_snake)
                        .replace("{type_name}", type_name);
                    let arg_expr = var_name.to_string();
                    (preprocessing, arg_expr)
                }
            } else {
                (String::new(), format!("{param_name}.ptr"))
            }
        }
        _ => (String::new(), cgo_cast(param_name, ty)),
    }
}

fn emit_service_call_arg(out: &mut String, expr: &str) {
    out.push_str(&crate::backends::go::template_env::render(
        "service_call_arg_line.jinja",
        crate::alef_context! {
            expr => expr,
        },
    ));
}

/// Generate the handler registry and cgo trampoline.
fn gen_handler_registry(out: &mut String) {
    out.push_str(&crate::backends::go::template_env::render(
        "service_handler_registry.jinja",
        crate::alef_context! {},
    ));
}

/// Render a (possibly multi-line) doc string as a Go doc comment block.
///
/// Every line is prefixed with `//` so multi-paragraph docs (e.g. a Markdown `# Errors`
/// section) cannot leak un-commented source into the generated Go file.
fn go_doc_block(doc: &str) -> String {
    let mut out = String::from("//\n");
    for line in doc.trim_end().lines() {
        let line = line.trim_end();
        if line.is_empty() {
            out.push_str("//\n");
        } else {
            out.push_str(&crate::backends::go::template_env::render(
                "go_doc_block_line.jinja",
                crate::alef_context! {
                    line => line,
                },
            ));
        }
    }
    out
}

/// Generate a Go service struct with constructor, registration, and entrypoint methods.
fn gen_service_struct(
    out: &mut String,
    service: &ServiceDef,
    api: &ApiSurface,
    ffi_prefix: &str,
    api_surface: &ApiSurface,
) {
    let service_name = &service.name;

    let doc_block = if service.doc.is_empty() {
        String::new()
    } else {
        go_doc_block(&service.doc)
    };
    out.push_str(&crate::backends::go::template_env::render(
        "service_struct.jinja",
        crate::alef_context! {
            service_name => service_name,
            doc_block => doc_block,
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "service_constructor.jinja",
        crate::alef_context! {
            service_name => service_name,
            new_symbol => c_symbols::service_new_symbol(ffi_prefix, service_name),
        },
    ));
    out.push_str(&crate::backends::go::template_env::render(
        "service_close_method.jinja",
        crate::alef_context! {
            service_name => service_name,
            free_symbol => c_symbols::service_free_symbol(ffi_prefix, service_name),
        },
    ));

    for reg in &service.registrations {
        gen_registration_method(out, service, reg, api, ffi_prefix);
    }

    for reg in &service.registrations {
        for variant in &reg.variants {
            gen_registration_variant(out, service, reg, variant, api, ffi_prefix);
        }
    }

    for cfg in &service.configurators {
        gen_configurator_method(out, service, cfg, api, ffi_prefix);
    }

    for ep in &service.entrypoints {
        gen_entrypoint_method(out, service, ep, api_surface, ffi_prefix);
    }

    if let Some(config) = start_background_config(service, api) {
        gen_start_background_method(out, service, &config);
    }
}

/// Generate a registration method for one registration.
fn gen_registration_method(
    out: &mut String,
    service: &ServiceDef,
    reg: &RegistrationDef,
    api: &ApiSurface,
    ffi_prefix: &str,
) {
    let service_name = &service.name;
    let method_name = &reg.method;
    let method_name_pascal = method_name.to_upper_camel_case();

    let mut params = vec!["handler HandlerFunc".to_owned()];
    for meta_param in &reg.metadata_params {
        let mut go_type = typeref_to_go_type(&meta_param.ty);
        if let TypeRef::Named(type_name) = &meta_param.ty
            && api.types.iter().any(|t| t.name == *type_name)
        {
            go_type = format!("*{}", go_type);
        }
        params.push(format!("{} {}", go_param_name(&meta_param.name), go_type));
    }
    let param_sig = params.join(", ");

    out.push_str(&crate::backends::go::template_env::render(
        "service_register_comment.jinja",
        crate::alef_context! {
            method_name_pascal => &method_name_pascal,
            method_name => method_name,
        },
    ));
    if !reg.doc.is_empty() {
        out.push_str(&go_doc_block(&reg.doc));
    }

    let return_type = if reg.error_type.is_some() {
        "error".to_owned()
    } else {
        "".to_owned()
    };
    let return_sig = if !return_type.is_empty() {
        format!(" {}", return_type)
    } else {
        String::new()
    };

    let closed_return = if reg.error_type.is_some() {
        "\t\treturn errors.New(\"service is closed\")\n"
    } else {
        "\t\tpanic(\"service is closed\")\n"
    };
    out.push_str(&crate::backends::go::template_env::render(
        "service_method_header.jinja",
        crate::alef_context! {
            service_name => service_name,
            method_name => format!("Register{method_name_pascal}"),
            params => &param_sig,
            return_sig => &return_sig,
            closed_return => closed_return,
        },
    ));

    out.push_str(&enum_param_setup(
        reg.metadata_params.iter(),
        api,
        ffi_prefix,
        reg.error_type.is_some().then_some(""),
    ));
    out.push_str("\tctxID := registerHandler(handler)\n");

    out.push_str(&crate::backends::go::template_env::render(
        "service_registration_call_header.jinja",
        crate::alef_context! {
            symbol => c_symbols::service_register_symbol(ffi_prefix, service_name, method_name),
            service_name => service_name,
        },
    ));

    for meta_param in &reg.metadata_params {
        let expr = service_c_arg_expr(&meta_param.name, &meta_param.ty, api);
        emit_service_call_arg(out, &expr);
    }
    out.push_str("\t)\n\n");

    out.push_str(&crate::backends::go::template_env::render(
        "service_registration_return.jinja",
        crate::alef_context! {
            returns_error => reg.error_type.is_some(),
        },
    ));
}

/// Generate a registration variant method for one variant shortcut (e.g., Get, Post).
fn gen_registration_variant(
    out: &mut String,
    service: &ServiceDef,
    reg: &RegistrationDef,
    variant: &crate::core::ir::RegistrationVariant,
    api: &ApiSurface,
    ffi_prefix: &str,
) {
    let service_name = &service.name;
    let variant_name_pascal = variant.name.to_upper_camel_case();

    let mut params = vec!["handler HandlerFunc".to_owned()];
    for sig_param in &variant.signature_params {
        let go_type = typeref_to_go_type(&sig_param.ty);
        params.push(format!("{} {}", go_param_name(&sig_param.name), go_type));
    }
    let param_sig = params.join(", ");

    out.push_str(&crate::backends::go::template_env::render(
        "service_variant_comment.jinja",
        crate::alef_context! {
            variant_name_pascal => &variant_name_pascal,
            variant_name => &variant.name,
        },
    ));
    if let Some(doc) = &variant.doc {
        out.push_str(&go_doc_block(doc));
    }

    let return_type = if reg.error_type.is_some() {
        "error".to_owned()
    } else {
        "".to_owned()
    };
    let return_sig = if !return_type.is_empty() {
        format!(" {}", return_type)
    } else {
        String::new()
    };

    let closed_return = if reg.error_type.is_some() {
        "\t\treturn errors.New(\"service is closed\")\n"
    } else {
        "\t\tpanic(\"service is closed\")\n"
    };
    out.push_str(&crate::backends::go::template_env::render(
        "service_method_header.jinja",
        crate::alef_context! {
            service_name => service_name,
            method_name => &variant_name_pascal,
            params => &param_sig,
            return_sig => &return_sig,
            closed_return => closed_return,
        },
    ));

    let free_params = variant
        .wrapper_call
        .iter()
        .flat_map(|call| &call.args)
        .filter_map(|arg| match arg {
            WrapperConstructorArg::Free { param } => Some(param),
            _ => None,
        });
    out.push_str(&enum_param_setup(
        free_params,
        api,
        ffi_prefix,
        reg.error_type.is_some().then_some(""),
    ));
    out.push_str("\tctxID := registerHandler(handler)\n");

    out.push_str(&crate::backends::go::template_env::render(
        "service_variant_call_header.jinja",
        crate::alef_context! {
            symbol => c_symbols::service_method_symbol(ffi_prefix, service_name, &variant.name),
            service_name => service_name,
        },
    ));

    if let Some(wc) = &variant.wrapper_call {
        for arg in &wc.args {
            if let WrapperConstructorArg::Free { param } = arg {
                let expr = service_c_arg_expr(&param.name, &param.ty, api);
                emit_service_call_arg(out, &expr);
            }
        }
    } else {
        for base_param in &reg.metadata_params {
            if variant.overrides.iter().any(|o| o.param_name == base_param.name) {
            } else if let Some(sig_param) = variant.signature_params.iter().find(|s| s.name == base_param.name) {
                let expr = service_c_arg_expr(&sig_param.name, &sig_param.ty, api);
                emit_service_call_arg(out, &expr);
            }
        }
    }
    out.push_str("\t)\n\n");

    out.push_str(&crate::backends::go::template_env::render(
        "service_registration_return.jinja",
        crate::alef_context! {
            returns_error => reg.error_type.is_some(),
        },
    ));
}

/// Generate a configurator method for one configurator method.
fn gen_configurator_method(
    out: &mut String,
    service: &ServiceDef,
    cfg: &crate::core::ir::MethodDef,
    api: &ApiSurface,
    ffi_prefix: &str,
) {
    let service_name = &service.name;
    let cfg_method_pascal = cfg.name.to_upper_camel_case();

    let mut params = Vec::new();
    for cfg_param in &cfg.params {
        let go_type = typeref_to_go_type(&cfg_param.ty);
        let final_type = if let TypeRef::Named(type_name) = &cfg_param.ty {
            if api.types.iter().any(|t| t.name == *type_name) {
                format!("*{}", go_type)
            } else {
                go_type
            }
        } else {
            go_type
        };
        params.push(format!("{} {}", go_param_name(&cfg_param.name), final_type));
    }
    let param_sig = if params.is_empty() {
        String::new()
    } else {
        params.join(", ")
    };

    out.push_str(&crate::backends::go::template_env::render(
        "service_configurator_comment.jinja",
        crate::alef_context! {
            cfg_method_pascal => &cfg_method_pascal,
            cfg_name => &cfg.name,
        },
    ));
    if !cfg.doc.is_empty() {
        out.push_str(&go_doc_block(&cfg.doc));
    }

    out.push_str(&crate::backends::go::template_env::render(
        "service_method_header.jinja",
        crate::alef_context! {
            service_name => service_name,
            method_name => &cfg_method_pascal,
            params => &param_sig,
            return_sig => " error",
            closed_return => "\t\treturn errors.New(\"service is closed\")\n",
        },
    ));

    let mut cfg_args = Vec::new();
    let mut preprocessing = String::new();

    cfg_args.push(crate::alef_context! {
        expr => "s.owner",
    });

    for cfg_param in &cfg.params {
        let (pre, expr) = service_c_arg_expr_with_marshal(&cfg_param.name, &cfg_param.ty, api, ffi_prefix);
        preprocessing.push_str(&pre);
        cfg_args.push(crate::alef_context! {
            expr => expr,
        });
    }

    out.push_str(&enum_param_setup(cfg.params.iter(), api, ffi_prefix, Some("")));
    out.push_str(&preprocessing);

    out.push_str(&crate::backends::go::template_env::render(
        "service_configurator_call.jinja",
        crate::alef_context! {
            symbol => c_symbols::service_method_symbol(ffi_prefix, service_name, &cfg.name),
            service_name => service_name,
            args => cfg_args,
        },
    ));
}

/// Generate an entrypoint method for one entrypoint.
fn gen_entrypoint_method(
    out: &mut String,
    service: &ServiceDef,
    ep: &crate::core::ir::EntrypointDef,
    api: &ApiSurface,
    ffi_prefix: &str,
) {
    use crate::core::ir::EntrypointKind;
    if matches!(ep.kind, EntrypointKind::Finalize) && !entrypoint_return_representable(ep, api) {
        return;
    }
    let service_name = &service.name;
    let ep_method = &ep.method;
    let ep_method_pascal = ep_method.to_upper_camel_case();

    let mut params = vec![];
    for ep_param in &ep.params {
        let go_type = typeref_to_go_type(&ep_param.ty);
        params.push(format!("{} {}", go_param_name(&ep_param.name), go_type));
    }
    let param_sig = if params.is_empty() {
        String::new()
    } else {
        params.join(", ")
    };

    let opaque_return = match &ep.return_type {
        TypeRef::Named(n) if api.types.iter().any(|t| t.name == *n) => Some(go_type_name(n)),
        _ => None,
    };
    let has_err = ep.error_type.is_some();
    let return_sig = match (&opaque_return, has_err) {
        (Some(t), true) => format!(" (*{t}, error)"),
        (Some(t), false) => format!(" *{t}"),
        (None, true) => " error".to_owned(),
        (None, false) => String::new(),
    };

    out.push_str(&crate::backends::go::template_env::render(
        "service_entrypoint_comment.jinja",
        crate::alef_context! {
            ep_method_pascal => &ep_method_pascal,
            ep_method => ep_method,
        },
    ));
    if !ep.doc.is_empty() {
        out.push_str(&go_doc_block(&ep.doc));
    }

    let closed_return = match (&opaque_return, has_err) {
        (Some(_), true) => "\t\treturn nil, errors.New(\"service is closed\")\n",
        (Some(_), false) => "\t\treturn nil\n",
        (None, true) => "\t\treturn errors.New(\"service is closed\")\n",
        (None, false) => "\t\tpanic(\"service is closed\")\n",
    };
    out.push_str(&crate::backends::go::template_env::render(
        "service_method_header.jinja",
        crate::alef_context! {
            service_name => service_name,
            method_name => &ep_method_pascal,
            params => &param_sig,
            return_sig => &return_sig,
            closed_return => closed_return,
        },
    ));

    let fail = has_err.then_some(if opaque_return.is_some() { "nil, " } else { "" });
    out.push_str(&enum_param_setup(ep.params.iter(), api, ffi_prefix, fail));

    let capture = if opaque_return.is_some() || has_err {
        "ret := "
    } else {
        ""
    };
    out.push_str(&crate::backends::go::template_env::render(
        "service_entrypoint_call_header.jinja",
        crate::alef_context! {
            capture => capture,
            symbol => c_symbols::service_entrypoint_symbol(ffi_prefix, service_name, ep_method),
            service_name => service_name,
        },
    ));
    for ep_param in &ep.params {
        let expr = service_c_arg_expr(&ep_param.name, &ep_param.ty, api);
        emit_service_call_arg(out, &expr);
    }
    out.push_str("\t)\n");

    match (&opaque_return, has_err) {
        (Some(t), true) => {
            out.push_str(&crate::backends::go::template_env::render(
                "service_entrypoint_return_opaque_err.jinja",
                crate::alef_context! {
                    ep_method => ep_method,
                    return_type => t,
                },
            ));
        }
        (Some(t), false) => {
            out.push_str(&crate::backends::go::template_env::render(
                "service_entrypoint_return_opaque.jinja",
                crate::alef_context! {
                    return_type => t,
                },
            ));
        }
        (None, true) => {
            out.push_str(&crate::backends::go::template_env::render(
                "service_entrypoint_return_err.jinja",
                crate::alef_context! {
                    ep_method => ep_method,
                },
            ));
        }
        (None, false) => {}
    }

    out.push_str("}\n\n");
}

/// Generate all service-API files for the Go backend.
///
/// Returns one `GeneratedFile` when services are present:
/// - `{output_dir}/service.go` — Go service wrapper
pub fn generate(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    pkg_name: &str,
    ffi_prefix: &str,
) -> anyhow::Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(vec![]);
    }

    let output_dir = {
        let mut d =
            crate::core::config::resolve_output_dir(config.output_paths.get("go"), &config.name, "packages/go/");
        if !d.ends_with('/') {
            d.push('/');
        }
        d
    };

    let service_go = gen_service_go(api, config, pkg_name, ffi_prefix);

    Ok(vec![GeneratedFile {
        path: PathBuf::from(&output_dir).join("service.go"),
        content: service_go,
        generated_header: true,
    }])
}

mod params;
mod start_background;

#[cfg(test)]
mod tests;
