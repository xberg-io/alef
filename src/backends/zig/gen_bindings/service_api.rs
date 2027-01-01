//! Service-API codegen for the Zig backend.
//!
//! Generates Zig glue that wraps the C FFI contract emitted by the FFI backend.
//!
//! **`service.zig`** — Zig service wrapper with:
//! - A service struct with constructor and registration methods.
//! - Extern function declarations matching the C FFI contract.
//! - A host-side handler wrapper marshaling JSON between Zig and C.
//! - Run and finalize methods that call the C entrypoints.
//!
//! Ownership: The Zig service owns a pointer to the C opaque handle.
//! The C side maintains lifetime semantics; Zig calls free() on cleanup.
//! Error handling: JSON serialization/deserialization errors are propagated.

use super::functions::bool_c_arg;
use crate::core::backend::GeneratedFile;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{
    ApiSurface, EntrypointKind, HandlerContractDef, ParamDef, PrimitiveType, RegistrationDef, RegistrationVariant,
    ServiceDef, TypeRef,
};
use heck::ToSnakeCase;
use std::path::PathBuf;

/// Find the `HandlerContractDef` by trait name in the surface.
fn find_contract<'a>(api: &'a ApiSurface, trait_name: &str) -> Option<&'a HandlerContractDef> {
    api.handler_contracts.iter().find(|c| c.trait_name == trait_name)
}

/// Whether an entrypoint's return type can be represented over the C ABI as a function return.
/// Unit/primitive/string/bytes map to a status code or scalar; a `Named` type is representable only
/// when this surface wraps it (so it can cross as a `*{TypeName}` opaque). Anything else is not representable.
fn entrypoint_return_representable(ep: &crate::core::ir::EntrypointDef, api: &ApiSurface) -> bool {
    match &ep.return_type {
        TypeRef::Unit | TypeRef::String | TypeRef::Char | TypeRef::Primitive(_) | TypeRef::Bytes => true,
        TypeRef::Named(n) => api.types.iter().any(|t| t.name == *n),
        _ => false,
    }
}

/// Map a `TypeRef` to a Zig type string.
fn typeref_to_zig_type(ty: &TypeRef) -> String {
    match ty {
        // Text, a path, or the JSON text of a value, as the C ABI takes them.
        TypeRef::String | TypeRef::Char | TypeRef::Path | TypeRef::Json | TypeRef::Vec(_) | TypeRef::Map(_, _) => {
            "[*:0]const u8".to_owned()
        }
        TypeRef::Primitive(p) => match p {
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
        },
        TypeRef::Bytes => "[]const u8".to_owned(),
        TypeRef::Unit => "void".to_owned(),
        TypeRef::Named(n) => n.clone(),
        TypeRef::Duration => "u64".to_owned(),
        TypeRef::Optional(_) => "?*anyopaque".to_owned(),
    }
}

/// How one metadata or entrypoint parameter is declared in Zig and handed to the C entry point.
#[derive(Default)]
struct ServiceParams {
    decls: String,
    /// Statements that turn a parameter into its C form before the call.
    prelude: String,
    args: String,
}

/// Lower `params` as the main module does: an opaque type by its handle, a serializable struct from
/// its JSON text, an enum by its discriminant, and an optional scalar, text or byte slice as a Zig
/// optional.
fn service_params<'a>(
    params: impl Iterator<Item = &'a ParamDef>,
    api: &ApiSurface,
    prefix: &str,
    multiline: bool,
    failure: &str,
) -> ServiceParams {
    let mut out = ServiceParams::default();
    for param in params {
        let name = &param.name;
        let (zig_type, arg) = match &param.ty {
            TypeRef::Named(n) => match api.types.iter().find(|t| t.name == *n) {
                Some(ty) if ty.is_opaque || !ty.has_serde => (format!("*{n}"), format!("{name}._handle")),
                Some(_) => {
                    out.prelude.push_str(&crate::backends::zig::template_env::render(
                        "opaque_param_named_from_json.jinja",
                        crate::alef_context! {
                            indent => "        ",
                            name => name,
                            prefix => prefix,
                            snake => n.to_snake_case(),
                            json_error_return => format!("return {failure};"),
                        },
                    ));
                    ("[]const u8".to_owned(), format!("{name}_handle"))
                }
                None if api.enums.iter().any(|e| e.name == *n) => {
                    out.prelude.push_str(&crate::backends::zig::template_env::render(
                        "opaque_param_enum_i32.jinja",
                        crate::alef_context! { indent => "        ", name => name },
                    ));
                    (n.clone(), format!("{name}_i32"))
                }
                None => (n.clone(), name.clone()),
            },
            // An optional bool crosses as `i32`, with `-1` for `None`.
            TypeRef::Primitive(PrimitiveType::Bool) if param.optional => {
                ("?bool".to_owned(), bool_c_arg(param).expect("a bool parameter"))
            }
            // A byte slice crosses as a pointer and a length.
            TypeRef::Bytes if param.optional => (
                "?[]const u8".to_owned(),
                format!("if ({name}) |v| v.ptr else null,\n            if ({name}) |v| v.len else 0"),
            ),
            TypeRef::Bytes => (
                typeref_to_zig_type(&param.ty),
                format!("{name}.ptr,\n            {name}.len"),
            ),
            // An absent number is the value the FFI glue reads as `None`.
            ty @ (TypeRef::Primitive(_) | TypeRef::Duration) if param.optional => {
                let zig_type = typeref_to_zig_type(ty);
                let absent = match ty {
                    TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => "std.math.nan",
                    _ => "std.math.maxInt",
                };
                (format!("?{zig_type}"), format!("{name} orelse {absent}({zig_type})"))
            }
            ty if param.optional => (format!("?{}", typeref_to_zig_type(ty)), name.clone()),
            ty => (typeref_to_zig_type(ty), name.clone()),
        };
        let separator = if multiline { ",\n        " } else { ", " };
        out.decls.push_str(&format!("{separator}{name}: {zig_type}"));
        out.args.push_str(&format!(",\n            {arg}"));
    }
    out
}

/// The names `service.zig` takes from the module root: every type its signatures name, and the ABI
/// check its guarded entry points call.
fn root_imports(api: &ApiSurface, config: &ResolvedCrateConfig) -> Vec<String> {
    let mut names = std::collections::BTreeSet::new();
    for service in &api.services {
        let params = service
            .registrations
            .iter()
            .flat_map(|reg| {
                reg.metadata_params
                    .iter()
                    .chain(reg.variants.iter().flat_map(|variant| variant.signature_params.iter()))
            })
            .chain(service.entrypoints.iter().flat_map(|ep| ep.params.iter()));
        for param in params {
            let TypeRef::Named(n) = &param.ty else { continue };
            let opaque = api.types.iter().any(|t| t.name == *n && (t.is_opaque || !t.has_serde));
            if opaque || api.enums.iter().any(|e| e.name == *n) {
                names.insert(n.clone());
            }
        }
    }
    let mut imports: Vec<String> = names.into_iter().collect();
    if config.ffi_abi_version().is_some() {
        imports.push("checkAbiVersion".to_owned());
    }
    imports
}

/// Generate the Zig service wrapper module (`service.zig`).
///
/// For each service this emits:
/// - Extern declarations for the C FFI symbols (`_new`, `_free`, `_register_*`, `_ep_*`).
/// - A Zig `Service` struct with methods that call into C.
/// - Inline function wrappers for registration and run operations.
fn gen_service_zig(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    let prefix = config.ffi_prefix();
    let prefix_lower = prefix.to_lowercase();
    let mut out = String::new();

    out.push_str(crate::core::hash::SELF_MARKING_HEADER_LINE);
    out.push_str("\n\n");
    out.push_str("const std = @import(\"std\");\n");
    out.push_str("const c = @import(\"c\");\n");
    out.push_str(&crate::backends::zig::template_env::render(
        "service_imports.jinja",
        crate::alef_context! {
            module_name => config.name.replace('-', "_"),
            imports => root_imports(api, config),
        },
    ));
    out.push('\n');

    for service in &api.services {
        gen_service_struct(&mut out, service, api, &prefix, &prefix_lower);
    }

    out
}

/// Emit a Zig service struct and methods for one service.
fn gen_service_struct(out: &mut String, service: &ServiceDef, api: &ApiSurface, _prefix: &str, prefix_lower: &str) {
    let service_name = &service.name;
    let service_snake = service_name.to_snake_case();

    out.push_str(&crate::backends::zig::template_env::render(
        "service_struct_open.jinja",
        crate::alef_context! {
            service_name => service_name,
        },
    ));

    out.push_str(&crate::backends::zig::template_env::render(
        "service_init.jinja",
        crate::alef_context! {
            service_name => service_name,
            new_fn => format!("{prefix_lower}_{service_snake}_new"),
        },
    ));

    out.push_str(&crate::backends::zig::template_env::render(
        "service_deinit.jinja",
        crate::alef_context! {
            service_name => service_name,
            free_fn => format!("{prefix_lower}_{service_snake}_free"),
        },
    ));

    for reg in &service.registrations {
        gen_registration_method(out, service, reg, api, prefix_lower);
    }

    for ep in &service.entrypoints {
        gen_entrypoint_method(out, service, ep, api, prefix_lower);
    }

    out.push_str("};\n\n");
}

/// Emit a Zig registration method wrapper.
fn gen_registration_method(
    out: &mut String,
    service: &ServiceDef,
    reg: &RegistrationDef,
    api: &ApiSurface,
    prefix_lower: &str,
) {
    let service_snake = service.name.to_snake_case();
    let reg_method_snake = reg.method.to_snake_case();
    let service_name = &service.name;

    let _contract = find_contract(api, &reg.callback_contract).expect("contract not found");
    let params = service_params(reg.metadata_params.iter(), api, prefix_lower, true, "1");
    out.push_str(&crate::backends::zig::template_env::render(
        "service_registration_method.jinja",
        crate::alef_context! {
            doc => format!("Register a handler for method '{}'", reg.method),
            method_name => reg_method_snake,
            service_name => service_name,
            params_decl => params.decls,
            prelude => params.prelude,
            c_fn => format!("{prefix_lower}_{service_snake}_register_{reg_method_snake}"),
            args => params.args,
        },
    ));

    for variant in &reg.variants {
        gen_registration_variant_method(out, service, variant, reg, api, prefix_lower);
    }
}

/// Emit a Zig registration variant shortcut method.
fn gen_registration_variant_method(
    out: &mut String,
    service: &ServiceDef,
    variant: &RegistrationVariant,
    _reg: &RegistrationDef,
    api: &ApiSurface,
    prefix_lower: &str,
) {
    let service_name = &service.name;
    let service_snake = service.name.to_snake_case();
    let variant_name = &variant.name;

    let params = service_params(variant.signature_params.iter(), api, prefix_lower, true, "1");
    let default_doc = format!("Register a handler for {variant_name}");
    out.push_str(&crate::backends::zig::template_env::render(
        "service_registration_method.jinja",
        crate::alef_context! {
            doc => variant.doc.as_deref().unwrap_or(&default_doc),
            method_name => variant_name,
            service_name => service_name,
            params_decl => params.decls,
            prelude => params.prelude,
            c_fn => format!("{prefix_lower}_{service_snake}_{variant_name}"),
            args => params.args,
        },
    ));
}

/// Emit a Zig entrypoint method wrapper.
fn gen_entrypoint_method(
    out: &mut String,
    service: &ServiceDef,
    ep: &crate::core::ir::EntrypointDef,
    api: &ApiSurface,
    prefix_lower: &str,
) {
    if matches!(ep.kind, EntrypointKind::Finalize) && !entrypoint_return_representable(ep, api) {
        return;
    }

    let service_snake = service.name.to_snake_case();
    let ep_name_snake = ep.method.to_snake_case();
    let ep_method = &ep.method;
    let service_name = &service.name;

    let returns_opaque = matches!(&ep.return_type, TypeRef::Named(n) if api.types.iter().any(|t| t.name == *n));
    let return_type = if returns_opaque { "?*anyopaque" } else { "c_int" };

    let null_return = if returns_opaque { "null" } else { "1" };
    let params = service_params(ep.params.iter(), api, prefix_lower, false, null_return);
    out.push_str(&crate::backends::zig::template_env::render(
        "service_entrypoint_method.jinja",
        crate::alef_context! {
            ep_method => ep_method,
            method_name => ep_name_snake,
            service_name => service_name,
            params_decl => params.decls,
            prelude => params.prelude,
            return_type,
            null_return,
            returns_opaque,
            c_fn => format!("{prefix_lower}_{service_snake}_ep_{ep_name_snake}"),
            args => params.args,
        },
    ));
}

/// Generate all service-API files for the Zig backend.
///
/// Returns one `GeneratedFile` when services are present:
/// - `{output_dir}/{module}_service.zig`   — Zig service wrapper, re-exported as `service_api` by the
///   module root
pub fn generate(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(vec![]);
    }

    let module_name = config.name.replace('-', "_");
    let mut zig_code = gen_service_zig(api, config);
    if let Some(version) = config.ffi_abi_version() {
        zig_code = super::abi_guard::guard_entry_points(&zig_code, &config.ffi_prefix(), version);
    }

    let dir = crate::core::config::resolve_output_dir(None, &config.name, "packages/zig/src");
    let path = PathBuf::from(dir).join(format!("{}_service.zig", module_name));

    Ok(vec![GeneratedFile {
        path,
        content: zig_code,
        generated_header: true,
    }])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{
        EntrypointDef, EntrypointKind, HandlerContractDef, MethodDef, ParamDef, RegistrationDef, ServiceDef, TypeRef,
    };

    fn fixture_constructor() -> MethodDef {
        MethodDef {
            name: "new".to_owned(),
            params: vec![],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static: true,
            error_type: None,
            doc: "Create a new service owner.".to_owned(),
            receiver: None,
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    fn fixture_handler_contract() -> HandlerContractDef {
        HandlerContractDef {
            trait_name: "RequestHandler".to_owned(),
            rust_path: "my_crate::RequestHandler".to_owned(),
            dispatch: MethodDef {
                name: "handle".to_owned(),
                params: vec![ParamDef {
                    name: "req".to_owned(),
                    ty: TypeRef::Named("RequestData".to_owned()),
                    optional: false,
                    default: None,
                    ..ParamDef::default()
                }],
                return_type: TypeRef::Named("Response".to_owned()),
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: None,
                doc: "Handle a request.".to_owned(),
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                cfg: None,
                sanitized: false,
                trait_source: None,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
            optional_methods: vec![],
            wire_request_type: Some("RequestData".to_owned()),
            wire_response_type: Some("Response".to_owned()),
            dispatch_extra_params: vec![],
            wire_param_name: None,
            dispatch_return_type: None,
            response_adapter: None,
            doc: "Handler contract.".to_owned(),
        }
    }

    /// Construct a minimal but realistic [`ApiSurface`] that exercises:
    /// - A service with a constructor, one registration (bound to a handler contract),
    ///   and Run entrypoint.
    /// - One [`HandlerContractDef`] with wire request/response DTO names.
    fn make_fixture_surface() -> ApiSurface {
        let constructor = fixture_constructor();

        let registration = RegistrationDef {
            method: "add_handler".to_owned(),
            callback_param: "handler".to_owned(),
            callback_contract: "RequestHandler".to_owned(),
            metadata_params: vec![ParamDef {
                name: "path".to_owned(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                ..ParamDef::default()
            }],
            receiver: Some(crate::core::ir::ReceiverKind::RefMut),
            return_type: TypeRef::Unit,
            error_type: Some("HandlerError".to_owned()),
            doc: "Register a request handler.".to_owned(),
            variants: vec![],
            ..Default::default()
        };

        let run_entrypoint = EntrypointDef {
            method: "run".to_owned(),
            kind: EntrypointKind::Run,
            is_async: true,
            params: vec![ParamDef {
                name: "addr".to_owned(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                ..ParamDef::default()
            }],
            return_type: TypeRef::Unit,
            error_type: Some("IoError".to_owned()),
            doc: "Start the service.".to_owned(),
        };

        let handler_contract = fixture_handler_contract();

        ApiSurface {
            crate_name: "test_crate".to_owned(),
            version: "1.0.0".to_owned(),
            services: vec![ServiceDef {
                name: "TestService".to_owned(),
                rust_path: "my_crate::TestService".to_owned(),
                constructor,
                configurators: vec![],
                registrations: vec![registration],
                entrypoints: vec![run_entrypoint],
                doc: "Test service.".to_owned(),
                cfg: None,
            }],
            handler_contracts: vec![handler_contract],
            ..ApiSurface::default()
        }
    }

    #[test]
    fn test_gen_service_zig_produces_valid_zig() {
        let api = make_fixture_surface();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let zig = gen_service_zig(&api, &config);

        assert!(zig.contains("const std = @import(\"std\")"));
        assert!(zig.contains("const c = @import(\"c\")"));
        assert!(zig.contains("TestService"));
        assert!(zig.contains("pub fn init()"));
        assert!(
            zig.contains("pub fn deinit("),
            "Expected 'pub fn deinit(' but got:\n{}",
            zig
        );
    }

    #[test]
    fn test_service_struct_is_generated() {
        let api = make_fixture_surface();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let zig = gen_service_zig(&api, &config);

        assert!(zig.contains("pub const TestService = struct"));
        assert!(zig.contains("owner: u64"));
    }

    #[test]
    fn test_c_symbols_are_called_via_cimport() {
        let api = make_fixture_surface();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let zig = gen_service_zig(&api, &config);

        assert!(!zig.contains("extern \"C\" fn"));
        assert!(zig.contains("c.test_crate_test_service_new()"));
        assert!(zig.contains("c.test_crate_test_service_free("));
        assert!(zig.contains("c.test_crate_test_service_register_add_handler("));

        assert!(zig.contains("fn (*anyopaque, [*:0]const u8) callconv(.c) [*:0]u8"));
        assert!(zig.contains("response_free: *const fn ([*:0]u8) callconv(.c) void"));
        assert!(zig.contains("owner_handle,"));
    }

    #[test]
    fn test_registration_method_exists() {
        let api = make_fixture_surface();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let zig = gen_service_zig(&api, &config);

        assert!(zig.contains("pub fn add_handler("));
        assert!(zig.contains("self: *TestService"));
        assert!(zig.contains("callback: *const fn (*anyopaque, [*:0]const u8) callconv(.c) [*:0]u8"));
        assert!(zig.contains("response_free: *const fn ([*:0]u8) callconv(.c) void"));
    }

    #[test]
    fn test_metadata_parameters_included_in_registration() {
        let api = make_fixture_surface();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let zig = gen_service_zig(&api, &config);

        assert!(
            zig.contains("path: [*:0]const u8"),
            "Expected 'path: [*:0]const u8' but got:\n{}",
            zig
        );
    }

    #[test]
    fn test_entrypoint_method_exists() {
        let api = make_fixture_surface();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let zig = gen_service_zig(&api, &config);

        assert!(zig.contains("pub fn run("));
        assert!(zig.contains("addr: [*:0]const u8"));
    }

    #[test]
    fn test_generate_returns_one_file_for_non_empty_services() {
        let api = make_fixture_surface();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let files = generate(&api, &config).expect("generate should not fail");
        assert_eq!(files.len(), 1, "expected 1 generated file, got {}", files.len());

        let file = &files[0];
        assert!(file.path.to_string_lossy().ends_with("_service.zig"));
    }

    #[test]
    fn test_generate_returns_empty_for_no_services() {
        let surface = ApiSurface::default();
        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let files = generate(&surface, &config).expect("generate should not fail");
        assert!(files.is_empty(), "expected no files for surface without services");
    }

    #[test]
    fn test_registration_variants_emit_shortcut_methods() {
        let mut api = make_fixture_surface();

        if let Some(reg) = api.services[0].registrations.get_mut(0) {
            reg.variants.push(RegistrationVariant {
                name: "get".to_owned(),
                overrides: vec![],
                wrapper_call: None,
                signature_params: vec![ParamDef {
                    name: "path".to_owned(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    ..ParamDef::default()
                }],
                doc: Some("Register a GET handler.".to_owned()),
                style: Default::default(),
                ..Default::default()
            });
            reg.variants.push(RegistrationVariant {
                name: "post".to_owned(),
                overrides: vec![],
                wrapper_call: None,
                signature_params: vec![ParamDef {
                    name: "path".to_owned(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    ..ParamDef::default()
                }],
                doc: Some("Register a POST handler.".to_owned()),
                style: Default::default(),
                ..Default::default()
            });
        }

        let config = ResolvedCrateConfig {
            name: "test_crate".to_owned(),
            ..ResolvedCrateConfig::default()
        };

        let zig = gen_service_zig(&api, &config);

        assert!(zig.contains("pub fn get("), "Expected 'pub fn get(' in:\n{}", zig);
        assert!(zig.contains("pub fn post("), "Expected 'pub fn post(' in:\n{}", zig);
        assert!(zig.contains("Register a GET handler."));
        assert!(zig.contains("Register a POST handler."));
        assert!(zig.contains("c.test_crate_test_service_get("));
        assert!(zig.contains("c.test_crate_test_service_post("));
    }
}
