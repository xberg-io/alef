use super::*;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::{
    ApiSurface, EntrypointDef, EntrypointKind, HandlerContractDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind,
    RegistrationDef, ServiceDef, TypeRef,
};

/// Construct a minimal test config with default exclude settings.
fn make_test_config() -> ResolvedCrateConfig {
    ResolvedCrateConfig {
        name: "my_crate".to_owned(),
        ..ResolvedCrateConfig::default()
    }
}

fn make_fixture_service_constructor() -> MethodDef {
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

fn make_fixture_service_configurator() -> MethodDef {
    MethodDef {
        name: "with_timeout".to_owned(),
        params: vec![ParamDef {
            name: "timeout_ms".to_owned(),
            ty: TypeRef::Primitive(PrimitiveType::U64),
            optional: false,
            default: None,
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("TestService".to_owned()),
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: "Set request timeout.".to_owned(),
        receiver: Some(ReceiverKind::RefMut),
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

fn make_fixture_service_registration() -> RegistrationDef {
    RegistrationDef {
        method: "add_handler".to_owned(),
        callback_param: "handler".to_owned(),
        callback_contract: "RequestHandler".to_owned(),
        metadata_params: vec![
            ParamDef {
                name: "path".to_owned(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                ..ParamDef::default()
            },
            ParamDef {
                name: "method".to_owned(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                ..ParamDef::default()
            },
        ],
        receiver: Some(ReceiverKind::RefMut),
        return_type: TypeRef::Unit,
        error_type: None,
        doc: "Register a request handler for a path and method.".to_owned(),
        variants: vec![],
        ..Default::default()
    }
}

fn make_fixture_service_run_ep() -> EntrypointDef {
    EntrypointDef {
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
        error_type: Some("ServiceError".to_owned()),
        doc: "Run the service.".to_owned(),
    }
}

/// The service owner half of the fixture surface.
fn make_fixture_service() -> ServiceDef {
    let constructor = make_fixture_service_constructor();

    let configurator = make_fixture_service_configurator();

    let registration = make_fixture_service_registration();

    let run_ep = make_fixture_service_run_ep();

    ServiceDef {
        name: "TestService".to_owned(),
        rust_path: "my_crate::TestService".to_owned(),
        constructor,
        configurators: vec![configurator],
        registrations: vec![registration],
        entrypoints: vec![run_ep],
        doc: "A test service owner.".to_owned(),
        cfg: None,
    }
}

/// The handler contract half of the fixture surface.
fn make_fixture_contract() -> HandlerContractDef {
    let dispatch_method = MethodDef {
        name: "handle".to_owned(),
        params: vec![ParamDef {
            name: "request".to_owned(),
            ty: TypeRef::Named("RequestData".to_owned()),
            optional: false,
            default: None,
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("ResponseData".to_owned()),
        original_return_type: None,
        is_async: true,
        is_static: false,
        error_type: Some("HandlerError".to_owned()),
        doc: "Dispatch a request.".to_owned(),
        receiver: Some(ReceiverKind::Ref),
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
    };

    HandlerContractDef {
        trait_name: "RequestHandler".to_owned(),
        rust_path: "my_crate::RequestHandler".to_owned(),
        dispatch: dispatch_method,
        optional_methods: vec![],
        wire_request_type: Some("RequestData".to_owned()),
        wire_response_type: Some("ResponseData".to_owned()),
        dispatch_extra_params: vec![],
        wire_param_name: None,
        dispatch_return_type: None,
        response_adapter: None,
        doc: "Async trait for handling requests.".to_owned(),
    }
}

/// Construct a minimal but realistic [`ApiSurface`] that exercises:
/// - A service with a constructor, one configurator, one registration
///   (bound to an async handler contract), and Run entrypoint.
/// - One [`HandlerContractDef`] with wire request/response DTO names.
fn make_fixture_surface() -> ApiSurface {
    ApiSurface {
        crate_name: "my_crate".to_owned(),
        version: "0.1.0".to_owned(),
        services: vec![make_fixture_service()],
        handler_contracts: vec![make_fixture_contract()],
        ..ApiSurface::default()
    }
}

/// A `config`-named, single-param configurator — the shape whose TypeScript
/// wrapper forwards straight through to the native app
/// (`this._app.config(JSON.stringify(config))`, see
/// `service_ts_configurator_config_forward.jinja`), and which therefore needs a
/// matching native `#[napi]` method.
fn make_config_configurator() -> MethodDef {
    MethodDef {
        name: "config".to_owned(),
        params: vec![ParamDef {
            name: "config".to_owned(),
            ty: TypeRef::Named("ServerConfig".to_owned()),
            optional: false,
            default: None,
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("TestService".to_owned()),
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: "Apply server configuration.".to_owned(),
        receiver: Some(ReceiverKind::RefMut),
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

/// A crate config with `host_app_inner_accessor` configured for `TestService`,
/// matching the shape entrypoint methods already require to be emitted.
fn make_accessor_config() -> ResolvedCrateConfig {
    let mut cfg = make_test_config();
    cfg.services = vec![crate::core::config::ServiceConfig {
        owner_type: "TestService".to_string(),
        constructor: None,
        configurators: vec![],
        registrations: vec![],
        entrypoints: vec![],
        skip_languages: vec![],
        host_app_inner_accessor: Some("self.inner.lock().expect(\"mutex poisoned\")".to_string()),
    }];
    cfg
}

#[test]
fn typescript_output_contains_service_class() {
    let surface = make_fixture_surface();
    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);
    assert!(
        output.contains("export class TestService"),
        "expected `export class TestService` in output:\n{output}"
    );
}

#[test]
fn typescript_output_contains_constructor() {
    let surface = make_fixture_surface();
    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);
    assert!(
        output.contains("constructor()"),
        "expected `constructor()` in output:\n{output}"
    );
}

#[test]
fn typescript_output_contains_private_registrations() {
    let surface = make_fixture_surface();
    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);
    assert!(
        output.contains("private readonly _app:"),
        "expected `private readonly _app:` (Rust wrapper instance) in output:\n{output}"
    );
}

#[test]
fn typescript_output_contains_configurator() {
    let surface = make_fixture_surface();
    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);
    assert!(
        output.contains("with_timeout(timeout_ms: number)"),
        "expected `with_timeout` configurator with non-prefixed param (the body now uses the name to persist on `this`):\n{output}"
    );
    assert!(
        output.contains("private _timeout_ms: number | undefined;"),
        "expected configurator field declaration for persisted arg:\n{output}"
    );
    assert!(
        output.contains("this._timeout_ms = timeout_ms;"),
        "expected configurator body to persist arg on `this._<param>`:\n{output}"
    );
    assert!(
        output.contains("return this;"),
        "expected configurator to still return `this` for chaining:\n{output}"
    );
}

#[test]
fn typescript_output_contains_registration_method() {
    let surface = make_fixture_surface();
    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);
    assert!(
        output.contains("add_handler(path: string, method: string)"),
        "expected `add_handler` registration method:\n{output}"
    );
}

#[test]
fn typescript_output_direct_register_method_uses_lower_camel_case() {
    let surface = make_fixture_surface();
    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);
    assert!(
        output.contains("registerAddHandler("),
        "expected lowerCamelCase `registerAddHandler` direct method, found snake_case or missing:\n{output}"
    );
    assert!(
        !output.contains("register_add_handler("),
        "snake_case `register_add_handler` must not survive into the emitted class:\n{output}"
    );
}

#[test]
fn typescript_output_contains_run_entrypoint() {
    let surface = make_fixture_surface();
    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);
    assert!(
        output.contains("async run(addr: string, signal?: AbortSignal): Promise<void> {\n    return await this._app.nativeRun(addr, signal);"),
        "expected `async run` entrypoint:\n{output}"
    );
}

#[test]
fn rust_output_contains_handler_bridge() {
    let surface = make_fixture_surface();
    let config = ResolvedCrateConfig {
        name: "my_crate".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let output = gen_service_rs(&surface, &config);
    assert!(
        output.contains("pub struct RequestHandlerBridge"),
        "expected `RequestHandlerBridge` struct in output:\n{output}"
    );
}

#[test]
fn rust_output_contains_run_function() {
    let surface = make_fixture_surface();
    let config = ResolvedCrateConfig {
        name: "my_crate".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let output = gen_service_rs(&surface, &config);
    assert!(
        output.contains("pub async fn test_service_run"),
        "expected `test_service_run` function in output:\n{output}"
    );
}

#[test]
fn rust_output_contains_thread_safe_function() {
    let surface = make_fixture_surface();
    let config = ResolvedCrateConfig {
        name: "my_crate".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let output = gen_service_rs(&surface, &config);
    assert!(
        output.contains("ThreadsafeFunction"),
        "expected `ThreadsafeFunction` in output:\n{output}"
    );
}

#[test]
fn rust_output_implements_trait() {
    let surface = make_fixture_surface();
    let config = ResolvedCrateConfig {
        name: "my_crate".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let output = gen_service_rs(&surface, &config);
    assert!(
        output.contains("impl my_crate::RequestHandler for RequestHandlerBridge"),
        "expected trait impl in output:\n{output}"
    );
}

#[test]
fn rust_output_extracts_metadata_params() {
    let surface = make_fixture_surface();
    let config = ResolvedCrateConfig {
        name: "my_crate".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let output = gen_service_rs(&surface, &config);

    assert!(
        output.contains("#[napi]"),
        "expected #[napi] attribute in impl block for variant methods:\n{output}"
    );

    assert!(
        output.contains("HandlerBridge"),
        "expected HandlerBridge in output:\n{output}"
    );
}

#[test]
fn registration_variants_emit_napi_methods() {
    use crate::core::ir::{RegistrationVariant, WrapperConstructorArg, WrapperConstructorCall};

    let mut surface = make_fixture_surface();

    if let Some(reg) = surface.services[0].registrations.first_mut() {
        reg.variants.push(RegistrationVariant {
            name: "get".to_owned(),
            overrides: vec![],
            wrapper_call: Some(WrapperConstructorCall {
                metadata_param: "builder".to_owned(),
                wrapper_type_path: "my_crate::RouteBuilder".to_owned(),
                wrapper_type_name: "RouteBuilder".to_owned(),
                constructor_method: "new".to_owned(),
                args: vec![
                    WrapperConstructorArg::Fixed {
                        param_name: "method".to_owned(),
                        value_expr: "my_crate::Method::GET".to_owned(),
                    },
                    WrapperConstructorArg::Free {
                        param: ParamDef {
                            name: "path".to_owned(),
                            ty: TypeRef::String,
                            optional: false,
                            default: None,
                            ..ParamDef::default()
                        },
                    },
                ],
                options: Vec::new(),
            }),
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
    }

    let config = ResolvedCrateConfig {
        name: "my_crate".to_owned(),
        ..ResolvedCrateConfig::default()
    };
    let output = gen_service_rs(&surface, &config);

    assert!(
        output.contains("impl JsTestService {"),
        "expected `impl JsTestService {{` wrapping in output:\n{output}"
    );

    assert!(
        output.contains("use crate::JsTestService;"),
        "expected `use crate::JsTestService;` in output:\n{output}"
    );

    // Assert the variant method is emitted with #[napi] (indented inside impl block)
    assert!(
        output.contains("#[napi]\n    pub fn get("),
        "expected `#[napi]\\n    pub fn get(` inside impl block in output:\n{output}"
    );

    assert!(
        output.contains("my_crate::RouteBuilder::new("),
        "expected wrapper constructor call in output:\n{output}"
    );

    assert!(
        output.contains("my_crate::Method::GET"),
        "expected fixed arg substitution in output:\n{output}"
    );
}

#[test]
fn typescript_output_emits_entrypoint_even_when_method_excluded() {
    let surface = make_fixture_surface();
    let mut config = make_test_config();
    config.exclude.methods.push("TestService.run".to_string());

    let output = gen_service_ts(&surface, "my_crate", &config);

    assert!(
        output.contains("async run(addr: string, signal?: AbortSignal)"),
        "service entrypoint `run` must still be emitted even when in exclude.methods:\n{output}"
    );
    assert!(
        output.contains("export class TestService"),
        "service class must still be present:\n{output}"
    );
}

#[test]
fn rust_output_emits_entrypoint_free_fn_even_when_method_excluded() {
    let surface = make_fixture_surface();
    let mut config = make_test_config();
    config.exclude.methods.push("TestService.run".to_string());

    let output = gen_service_rs(&surface, &config);

    assert!(
        output.contains("pub async fn test_service_run"),
        "service entrypoint free fn must still be emitted even when in exclude.methods:\n{output}"
    );
    assert!(
        output.contains("pub struct RequestHandlerBridge"),
        "RequestHandlerBridge should still be present:\n{output}"
    );
}

#[test]
fn typescript_variant_verb_decorator_style() {
    use crate::core::ir::{RegistrationVariant, RegistrationVariantStyle};

    let mut surface = make_fixture_surface();

    if let Some(reg) = surface.services[0].registrations.first_mut() {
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
            style: RegistrationVariantStyle::VerbDecorator,
            ..Default::default()
        });
    }

    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);

    assert!(
        output.contains("get(path: string, handler: (...args: any[]) => any): this"),
        "expected VerbDecorator form `get(path, handler): this` in output:\n{output}"
    );

    assert!(
        output.contains("return this;"),
        "expected `return this;` for chaining in VerbDecorator form:\n{output}"
    );

    let get_count = output.matches("  get(").count();
    assert_eq!(
        get_count, 1,
        "expected exactly one `get(` method in VerbDecorator style, found {}: {}",
        get_count, output
    );
}

#[test]
fn typescript_variant_builder_style() {
    use crate::core::ir::{RegistrationVariant, RegistrationVariantStyle};

    let mut surface = make_fixture_surface();

    if let Some(reg) = surface.services[0].registrations.first_mut() {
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
            style: RegistrationVariantStyle::Builder,
            ..Default::default()
        });
    }

    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);

    assert!(
        output.contains("get(path: string): (fn: (...args: any[]) => any) => (...args: any[]) => any"),
        "expected Builder form `get(path): (fn) => ...` in output:\n{output}"
    );

    assert!(
        output.contains("return fn;"),
        "expected `return fn;` in Builder form:\n{output}"
    );

    assert!(
        !output.contains("get(path: string, handler: (...args: any[]) => any): this"),
        "Builder form should not emit direct method with handler parameter:\n{output}"
    );
}

#[test]
fn typescript_variant_hybrid_style() {
    use crate::core::ir::{RegistrationVariant, RegistrationVariantStyle};

    let mut surface = make_fixture_surface();

    if let Some(reg) = surface.services[0].registrations.first_mut() {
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
            style: RegistrationVariantStyle::Hybrid,
            ..Default::default()
        });
    }

    let config = make_test_config();
    let output = gen_service_ts(&surface, "my_crate", &config);

    assert!(
        output.contains("get(path: string, handler: (...args: any[]) => any): this"),
        "expected Hybrid to include direct form `get(path, handler): this`:\n{output}"
    );

    assert!(
        output.contains("get(path: string): (fn: (...args: any[]) => any) => (...args: any[]) => any"),
        "expected Hybrid to include factory form `get(path): (fn) => ...`:\n{output}"
    );

    let this_count = output.matches("return this;").count();
    let fn_count = output.matches("return fn;").count();
    assert!(
        this_count >= 1 && fn_count >= 1,
        "Hybrid form should have both return forms; this={}, fn={}: {}",
        this_count,
        fn_count,
        output
    );
}

#[test]
fn rust_output_emits_entrypoint_methods_with_inner_accessor() {
    let config = {
        let mut cfg = make_test_config();
        cfg.services = vec![crate::core::config::ServiceConfig {
            owner_type: "TestService".to_string(),
            constructor: None,
            configurators: vec![],
            registrations: vec![],
            entrypoints: vec![],
            skip_languages: vec![],
            host_app_inner_accessor: Some("self.inner.lock().expect(\"mutex poisoned\")".to_string()),
        }];
        cfg
    };

    let api = make_fixture_surface();
    let output = gen_service_rs(&api, &config);

    assert!(
        output.contains("#[napi(js_name = \"nativeRun\")]"),
        "entrypoint method should have napi attribute with js_name; output:\n{output}"
    );

    assert!(
        output.contains("pub async fn run(&self, addr: String)"),
        "entrypoint method should be emitted as async method on wrapper; output:\n{output}"
    );

    assert!(
        output.contains("let mut guard = self.inner.lock().expect(\"mutex poisoned\");"),
        "entrypoint method should use configured inner accessor; output:\n{output}"
    );

    assert!(
        output.contains("owner.run(addr)"),
        "entrypoint method should call the inner method; output:\n{output}"
    );

    assert!(
        output.contains("pub async fn test_service_run("),
        "free function entrypoint should still be emitted; output:\n{output}"
    );
}

#[test]
fn rust_output_locks_the_wrapped_owner_without_a_configured_inner_accessor() {
    let config = make_test_config();

    let api = make_fixture_surface();
    let output = gen_service_rs(&api, &config);

    assert_eq!(
        output.matches("#[napi(js_name = \"nativeRun\")]").count(),
        1,
        "{output}"
    );
    assert!(
        output.contains("let mut guard = self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);"),
        "{output}"
    );

    assert!(
        output.contains("pub async fn test_service_run("),
        "free function entrypoint should still be emitted; output:\n{output}"
    );
}

#[test]
fn rust_output_emits_native_config_configurator_with_inner_accessor() {
    let mut api = make_fixture_surface();
    api.services[0].configurators.push(make_config_configurator());
    let config = make_accessor_config();

    let output = gen_service_rs(&api, &config);

    assert!(
        output.contains("pub fn config(&self, config: String) -> napi::Result<()>"),
        "expected a native `config` method taking the JSON-string forwarded by the \
         TypeScript wrapper; output:\n{output}"
    );
    assert!(
        output.contains("let config: my_crate::ServerConfig = serde_json::from_str(&config)"),
        "expected the JSON string to be deserialized into the core config type; output:\n{output}"
    );
    assert!(
        output.contains("let mut guard = self.inner.lock().expect(\"mutex poisoned\");")
            && output.contains("std::mem::take(&mut *guard)"),
        "expected the take/replace pattern (mirroring consuming entrypoints) to pull the \
         owner out of the mutex; output:\n{output}"
    );
    assert!(
        output.contains("let owner = owner.config(config);"),
        "expected the consuming builder to be applied to the taken-out owner; output:\n{output}"
    );
    assert!(
        output.contains("*guard = owner;"),
        "expected the updated owner to be written back so later calls (further \
         configuration, registrations, `run`) observe the change; output:\n{output}"
    );
}

#[test]
fn rust_output_emits_native_config_configurator_without_a_configured_inner_accessor() {
    let mut api = make_fixture_surface();
    api.services[0].configurators.push(make_config_configurator());
    let config = make_test_config();

    let output = gen_service_rs(&api, &config);

    assert_eq!(
        output.matches("pub fn config(&self, config: String)").count(),
        1,
        "{output}"
    );
}

#[test]
fn rust_output_skips_non_config_configurators() {
    let mut api = make_fixture_surface();
    // `with_timeout` (already present via make_fixture_surface) is not the
    // single-param `config` shape and its TypeScript wrapper never calls into
    // native — no matching native method should be emitted for it.
    api.services[0].configurators.push(make_config_configurator());
    let config = make_accessor_config();

    let output = gen_service_rs(&api, &config);

    assert!(
        !output.contains("pub fn with_timeout(&self,"),
        "non-forwarding configurators should not get native glue; output:\n{output}"
    );
}

#[test]
fn rust_output_has_generated_header() {
    let api = make_fixture_surface();
    let config = make_test_config();

    let output = gen_service_rs(&api, &config);

    assert!(
        output.contains("auto-generated by alef"),
        "expected the standard alef generated-file header to be present; output:\n{output}"
    );
}

/// Regression: the service module converts core errors with `.map_err(alef_napi_err)`, but the
/// helper is defined at the crate root (`lib.rs`), so `service.rs` must import it or every call
/// site fails with E0425.
#[test]
fn rust_output_imports_the_error_dispatch_helper_it_calls() {
    let api = make_fixture_surface();
    let output = gen_service_rs(&api, &make_accessor_config());

    assert!(
        output.matches(".map_err(alef_napi_err)").count() >= 2,
        "fixture must exercise the error-mapping call sites; output:\n{output}"
    );
    let file = syn::parse_file(&output).expect("service.rs must parse");
    let imports = file
        .items
        .iter()
        .filter(|item| {
            matches!(item, syn::Item::Use(import)
                if quote::ToTokens::to_token_stream(&import.tree).to_string() == "crate :: alef_napi_err")
        })
        .count();
    assert_eq!(
        imports, 1,
        "service.rs must import the crate-root helper once; output:\n{output}"
    );
}
