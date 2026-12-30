//! Service-API codegen for the Swift backend (bridge-based via swift-bridge 0.1.59).
//!
//! Generates two outputs per [`ServiceDef`] with non-empty registrations:
//!
//! 1. **Rust extern "Rust" declarations** — added to the `#[swift_bridge::bridge] mod ffi`
//!    block in `packages/swift/rust/src/lib.rs`:
//!    - `extern "Rust" { type <ServiceName>; }` — opaque type declaration
//!    - `extern "Rust" { #[swift_bridge(init)] fn new(...) -> <ServiceName>; }`
//!    - `extern "Rust" { fn <configurator>(...); }` per configurator
//!    - `extern "Rust" { fn <register>_via_callback(..., ctx: *mut c_void, callback: extern "C" fn(...) -> *mut u8) -> i32; }`
//!      per registration (C-callback shim)
//!    - `extern "Rust" { fn <run>(...) -> Result<(), String>; }` per entrypoint (blocking, not async)
//!
//! 2. **Swift wrapper class** at `Sources/<ModuleName>/<ServiceName>.swift`:
//!    - Public class wrapping the swift-bridge opaque type
//!    - Idiomatic Swift methods for constructor, configurators, registration (with closure boxing), and entrypoints
//!    - Handler boxes (reference type) to cross closures via C context pointers
//!    - @convention(c) trampolines for C callback interop

use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{ApiSurface, HandlerContractDef, RegistrationDef, ServiceDef, TypeRef};
use heck::{ToLowerCamelCase, ToSnakeCase};
use std::collections::BTreeSet;
use std::path::PathBuf;

mod configurator;

pub(crate) use configurator::configurator_context;

fn find_contract<'a>(api: &'a ApiSurface, trait_name: &str) -> Option<&'a HandlerContractDef> {
    api.handler_contracts
        .iter()
        .find(|contract| contract.trait_name == trait_name)
}

/// Format a multi-line Rust doc as a Swift `///` block at the given column
/// indent. Every non-blank line is prefixed with `/// `; blank lines stay as
/// bare `///` so paragraph breaks survive. Includes the trailing newline.
fn format_swift_comment(text: &str, indent: usize) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let pad = " ".repeat(indent);
    let mut out = String::new();
    for line in trimmed.lines() {
        if line.trim().is_empty() {
            out.push_str(&pad);
            out.push_str("///\n");
        } else {
            out.push_str(&pad);
            out.push_str("/// ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Whether an entrypoint's return type can be represented over the C ABI as a function return.
///
/// Unit/primitive/string/bytes map to a status code or scalar; a `Named` type is representable only
/// when this surface wraps it (so it can cross as an opaque handle). Anything else is not representable.
///
/// Also rejects entrypoints whose source method was sanitized — the IR sanitizer maps unknown
/// foreign return types (e.g. `axum::Router`) to `TypeRef::String`, which would otherwise pass
/// the surface check but produce a bridge signature that doesn't match the real Rust method.
fn entrypoint_return_representable(
    ep: &crate::core::ir::EntrypointDef,
    service: &ServiceDef,
    api: &ApiSurface,
) -> bool {
    if let Some(svc_type) = api.types.iter().find(|t| t.name == service.name)
        && let Some(method) = svc_type.methods.iter().find(|m| m.name == ep.method)
        && method.sanitized
    {
        return false;
    }
    match &ep.return_type {
        TypeRef::Unit | TypeRef::String | TypeRef::Char | TypeRef::Primitive(_) | TypeRef::Bytes => true,
        TypeRef::Named(n) => api.types.iter().any(|t| t.name == *n),
        _ => false,
    }
}

/// Map a `TypeRef` to a Swift type string for function parameters.
fn typeref_to_swift_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "String".to_owned(),
        TypeRef::Char => "Character".to_owned(),
        TypeRef::Primitive(p) => {
            use crate::core::ir::PrimitiveType;
            match p {
                PrimitiveType::Bool => "Bool".to_owned(),
                PrimitiveType::U8 => "UInt8".to_owned(),
                PrimitiveType::U16 => "UInt16".to_owned(),
                PrimitiveType::U32 => "UInt32".to_owned(),
                PrimitiveType::U64 => "UInt64".to_owned(),
                PrimitiveType::I8 => "Int8".to_owned(),
                PrimitiveType::I16 => "Int16".to_owned(),
                PrimitiveType::I32 => "Int32".to_owned(),
                PrimitiveType::I64 => "Int64".to_owned(),
                PrimitiveType::F32 => "Float".to_owned(),
                PrimitiveType::F64 => "Double".to_owned(),
                PrimitiveType::Usize => "UInt".to_owned(),
                PrimitiveType::Isize => "Int".to_owned(),
            }
        }
        TypeRef::Bytes => "Data".to_owned(),
        TypeRef::Unit => "Void".to_owned(),
        TypeRef::Named(n) => n.clone(),
        _ => "String".to_owned(),
    }
}

/// Map TypeRef to a Rust FFI type string.
fn typeref_to_rust_ffi_type(ty: &TypeRef) -> String {
    match ty {
        TypeRef::String => "String".to_owned(),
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
        TypeRef::Named(n) => n.clone(),
        _ => "String".to_owned(),
    }
}

/// Collect unique wrapper-constructor extern declarations from all registration variants.
///
/// For each `WrapperConstructorCall` on a `RegistrationVariant` (e.g. `RouteBuilder::new(method, path)`),
/// this emits an extern "Rust" free function declaration like:
///   `fn route_builder_new(method: &Method, path: String) -> RouteBuilder`
///
/// This is needed because swift-bridge represents enums as opaque classes (not mirrored Swift enums),
/// so `Method.Get` is invalid Swift syntax. Instead, the variant shorthand methods call
/// `routeBuilderNew(try methodFromJson("\"Get\""), path)` and delegate to the base registration.
///
/// Returns a deduplicated list of minijinja context values for the template.
fn collect_wrapper_constructor_externs(service: &ServiceDef) -> Vec<minijinja::Value> {
    use crate::core::ir::WrapperConstructorArg;
    use std::collections::HashSet;

    let mut seen: HashSet<String> = HashSet::new();
    let mut result: Vec<minijinja::Value> = Vec::new();

    for reg in &service.registrations {
        for variant in &reg.variants {
            let Some(wc) = &variant.wrapper_call else { continue };
            let fn_snake = format!("{}_new", wc.wrapper_type_name.to_snake_case());
            if !seen.insert(fn_snake.clone()) {
                continue;
            }
            let fn_camel = fn_snake.to_lower_camel_case();

            let args: Vec<minijinja::Value> = wc
                .args
                .iter()
                .map(|arg| match arg {
                    WrapperConstructorArg::Fixed { param_name, value_expr } => {
                        let rust_type = if let Some(last_colon) = value_expr.rfind("::") {
                            if let Some(second_colon) = value_expr[..last_colon].rfind("::") {
                                value_expr[second_colon + 2..last_colon].to_string()
                            } else {
                                value_expr[..last_colon].to_string()
                            }
                        } else {
                            value_expr.clone()
                        };
                        crate::alef_context! {
                            name => param_name,
                            rust_type => format!("&{rust_type}"),
                        }
                    }
                    WrapperConstructorArg::Free { param } => {
                        let rust_type = typeref_to_rust_ffi_type(&param.ty);
                        crate::alef_context! {
                            name => &param.name,
                            rust_type => rust_type,
                        }
                    }
                })
                .collect();

            // Raw-pointer accessor so Swift can hand the opaque wrapper's heap
            // address across the plain `extern "C"` callback-registration boundary
            // (see rust_extern_c_register_via_callback.rs.jinja), mirroring the
            // `{{ service_camel }}RawPtr` shim already used for the service type.
            let raw_ptr_fn_snake = format!("{}_raw_ptr", wc.wrapper_type_name.to_snake_case());
            let raw_ptr_swift_name = format!("{}RawPtr", wc.wrapper_type_name.to_snake_case().to_lower_camel_case());

            result.push(crate::alef_context! {
                fn_snake => &fn_snake,
                fn_camel => fn_camel,
                wrapper_type_name => &wc.wrapper_type_name,
                wrapper_type_path => &wc.wrapper_type_path,
                constructor_method => &wc.constructor_method,
                args => args,
                raw_ptr_fn_snake => &raw_ptr_fn_snake,
                raw_ptr_swift_name => &raw_ptr_swift_name,
            });
        }
    }

    result
}

/// The types registrations take as metadata that Swift hands to the registration function by
/// address, beyond those a wrapper constructor already exposes a raw pointer for.
pub(crate) fn metadata_handle_types(service: &ServiceDef) -> BTreeSet<&str> {
    let constructed: BTreeSet<&str> = service
        .registrations
        .iter()
        .flat_map(|registration| &registration.variants)
        .filter_map(|variant| variant.wrapper_call.as_ref())
        .map(|constructor| constructor.wrapper_type_name.as_str())
        .collect();
    service
        .registrations
        .iter()
        .flat_map(|registration| &registration.metadata_params)
        .filter_map(|param| match &param.ty {
            TypeRef::Named(name) if !constructed.contains(name.as_str()) => Some(name.as_str()),
            _ => None,
        })
        .collect()
}

/// Generate Rust extern "Rust" declarations for a service (INSIDE the bridge module).
/// These are appended to the `#[swift_bridge::bridge] mod ffi { ... }` block in lib.rs.
/// Registration callbacks are excluded — they go outside the bridge via `generate_rust_callback_c_functions`.
///
/// Split into TWO blocks to work around swift-bridge 0.1.59 parse error ("expected path"):
/// Block 1: Type declaration + constructor
/// Block 2: Instance methods (configurators, entrypoints) using `associated_to` attribute
fn gen_service_rust_extern_blocks(service: &ServiceDef, api: &ApiSurface) -> String {
    let configurators: Vec<minijinja::Value> = service
        .configurators
        .iter()
        .filter_map(|config| configurator_context(config, api))
        .collect();

    let entrypoints: Vec<minijinja::Value> = service
        .entrypoints
        .iter()
        // ~keep Only `run` entrypoints have a free-function shim (see
        // `rust_service_app_free_fns.rs.jinja`). A `finalize` entrypoint consumes the
        // builder (`App::into_router(self)`) and returns a host type no `&mut` shim can
        // produce, so declaring it here emits an extern with no matching impl. ~keep
        .filter(|ep| {
            matches!(ep.kind, crate::core::ir::EntrypointKind::Run)
                && entrypoint_return_representable(ep, service, api)
        })
        .map(|ep| {
            let ep_snake = ep.method.to_snake_case();
            let ep_camel = ep_snake.to_lower_camel_case();
            let params: Vec<minijinja::Value> = ep
                .params
                .iter()
                .map(|p| {
                    crate::alef_context! {
                        name => &p.name,
                        rust_type => typeref_to_rust_ffi_type(&p.ty),
                    }
                })
                .collect();

            let return_type = match &ep.return_type {
                TypeRef::Unit => {
                    if ep.error_type.is_some() {
                        "String".to_owned()
                    } else {
                        "()".to_owned()
                    }
                }
                TypeRef::String => "String".to_owned(),
                _ => "String".to_owned(),
            };

            crate::alef_context! {
                snake => &ep_snake,
                camel => &ep_camel,
                params => params,
                return_type => return_type,
            }
        })
        .collect();

    let mut out = crate::backends::swift::template_env::render(
        "rust_extern_service_type_and_constructor.rs.jinja",
        crate::alef_context! {
            service_name => &service.name,
        },
    );

    let service_snake = service.name.to_snake_case();
    let service_camel = service_snake.to_lower_camel_case();

    let wrapper_constructors = collect_wrapper_constructor_externs(service);

    out.push_str(&crate::backends::swift::template_env::render(
        "rust_extern_service_methods.rs.jinja",
        crate::alef_context! {
            service_name => &service.name,
            service_snake => &service_snake,
            service_camel => &service_camel,
            configurators => configurators,
            entrypoints => entrypoints,
            wrapper_constructors => wrapper_constructors,
            handle_types => metadata_handle_types(service)
                .into_iter()
                .map(|name| {
                    let fn_snake = format!("{}_raw_ptr", name.to_snake_case());
                    let swift_name = format!("{}RawPtr", name.to_snake_case().to_lower_camel_case());
                    crate::alef_context! { name => name, fn_snake => fn_snake, swift_name => swift_name }
                })
                .collect::<Vec<_>>(),
        },
    ));

    out
}

/// Generate plain C functions for callback registration (OUTSIDE the bridge module).
/// These are emitted after the `#[swift_bridge::bridge] mod ffi { ... }` block closes.
fn gen_rust_callback_c_functions_for_service(api: &ApiSurface, service: &ServiceDef) -> String {
    let mut out = String::new();
    let source_crate = api.crate_name.replace('-', "_");
    let service_snake = service.name.to_snake_case();

    for reg in &service.registrations {
        let reg_snake = reg.method.to_snake_case();
        let trait_path = contract_trait_path(api, &reg.callback_contract, &source_crate);
        let metadata_params: Vec<minijinja::Value> = reg
            .metadata_params
            .iter()
            .map(|mp| {
                let is_opaque_wrapper = matches!(&mp.ty, TypeRef::Named(_));
                crate::alef_context! {
                    name => &mp.name,
                    rust_type => typeref_to_rust_ffi_type(&mp.ty),
                    is_opaque_wrapper => is_opaque_wrapper,
                }
            })
            .collect();

        out.push_str(&crate::backends::swift::template_env::render(
            "rust_extern_c_register_via_callback.rs.jinja",
            crate::alef_context! {
                service_snake => &service_snake,
                reg_snake => &reg_snake,
                method_name => &reg.method,
                service_name => &service.name,
                handler_name => callback_handler_name(&reg.callback_contract),
                trait_path => &trait_path,
                fallible => reg.error_type.is_some(),
                metadata_params => metadata_params,
            },
        ));
    }

    out
}

fn callback_handler_name(contract: &str) -> String {
    format!("Swift{contract}Handler")
}

fn contract_trait_path(api: &ApiSurface, contract: &str, source_crate: &str) -> String {
    match find_contract(api, contract) {
        Some(c) if !c.rust_path.is_empty() => c.rust_path.clone(),
        Some(c) => format!("{source_crate}::{}", c.trait_name),
        None => format!("{source_crate}::{contract}"),
    }
}

/// The handler that adapts a Swift C callback to one contract trait.
fn gen_callback_handler(api: &ApiSurface, contract_name: &str) -> String {
    let source_crate = api.crate_name.replace('-', "_");
    let contract = find_contract(api, contract_name);
    let request_path = contract
        .and_then(|c| c.wire_request_type.as_deref())
        .map(|name| qualify_rust_type(name, &source_crate))
        .unwrap_or_else(|| "serde_json::Value".to_string());
    let response_path = contract
        .and_then(|c| c.wire_response_type.as_deref())
        .map(|name| qualify_rust_type(name, &source_crate))
        .unwrap_or_else(|| "serde_json::Value".to_string());
    let output_type = contract
        .and_then(|c| c.dispatch_return_type.as_deref())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Result<{response_path}, Box<dyn std::error::Error + Send + Sync>>"));
    let response_adapter = contract
        .and_then(|c| c.response_adapter.as_deref())
        .map(|adapter| format!("{adapter}(outcome)"))
        .unwrap_or_else(|| "outcome".to_string());
    let extra_params: String = contract
        .map(|c| c.dispatch_extra_params.iter().map(|p| format!(", {p}")).collect())
        .unwrap_or_default();

    crate::backends::swift::template_env::render(
        "rust_extern_c_callback_handler.rs.jinja",
        crate::alef_context! {
            handler_name => callback_handler_name(contract_name),
            trait_path => contract_trait_path(api, contract_name, &source_crate),
            dispatch_name => contract.map(|c| c.dispatch.name.as_str()).unwrap_or("call"),
            extra_params => extra_params,
            wire_name => contract.and_then(|c| c.wire_param_name.as_deref()).unwrap_or("request"),
            request_path => request_path,
            response_path => response_path,
            output_type => output_type,
            response_adapter => response_adapter,
        },
    )
}

/// Generate the idiomatic Swift service class (`Service.swift`).
///
/// Produces a Swift class that wraps the swift-bridge opaque type and exposes:
/// - A constructor that calls the swift-bridge `_new` function
/// - Configurator methods that chain (return self)
/// - Registration methods that accept Swift closures and wrap them via @convention(c) trampolines
/// - A `run(...)` method that calls the swift-bridge entrypoint
pub(super) fn gen_service_swift(api: &ApiSurface, service: &ServiceDef, config: &ResolvedCrateConfig) -> String {
    let mut out = String::new();

    let class_name = &service.name;
    let service_snake = class_name.to_snake_case();
    let service_camel = service_snake.to_lower_camel_case();

    // Which named types this backend emits as first-class Codable structs, and therefore which
    // carry the `intoRust()` shim a wrapper-option parameter has to go through. Computed from
    // the same function the DTO emitter uses, so the two cannot disagree about a type. ~keep
    let first_class_dto_names =
        super::dto::compute_first_class_dto_names(api, &super::effective_exclude_types(config, api));

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_file_header.swift.jinja",
        minijinja::Value::from(()),
    ));
    out.push_str("import RustBridge\n\n");

    out.push_str(
        "/// Errors thrown by service wrapper methods.\n\
         public enum ServiceError: Error {\n\
         \x20\x20\x20\x20/// The service handle was already consumed or never initialised.\n\
         \x20\x20\x20\x20case invalidHandle\n\
         \x20\x20\x20\x20/// The service rejected a registration, with the given message.\n\
         \x20\x20\x20\x20case registrationFailed(String)\n\
         \x20\x20\x20\x20/// The service runtime returned the given error envelope.\n\
         \x20\x20\x20\x20case runtime(String)\n\
         }\n\n",
    );

    for reg in &service.registrations {
        let reg_snake = reg.method.to_snake_case();
        let metadata_params: Vec<minijinja::Value> = reg
            .metadata_params
            .iter()
            .map(|mp| {
                let swift_ty = typeref_to_swift_type(&mp.ty);
                let is_opaque_wrapper = matches!(&mp.ty, TypeRef::Named(_));
                let bridge_ty = match &mp.ty {
                    TypeRef::Named(n) => format!("RustBridge.{n}"),
                    _ => swift_ty.clone(),
                };
                let raw_ptr_swift_name = match &mp.ty {
                    TypeRef::Named(n) => format!("{}RawPtr", n.to_snake_case().to_lower_camel_case()),
                    _ => String::new(),
                };
                crate::alef_context! {
                    name => &mp.name,
                    swift_type => bridge_ty,
                    is_opaque_wrapper => is_opaque_wrapper,
                    raw_ptr_swift_name => raw_ptr_swift_name,
                }
            })
            .collect();

        out.push_str(&crate::backends::swift::template_env::render(
            "swift_silgen_callback.swift.jinja",
            crate::alef_context! {
                service_snake => &service_snake,
                reg_snake => &reg_snake,
                metadata_params => metadata_params,
            },
        ));
    }

    let doc = if !service.doc.is_empty() {
        format_swift_comment(&service.doc, 0)
    } else {
        String::new()
    };
    out.push_str(&crate::backends::swift::template_env::render(
        "swift_class_header.swift.jinja",
        crate::alef_context! {
            class_name => class_name,
            doc => &doc,
        },
    ));

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_init.swift.jinja",
        crate::alef_context! {
            service_snake => &service_snake,
            service_camel => &service_camel,
            service_name => class_name,
        },
    ));

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_deinit.swift.jinja",
        minijinja::Value::from(()),
    ));

    for config in &service.configurators {
        let Some(context) = configurator_context(config, api) else {
            continue;
        };
        let doc = format_swift_comment(&config.doc, 4);
        out.push_str(&crate::backends::swift::template_env::render(
            "swift_configurator.swift.jinja",
            crate::alef_context! { doc => &doc, config => context },
        ));
    }

    for reg in &service.registrations {
        gen_registration_method(&mut out, service, reg, api, &service_snake, &first_class_dto_names);
    }

    for ep in &service.entrypoints {
        if !matches!(ep.kind, crate::core::ir::EntrypointKind::Run)
            || !entrypoint_return_representable(ep, service, api)
        {
            continue;
        }
        gen_entrypoint_method(&mut out, service, ep, &service_snake);
    }

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_class_footer.swift.jinja",
        minijinja::Value::from(()),
    ));

    out
}

fn gen_registration_method(
    out: &mut String,
    _service: &ServiceDef,
    reg: &RegistrationDef,
    _api: &ApiSurface,
    service_snake: &str,
    first_class_dto_names: &std::collections::HashSet<String>,
) {
    let method_name = &reg.method;
    let method_camel = method_name.to_lower_camel_case();

    let meta_params: Vec<String> = reg
        .metadata_params
        .iter()
        .map(|p| {
            let swift_type = match &p.ty {
                TypeRef::Named(n) => format!("RustBridge.{n}"),
                _ => typeref_to_swift_type(&p.ty),
            };
            format!("{}: {}", p.name, swift_type)
        })
        .collect();

    let meta_sig = meta_params.join(", ");

    let doc = if !reg.doc.is_empty() {
        format_swift_comment(&reg.doc, 4)
    } else {
        String::new()
    };

    let metadata_params: Vec<minijinja::Value> = reg
        .metadata_params
        .iter()
        .map(|mp| {
            let is_opaque_wrapper = matches!(&mp.ty, TypeRef::Named(_));
            let raw_ptr_swift_name = match &mp.ty {
                TypeRef::Named(n) => format!("{}RawPtr", n.to_snake_case().to_lower_camel_case()),
                _ => String::new(),
            };
            crate::alef_context! {
                name => &mp.name,
                is_opaque_wrapper => is_opaque_wrapper,
                raw_ptr_swift_name => raw_ptr_swift_name,
            }
        })
        .collect();

    let service_camel = service_snake.to_lower_camel_case();
    out.push_str(&crate::backends::swift::template_env::render(
        "swift_registration.swift.jinja",
        crate::alef_context! {
            doc => &doc,
            method_camel => &method_camel,
            meta_params => &meta_sig,
            service_snake => service_snake,
            service_camel => &service_camel,
            method_name => method_name,
            metadata_params => metadata_params,
        },
    ));

    for variant in &reg.variants {
        gen_registration_variant(out, service_snake, reg, variant, first_class_dto_names);
    }
}

fn gen_registration_variant(
    out: &mut String,
    service_snake: &str,
    reg: &RegistrationDef,
    variant: &crate::core::ir::RegistrationVariant,
    first_class_dto_names: &std::collections::HashSet<String>,
) {
    use crate::core::ir::WrapperConstructorArg;

    let variant_name = &variant.name;
    let service_camel = service_snake.to_lower_camel_case();

    let signature_params: Vec<minijinja::Value> = variant
        .signature_params
        .iter()
        .map(|p| {
            let swift_type = match &p.ty {
                TypeRef::Named(n) => format!("RustBridge.{n}"),
                _ => typeref_to_swift_type(&p.ty),
            };
            crate::alef_context! {
                name => &p.name,
                swift_type => swift_type,
            }
        })
        .collect();

    let doc = if let Some(doc_str) = &variant.doc {
        format_swift_comment(doc_str, 4)
    } else {
        let default_doc = format!("Shortcut for `{}`.", reg.method);
        format_swift_comment(&default_doc, 4)
    };

    if let Some(wrapper_call) = &variant.wrapper_call {
        let factory_fn_camel = format!("{}_new", wrapper_call.wrapper_type_name.to_snake_case()).to_lower_camel_case();
        let factory_args: Vec<String> = wrapper_call
            .args
            .iter()
            .map(|arg| match arg {
                WrapperConstructorArg::Fixed {
                    param_name: _,
                    value_expr,
                } => {
                    if let Some(last_colon) = value_expr.rfind("::") {
                        let variant_str = &value_expr[last_colon + 2..];
                        if let Some(second_colon) = value_expr[..last_colon].rfind("::") {
                            let type_name = &value_expr[second_colon + 2..last_colon];
                            let factory_name = format!(
                                "{}FromJson",
                                type_name
                                    .chars()
                                    .next()
                                    .map(|c| c.to_lowercase().to_string())
                                    .unwrap_or_default()
                                    + &type_name[1..]
                            );
                            format!("try {factory_name}(\"\\\"{variant_str}\\\"\")")
                        } else {
                            format!("\"{variant_str}\"")
                        }
                    } else {
                        value_expr.clone()
                    }
                }
                WrapperConstructorArg::Free { param } => param.name.clone(),
            })
            .collect();
        let factory_args_str = factory_args.join(", ");
        let base_param_name = &wrapper_call.metadata_param;
        let base_method_camel = reg.method.to_lower_camel_case();

        // Optional builder-chained metadata (`wrapper_options` in alef.toml). The parameter is
        // typed with the *ergonomic* Swift name rather than the `RustBridge.`-qualified one the
        // constructor's free args use: a caller outside this module can only name the ergonomic
        // type, because `RustBridge` is a target of the generated package and not one of its
        // products. First-class DTOs therefore convert through their `intoRust()` shim; a type
        // that is only a typealias over the bridge class is already the bridge type and passes
        // straight through. ~keep
        let options: Vec<minijinja::Value> = wrapper_call
            .options
            .iter()
            .map(|option| {
                let param_name = option.name.to_lower_camel_case();
                let swift_type = match &option.ty {
                    TypeRef::Named(name) => name.clone(),
                    other => typeref_to_swift_type(other),
                };
                let needs_into_rust =
                    matches!(&option.ty, TypeRef::Named(name) if first_class_dto_names.contains(name));
                let into_rust_expr = if needs_into_rust {
                    format!("try {param_name}.intoRust()")
                } else {
                    param_name.clone()
                };
                let bridge_fn_camel = format!("{}_{}", wrapper_call.wrapper_type_name.to_snake_case(), option.method)
                    .to_lower_camel_case();
                crate::alef_context! {
                    name => param_name,
                    swift_type => swift_type,
                    bridge_fn_camel => bridge_fn_camel,
                    into_rust_expr => into_rust_expr,
                }
            })
            .collect();

        out.push_str(&crate::backends::swift::template_env::render(
            "swift_registration_variant_delegate.swift.jinja",
            crate::alef_context! {
                doc => &doc,
                variant_name => variant_name,
                signature_params => signature_params,
                factory_fn_camel => factory_fn_camel,
                factory_args_str => factory_args_str,
                wrapper_type_name => &wrapper_call.wrapper_type_name,
                base_param_name => base_param_name,
                base_method_camel => base_method_camel,
                options => options,
            },
        ));
    } else {
        let wrapper_call_args: Vec<minijinja::Value> = variant
            .signature_params
            .iter()
            .map(|p| {
                let is_opaque_wrapper = matches!(&p.ty, TypeRef::Named(_));
                let raw_ptr_swift_name = match &p.ty {
                    TypeRef::Named(n) => format!("{}RawPtr", n.to_snake_case().to_lower_camel_case()),
                    _ => String::new(),
                };
                crate::alef_context! {
                    name => &p.name,
                    is_opaque_wrapper => is_opaque_wrapper,
                    raw_ptr_swift_name => raw_ptr_swift_name,
                }
            })
            .collect();

        out.push_str(&crate::backends::swift::template_env::render(
            "swift_registration_variant.swift.jinja",
            crate::alef_context! {
                doc => &doc,
                variant_name => variant_name,
                signature_params => signature_params,
                service_snake => service_snake,
                service_camel => &service_camel,
                base_method_name => &reg.method,
                wrapper_call_args => wrapper_call_args,
            },
        ));
    }
}

fn gen_entrypoint_method(
    out: &mut String,
    _service: &ServiceDef,
    ep: &crate::core::ir::EntrypointDef,
    service_snake: &str,
) {
    let ep_method = &ep.method;
    let ep_camel = ep_method.to_lower_camel_case();

    let doc = if !ep.doc.is_empty() {
        format_swift_comment(&ep.doc, 4)
    } else {
        String::new()
    };

    let params: Vec<String> = ep
        .params
        .iter()
        .map(|p| {
            let swift_type = typeref_to_swift_type(&p.ty);
            format!("{}: {}", p.name, swift_type)
        })
        .collect();

    let param_sig = if params.is_empty() {
        String::new()
    } else {
        params.join(", ")
    };

    let return_type = if ep.return_type == TypeRef::Unit {
        "Void".to_owned()
    } else {
        typeref_to_swift_type(&ep.return_type)
    };

    let throws_kw = if ep.error_type.is_some() { " throws" } else { "" };

    let ep_params: Vec<minijinja::Value> = ep
        .params
        .iter()
        .map(|p| {
            crate::alef_context! {
                name => &p.name,
            }
        })
        .collect();

    out.push_str(&crate::backends::swift::template_env::render(
        "swift_entrypoint.swift.jinja",
        crate::alef_context! {
            doc => &doc,
            ep_camel => &ep_camel,
            param_sig => &param_sig,
            throws_kw => throws_kw,
            return_type => &return_type,
            service_snake => service_snake,
            ep_method => ep_method,
            params => ep_params,
            has_error => ep.error_type.is_some(),
            has_return_value => ep.return_type != TypeRef::Unit,
        },
    ));
}

/// Generate all service-API files for the Swift backend.
///
/// Returns one `GeneratedFile` per service when services are present:
/// - `{output_dir}/Service.swift` — Swift service class
pub fn generate(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(vec![]);
    }

    let mut files = Vec::new();

    for service in &api.services {
        if service.registrations.is_empty() {
            continue;
        }

        let module_name = config.swift_module();
        let base_dir =
            crate::core::config::resolve_output_dir(config.output_paths.get("swift"), &config.name, "packages/swift");
        let base_path = PathBuf::from(&base_dir);

        let path = if config.explicit_output.swift.is_some() {
            base_path.join(format!("{}.swift", service.name))
        } else {
            base_path
                .join("Sources")
                .join(&module_name)
                .join(format!("{}.swift", service.name))
        };

        let content = gen_service_swift(api, service, config);

        files.push(GeneratedFile {
            path,
            content,
            generated_header: true,
        });
    }

    Ok(files)
}

/// Generate Rust extern "Rust" blocks for service-API declarations.
/// These are inserted into the swift-bridge bridge module in the rust crate.
pub fn generate_rust_extern_blocks(api: &ApiSurface) -> anyhow::Result<Vec<String>> {
    let mut blocks = Vec::new();

    for service in &api.services {
        if service.registrations.is_empty() {
            continue;
        }
        blocks.push(gen_service_rust_extern_blocks(service, api));
    }

    Ok(blocks)
}

/// Generate plain C functions for callback registration (OUTSIDE the bridge module).
/// These are emitted after the `#[swift_bridge::bridge] mod ffi { ... }` block closes in lib.rs.
pub fn generate_rust_callback_c_functions(api: &ApiSurface) -> anyhow::Result<Vec<String>> {
    let mut funcs = Vec::new();

    let mut contracts = std::collections::BTreeSet::new();
    for service in &api.services {
        if service.registrations.is_empty() {
            continue;
        }
        funcs.push(gen_rust_callback_c_functions_for_service(api, service));
        contracts.extend(service.registrations.iter().map(|reg| reg.callback_contract.as_str()));
    }
    funcs.extend(
        contracts
            .into_iter()
            .map(|contract| gen_callback_handler(api, contract)),
    );

    Ok(funcs)
}

fn qualify_rust_type(type_name: &str, source_crate: &str) -> String {
    if type_name.contains("::") {
        type_name.to_string()
    } else {
        format!("{source_crate}::{type_name}")
    }
}

#[cfg(test)]
mod tests;
