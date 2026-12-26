use super::*;

#[test]
fn lib_rs_trait_bridge_supports_defaulted_methods_of_every_receiver_and_shape() {
    let mut async_default = make_method("async_default", vec![], TypeRef::String, true);
    async_default.has_default_impl = true;
    let mut fallible_default = make_method("fallible_default", vec![], TypeRef::String, true);
    fallible_default.has_default_impl = true;
    fallible_default.error_type = Some("Error".to_string());

    let mut mut_default = make_method("mut_default", vec![], TypeRef::String, false);
    mut_default.has_default_impl = true;
    mut_default.receiver = Some(ReceiverKind::RefMut);
    let mut owned_default = make_method("owned_default", vec![], TypeRef::String, false);
    owned_default.has_default_impl = true;
    owned_default.receiver = Some(ReceiverKind::Owned);
    let mut static_default = make_method("static_default", vec![], TypeRef::String, false);
    static_default.has_default_impl = true;
    static_default.is_static = true;
    static_default.receiver = None;
    let mut borrowed_default = make_method(
        "borrowed_default",
        vec![],
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
    );
    borrowed_default.has_default_impl = true;
    borrowed_default.returns_ref = true;

    let trait_def = make_trait(
        "Renderer",
        "demo_crate::Renderer",
        vec![
            make_method(
                "render_result",
                vec![make_param("result", TypeRef::String)],
                TypeRef::String,
                false,
            ),
            async_default,
            fallible_default,
            mut_default,
            owned_default,
            static_default,
            borrowed_default,
        ],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let files = DartBackend
        .generate_bindings(&api, &make_config_with_bridge("Renderer"))
        .unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");
    syn::parse_file(lib).expect("generated shape lib.rs must be syntactically valid Rust");

    assert!(
        lib.contains("async_default: Option<std::sync::Arc<dyn Fn() -> DartFnFuture<String> + Send + Sync>>,"),
        "async defaulted method must be an optional callback: {lib}"
    );
    assert!(
        lib.contains("fallible_default: Option<std::sync::Arc<dyn Fn() -> DartFnFuture<String> + Send + Sync>>,"),
        "fallible defaulted method must be an optional callback: {lib}"
    );
    assert!(
        lib.contains("async_default: Option<impl Fn() -> DartFnFuture<String> + Send + Sync + 'static>,"),
        "async defaulted factory parameter must be optional: {lib}"
    );
    assert!(
        lib.contains("let Some(__callback) = self.async_default.as_ref() else {")
            && lib
                .contains("return RendererDartCallbacksDefaultAsyncDefault(Clone::clone(self)).async_default().await;"),
        "async defaulted method must guard and await the optional fallback: {lib}"
    );
    assert!(
        lib.contains("async fn async_default(&self) -> String {")
            && lib.contains("fallible_default(&self) -> demo_crate::Result<String>"),
        "async and fallible defaulted methods must keep their trait shapes: {lib}"
    );
    for name in ["mut_default", "owned_default"] {
        assert!(
            lib.contains(&format!("{name}: Option<std::sync::Arc<dyn Fn"))
                && lib.contains(&format!("{name}: Option<impl Fn")),
            "defaulted method `{name}` must be an optional callback and factory parameter: {lib}"
        );
    }
    assert!(
        lib.contains("fn mut_default(&mut self) -> String {")
            && lib.contains("return RendererDartCallbacksDefaultMutDefault(Clone::clone(self)).mut_default();"),
        "`&mut self` default must be overridable and fall back to the Rust default: {lib}"
    );
    assert!(
        lib.contains("fn owned_default(self) -> String {")
            && lib.contains("return RendererDartCallbacksDefaultOwnedDefault(self).owned_default();"),
        "owned-`self` default must be overridable and fall back to the Rust default: {lib}"
    );
    for name in ["static_default", "borrowed_default"] {
        assert!(
            !lib.contains(&format!("{name}: Option<")) && !lib.contains(&format!("fn {name}(")),
            "unbridgeable defaulted method `{name}` must be omitted so the Rust default runs: {lib}"
        );
    }
    assert!(
        lib.contains("DefaultAsyncDefault") && lib.contains("DefaultFallibleDefault"),
        "delegates for every supported defaulted shape must be emitted: {lib}"
    );
}

#[test]
fn lib_rs_type_alias_and_plugin_bridges_support_defaulted_optional_callbacks() {
    let mut capabilities = make_method("capabilities", vec![], TypeRef::String, false);
    capabilities.has_default_impl = true;
    let required = make_method(
        "render_result",
        vec![make_param("result", TypeRef::String)],
        TypeRef::String,
        false,
    );
    let mut trait_def = make_trait("Renderer", "demo_crate::Renderer", vec![required, capabilities]);
    trait_def.super_traits = vec!["Plugin".to_string()];
    let plugin_def = make_trait("Plugin", "demo_crate::plugins::Plugin", vec![]);
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def, plugin_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Renderer".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: None,
        register_fn: None,
        unregister_fn: None,
        clear_fn: None,
        type_alias: Some("RendererHandle".to_string()),
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");
    syn::parse_file(lib).expect("generated type_alias/plugin lib.rs must be syntactically valid Rust");

    assert!(
        lib.contains("capabilities: Option<impl Fn() -> DartFnFuture<String> + Send + Sync + 'static>,"),
        "type_alias factory optional callback must use Option<impl Fn>: {lib}"
    );
    assert!(
        lib.contains("capabilities: capabilities.map(|__cb| std::sync::Arc::new(__cb) as std::sync::Arc<dyn Fn() -> DartFnFuture<String> + Send + Sync>),"),
        "type_alias factory must box optional callback when supplied: {lib}"
    );
    assert!(
        lib.contains("impl demo_crate::plugins::Plugin for RendererDartImplDefaultCapabilities")
            || lib.contains("impl demo_crate::plugins::Plugin for RendererDartCallbacksDefaultCapabilities"),
        "default delegate for a Plugin super-trait must forward plugin lifecycle: {lib}"
    );
    assert!(
        lib.contains("RendererDartCallbacksDefaultCapabilities") || lib.contains("RendererDartImplDefaultCapabilities"),
        "default delegate must exist for type_alias/plugin bridge: {lib}"
    );
}

/// Sync trait methods wait on Dart callback futures runtime-safely instead of calling
/// `Runtime::block_on` inside whichever Tokio runtime invoked the core.
#[test]
fn lib_rs_trait_bridge_waits_on_callbacks_runtime_safely() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("fn alef_dart_block_on<F>(future: F) -> F::Output"),
        "runtime-safe wait helper missing: {lib}"
    );
    assert!(
        lib.contains("tokio::runtime::Handle::try_current()")
            && lib.contains("handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread"),
        "helper must detect the current runtime flavor: {lib}"
    );
    assert!(
        lib.contains("tokio::task::block_in_place(||")
            && lib.contains("alef_dart_wait_on_widened_stack(move || alef_dart_runtime().block_on(future))"),
        "multi-thread and current-thread waits must run on a widened scoped thread: {lib}"
    );
    assert!(
        lib.contains("std::thread::Builder::new()\n            .stack_size(DART_RUNTIME_STACK_SIZE_BYTES)\n            .spawn_scoped(scope, f)"),
        "scoped wait thread must carry the widened stack size: {lib}"
    );
    assert!(
        lib.contains("Err(_) => alef_dart_runtime().block_on(future)"),
        "no-runtime wait must drive the shared runtime directly: {lib}"
    );
    assert!(
        lib.contains("alef_dart_block_on(__fut)"),
        "generated sync trait method must call the runtime-safe wait: {lib}"
    );
    assert!(
        !lib.contains("alef_dart_runtime().block_on(__fut)"),
        "generated sync trait method must not call Runtime::block_on directly: {lib}"
    );
}

/// A trait with an async method should still produce the same structure (async-to-sync via block_on).
#[test]
fn lib_rs_emits_frb_trait_bridge_for_async_method_trait() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "extract_text",
            vec![make_param("data", TypeRef::Bytes)],
            TypeRef::String,
            true,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("OcrBackend");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(lib.contains("#[frb(opaque)]"), "missing #[frb(opaque)]: {lib}");
    assert!(
        lib.contains("pub struct OcrBackendDartImpl"),
        "missing opaque struct: {lib}"
    );
    assert!(
        lib.contains("DartFnFuture<String>"),
        "missing DartFnFuture<String>: {lib}"
    );
    assert!(lib.contains("extract_text:"), "missing extract_text field: {lib}");

    assert!(
        lib.contains("pub fn create_ocr_backend_dart_impl("),
        "missing factory fn: {lib}"
    );

    assert!(
        lib.contains("impl demo_crate::OcrBackend for OcrBackendDartCallbacks"),
        "missing trait impl: {lib}"
    );
    assert!(
        lib.contains("#[async_trait::async_trait]"),
        "async trait must use async_trait macro: {lib}"
    );
    assert!(
        lib.contains(".await"),
        "async method must await the DartFnFuture: {lib}"
    );
    assert!(lib.contains("fn extract_text("), "missing extract_text impl: {lib}");
}

#[test]
fn lib_rs_trait_bridge_preserves_excluded_named_type_contract_via_json_bridge() {
    let mut extract = make_method(
        "extract_bytes",
        vec![make_param("content", TypeRef::Bytes)],
        TypeRef::Named("HiddenDocument".to_string()),
        true,
    );
    extract.error_type = Some("Error".to_string());
    let render = make_method(
        "render",
        vec![make_param("doc", TypeRef::Named("HiddenDocument".to_string()))],
        TypeRef::String,
        true,
    );
    let trait_def = make_trait(
        "DocumentExtractor",
        "demo_crate::DocumentExtractor",
        vec![extract, render],
    );
    let mut excluded_type_paths = ::std::collections::BTreeMap::new();
    excluded_type_paths.insert(
        "HiddenDocument".to_string(),
        "demo_crate::types::hidden::HiddenDocument".to_string(),
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths,
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("DocumentExtractor");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub struct HiddenDocumentBridge"),
        "missing opaque JSON carrier for excluded type: {lib}"
    );
    assert!(
        lib.contains("extract_bytes: std::sync::Arc<dyn Fn(Vec<u8>) -> DartFnFuture<HiddenDocumentBridge>"),
        "excluded return must use its bridge carrier: {lib}"
    );
    assert!(
        lib.contains("render: std::sync::Arc<dyn Fn(HiddenDocumentBridge) -> DartFnFuture<String>"),
        "excluded param must use its bridge carrier: {lib}"
    );
    assert!(
        lib.contains("serde_json::from_str(&__ret_bridge.json)"),
        "excluded return must deserialize explicitly: {lib}"
    );
    assert!(
        lib.contains("HiddenDocumentBridge { json: serde_json::to_string(&doc)"),
        "excluded param must serialize explicitly: {lib}"
    );
    assert!(
        !lib.contains("DartFnFuture<ExtractionResult>"),
        "excluded bridge must not substitute another DTO: {lib}"
    );
}

#[test]
fn lib_rs_skips_ordinary_lifecycle_functions_when_trait_bridge_manages_them() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "supports_language",
            vec![make_param("lang", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let register_fn = FunctionDef {
        name: "register_ocr_backend".to_string(),
        rust_path: "demo_crate::register_ocr_backend".to_string(),
        original_rust_path: String::new(),
        params: vec![make_param("backend", TypeRef::Named("OcrBackend".to_string()))],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        error_type: Some("Error".to_string()),
        doc: String::new(),
        cfg: None,
        sanitized: false,
        return_sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let unregister_fn = FunctionDef {
        name: "unregister_ocr_backend".to_string(),
        rust_path: "demo_crate::unregister_ocr_backend".to_string(),
        original_rust_path: String::new(),
        params: vec![make_param("name", TypeRef::String)],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        error_type: Some("Error".to_string()),
        doc: String::new(),
        cfg: None,
        sanitized: false,
        return_sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![register_fn, unregister_fn],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("demo_crate::plugins::registry::get_ocr_backend_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),
        unregister_fn: Some("unregister_ocr_backend".to_string()),
        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub fn register_ocr_backend(impl_: OcrBackendDartImpl) -> Result<(), String>"),
        "trait bridge register forwarder must remain visible: {lib}"
    );
    assert!(
        !lib.contains("pub fn register_ocr_backend(backend: OcrBackend)"),
        "ordinary wrapper must not expose a bare trait parameter: {lib}"
    );
    assert_eq!(
        lib.match_indices("pub fn register_ocr_backend(").count(),
        1,
        "register lifecycle function must be emitted only by the trait bridge: {lib}"
    );
    assert_eq!(
        lib.match_indices("pub fn unregister_ocr_backend(").count(),
        1,
        "unregister lifecycle function must be emitted only by the trait bridge: {lib}"
    );
}

/// When `register_fn` is unset, no forwarder is emitted — the bridge keeps
/// only the wrapper struct, trait impl, and factory.
#[test]
fn lib_rs_does_not_emit_register_forwarder_without_register_fn() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        !lib.contains("pub fn register_"),
        "no register forwarder should be emitted when register_fn is unset: {lib}"
    );
    assert!(
        !lib.contains("pub fn unregister_"),
        "no unregister forwarder should be emitted when unregister_fn is unset: {lib}"
    );
}

/// `register_extra_args` must be appended to the `registry.register(arc)` call.
#[test]
fn lib_rs_register_forwarder_appends_register_extra_args() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Validator".to_string(),
        super_trait: None,
        registry_getter: Some("demo_crate::plugins::registry::get_validator_registry".to_string()),
        register_fn: Some("register_validator".to_string()),
        unregister_fn: None,
        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: Some("0".to_string()),
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("registry.register(impl_.field0, 0)"),
        "register forwarder must append register_extra_args: {lib}"
    );
}

/// When `clear_fn` and `registry_getter` are both set, the codegen must emit a
/// `pub fn clear_*() -> Result<(), String>` Rust-side forwarder.  FRB auto-bridges
/// it so Dart sees it as `Future<void> clearXxxs()`.
#[test]
fn lib_rs_emits_clear_forwarder_when_clear_fn_configured() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "supports_language",
            vec![make_param("lang", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("demo_crate::plugins::registry::get_ocr_backend_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),
        unregister_fn: Some("unregister_ocr_backend".to_string()),
        clear_fn: Some("clear_ocr_backends".to_string()),
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub fn clear_ocr_backends() -> Result<(), String>"),
        "missing clear forwarder signature: {lib}"
    );
    assert!(
        lib.contains("demo_crate::plugins::ocr_backend::clear_ocr_backends().map_err(|e| e.to_string())"),
        "clear forwarder must call the configured public host function: {lib}"
    );
    assert!(
        !lib.contains("registry.clear()"),
        "clear forwarder must not bypass host recovery semantics: {lib}"
    );
}

/// When `clear_fn` is unset, no clear forwarder is emitted.
#[test]
fn lib_rs_does_not_emit_clear_forwarder_without_clear_fn() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        !lib.contains("pub fn clear_"),
        "no clear forwarder should be emitted when clear_fn is unset: {lib}"
    );
}

#[test]
fn cargo_toml_has_license_field() {
    use alef::core::config::ScaffoldConfig;

    let mut config = make_config();
    config.scaffold = Some(ScaffoldConfig {
        publish: None,
        description: Some("Demo library".to_string()),
        license: Some("Apache-2.0".to_string()),
        repository: None,
        homepage: None,
        authors: vec![],
        keywords: vec![],
        generated_header: None,
        cargo: None,
    });

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        cargo.contains("license = \"Apache-2.0\""),
        "Cargo.toml must include license field; got:\n{cargo}"
    );
}

#[test]
fn cargo_toml_license_defaults_to_mit_when_scaffold_absent() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        cargo.contains("license = \"MIT\""),
        "Cargo.toml must default license to MIT when scaffold config is absent; got:\n{cargo}"
    );
}

#[test]
fn cargo_toml_does_not_include_anyhow_without_trait_bridges() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        !cargo.contains("anyhow"),
        "Cargo.toml must not list anyhow when no trait bridges are configured (unused dep); got:\n{cargo}"
    );
}
