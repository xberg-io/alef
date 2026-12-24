use super::*;

#[test]
fn test_gen_trait_bridge_vtable_is_repr_c() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = make_bridge_cfg("OcrBackend");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "kr",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(code.contains("#[repr(C)]"), "vtable struct must be #[repr(C)]");
    assert!(
        code.contains("KrOcrBackendVTable"),
        "vtable struct name must follow {{PascalPrefix}}{{TraitName}}VTable pattern"
    );
}

#[test]
fn test_gen_trait_bridge_vtable_has_function_pointer_fields_for_each_method() {
    let trait_def = make_trait_def(
        "Analyzer",
        vec![
            make_method("analyze", TypeRef::String, true, false),
            make_method("status", TypeRef::Primitive(PrimitiveType::I32), false, false),
        ],
    );
    let bridge_cfg = make_bridge_cfg("Analyzer");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "lib",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("pub analyze:"),
        "vtable must have function pointer field for 'analyze'"
    );
    assert!(
        code.contains("pub status:"),
        "vtable must have function pointer field for 'status'"
    );
    assert!(
        code.contains("pub free_user_data:"),
        "vtable must have free_user_data destructor field"
    );
}

#[test]
fn test_gen_trait_bridge_vtable_fn_ptrs_are_optional_extern_c() {
    let trait_def = make_trait_def("Scanner", vec![make_method("scan", TypeRef::Unit, false, false)]);
    let bridge_cfg = make_bridge_cfg("Scanner");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "lib",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("Option<unsafe extern \"C\" fn("),
        "vtable fn pointers must be Option<unsafe extern \"C\" fn(...)>"
    );
}

#[test]
fn test_gen_trait_bridge_vtable_fn_ptrs_take_user_data_first() {
    let trait_def = make_trait_def(
        "Checker",
        vec![make_method(
            "ping",
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
            false,
        )],
    );
    let bridge_cfg = make_bridge_cfg("Checker");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "lib",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("user_data: *const std::ffi::c_void"),
        "every vtable fn pointer must accept user_data as first parameter"
    );
}

#[test]
fn test_gen_trait_bridge_vtable_string_param_maps_to_c_char_ptr() {
    let trait_def = make_trait_def(
        "Greeter",
        vec![make_method_with_params(
            "greet",
            vec![make_param("message", TypeRef::String, true)],
            TypeRef::Unit,
            false,
        )],
    );
    let bridge_cfg = make_bridge_cfg("Greeter");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "g",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("*const std::ffi::c_char"),
        "string parameter must map to *const c_char in vtable function pointer"
    );
}

#[test]
fn test_gen_trait_bridge_register_fn_name_follows_prefix_register_trait_snake_pattern() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_ocr_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "kr",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("extern \"C\" fn kr_register_ocr_backend"),
        "register fn must follow {{prefix}}_register_{{trait_snake}} naming convention"
    );
}

#[test]
fn test_gen_trait_bridge_unregister_fn_is_generated() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_ocr_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "kr",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("extern \"C\" fn kr_unregister_ocr_backend"),
        "unregister fn must be generated alongside register fn"
    );
    assert!(
        code.contains("#[unsafe(no_mangle)]"),
        "unregister fn must carry #[unsafe(no_mangle)]"
    );
}

#[test]
fn test_gen_trait_bridge_clear_fn_calls_configured_host_function() {
    let trait_def = make_trait_def(
        "PostProcessor",
        vec![make_method("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "PostProcessor".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::plugins::registry::get_post_processor_registry".to_string()),
        register_fn: Some("register_post_processor".to_string()),
        unregister_fn: None,
        clear_fn: Some("clear_post_processors".to_string()),
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("my_lib::plugins::post_processor::clear_post_processors()"),
        "clear fn must call the configured public host function: {code}"
    );
    assert!(
        !code.contains("registry.clear()"),
        "clear fn must not bypass host recovery semantics: {code}"
    );
}

#[test]
fn test_gen_trait_bridge_no_exported_registration_fn_when_not_configured() {
    let trait_def = make_trait_def(
        "HtmlVisitor",
        vec![make_method("visit_node", TypeRef::Unit, false, true)],
    );
    let bridge_cfg = make_bridge_cfg("HtmlVisitor");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "lib",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    // Without register_fn, no #[unsafe(no_mangle)] exported function is generated.
    assert!(
        !code.contains("#[unsafe(no_mangle)]"),
        "no #[unsafe(no_mangle)] exported function should be generated when register_fn is not configured"
    );
    assert!(
        !code.contains("pub unsafe extern \"C\" fn lib_"),
        "no exported registration function should be generated when register_fn is not configured"
    );
}

#[test]
fn test_gen_trait_bridge_with_super_trait_plugin_generates_vtable_lifecycle_fields() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("my_lib::get_ocr_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "kr",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("name_fn:"),
        "vtable must include name_fn for Plugin super-trait"
    );
    assert!(
        code.contains("version_fn:"),
        "vtable must include version_fn for Plugin super-trait"
    );
    assert!(
        code.contains("initialize_fn:"),
        "vtable must include initialize_fn for Plugin super-trait"
    );
    assert!(
        code.contains("shutdown_fn:"),
        "vtable must include shutdown_fn for Plugin super-trait"
    );
}

#[test]
fn test_gen_trait_bridge_with_super_trait_plugin_generates_plugin_impl() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: Some("my_lib::get_ocr_registry".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "kr",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("impl my_lib::Plugin for KrOcrBackendBridge"),
        "must generate Plugin impl for bridge struct"
    );
    assert!(code.contains("fn name(&self)"), "Plugin impl must contain name()");
    assert!(
        code.contains("fn initialize(&self)"),
        "Plugin impl must contain initialize()"
    );
    assert!(
        code.contains("fn shutdown(&self)"),
        "Plugin impl must contain shutdown()"
    );
}

#[test]
fn test_gen_trait_bridge_bridge_struct_holds_vtable_and_user_data() {
    let trait_def = make_trait_def("Runner", vec![make_method("run", TypeRef::Unit, true, false)]);
    let bridge_cfg = make_bridge_cfg("Runner");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "rn",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("vtable: RnRunnerVTable"),
        "bridge struct must hold its vtable"
    );
    assert!(
        code.contains("user_data: *const std::ffi::c_void"),
        "bridge struct must hold opaque user_data pointer"
    );
    assert!(
        code.contains("cached_name: String"),
        "bridge struct must cache the plugin name"
    );
}

#[test]
fn test_gen_trait_bridge_bridge_struct_is_send_sync() {
    let trait_def = make_trait_def("Worker", vec![make_method("work", TypeRef::Unit, false, false)]);
    let bridge_cfg = make_bridge_cfg("Worker");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "wk",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("unsafe impl Send for WkWorkerBridge"),
        "bridge must implement Send"
    );
    assert!(
        code.contains("unsafe impl Sync for WkWorkerBridge"),
        "bridge must implement Sync"
    );
}

#[test]
fn test_gen_trait_bridge_safety_comments_present() {
    let trait_def = make_trait_def("Processor", vec![make_method("run", TypeRef::String, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Processor".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_registry".to_string()),
        register_fn: Some("register_processor".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("// SAFETY:"),
        "generated code must contain SAFETY comments for all unsafe blocks"
    );
}

#[test]
fn test_gen_trait_bridge_drop_impl_calls_free_user_data() {
    let trait_def = make_trait_def("Plugin", vec![make_method("tick", TypeRef::Unit, false, false)]);
    let bridge_cfg = make_bridge_cfg("Plugin");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "p",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("impl Drop for PPluginBridge"),
        "bridge must implement Drop"
    );
    assert!(code.contains("free_user_data"), "Drop impl must invoke free_user_data");
}

#[test]
fn test_gen_trait_bridge_generates_trait_impl() {
    let trait_def = make_trait_def("Scanner", vec![make_method("scan", TypeRef::String, true, false)]);
    let bridge_cfg = make_bridge_cfg("Scanner");
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "sc",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("impl my_lib::Scanner for ScScannerBridge"),
        "must generate the trait impl for the bridge struct"
    );
    assert!(code.contains("fn scan("), "trait impl must include all trait methods");
}

#[test]
fn test_gen_trait_bridge_register_fn_validates_required_fn_ptrs() {
    let trait_def = make_trait_def(
        "Transform",
        vec![
            make_method("transform", TypeRef::String, true, false),
            make_method("describe", TypeRef::String, false, true),
        ],
    );
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Transform".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_registry".to_string()),
        register_fn: Some("register_transform".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    };
    let api = make_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "Error",
        "Error::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("vtable_ref.transform.is_none()"),
        "register fn must validate required fn pointers are non-null"
    );
}

#[test]
fn test_build_rs_contains_go_header_destination_when_go_is_configured() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi", "go"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.go]
module = "github.com/example/mylib"

[crates.output]
ffi = "crates/mylib-ffi/src/"
go = "packages/go/"
"#,
    );
    let api = make_empty_api();
    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let build_rs = files.iter().find(|f| f.path.ends_with("build.rs")).unwrap();

    assert!(
        build_rs.content.contains("packages/go/include"),
        "build.rs must target the correct Go include destination"
    );
}

#[test]
fn test_build_rs_has_no_go_copy_when_go_is_not_configured() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.output]
ffi = "crates/mylib-ffi/src/"
"#,
    );
    let api = make_empty_api();
    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let build_rs = files.iter().find(|f| f.path.ends_with("build.rs")).unwrap();

    assert!(
        !build_rs.content.contains("packages/go/include"),
        "build.rs must not publish a Go header when Go is not configured"
    );
}

/// A function returning `Option<&'static str>` (Optional<String> + returns_ref=true) must
/// emit both the primary `*mut c_char` wrapper AND a sibling `_len() -> usize` companion.
#[test]
fn test_c_char_returning_function_emits_len_companion() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.output]
ffi = "crates/mylib-ffi/src/"
"#,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "mylib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "detect_language".to_string(),
            rust_path: "mylib::detect_language".to_string(),
            original_rust_path: String::new(),
            params: vec![make_param("extension", TypeRef::String, true)],
            return_type: TypeRef::Optional(Box::new(TypeRef::String)),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: String::new(),
            cfg: None,
            sanitized: false,
            return_sanitized: false,
            returns_ref: true,
            returns_cow: false,
            return_newtype_wrapper: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let code = &lib_rs.content;

    assert!(
        code.contains("pub unsafe extern \"C\" fn ml_detect_language("),
        "primary ml_detect_language function must be emitted"
    );

    assert!(
        code.contains("pub unsafe extern \"C\" fn ml_detect_language_len("),
        "_len companion ml_detect_language_len must be emitted"
    );
    assert!(
        code.contains("static LAST_RETURN_LENGTHS: RefCell<std::collections::BTreeMap<&'static str, usize>>"),
        "FFI module must isolate C-string return lengths by export"
    );
    assert!(
        code.contains("set_last_return_len(\"ml_detect_language\", cs.as_bytes().len());"),
        "primary C-string return must record its byte length before into_raw"
    );

    let len_fn_start = code
        .find("pub unsafe extern \"C\" fn ml_detect_language_len(")
        .expect("_len companion not found");
    let len_fn_end = code[len_fn_start..]
        .find("\n}")
        .map(|i| len_fn_start + i + 2)
        .unwrap_or(code.len().min(len_fn_start + 1200));
    let len_fn_snippet = &code[len_fn_start..len_fn_end];

    assert!(
        len_fn_snippet.contains("-> usize"),
        "_len companion signature must declare usize return type"
    );
    assert!(
        len_fn_snippet.contains("*const std::ffi::c_char"),
        "_len companion must accept the same *const c_char extension param"
    );
    assert!(
        !len_fn_snippet.contains("CString::new"),
        "_len companion must not allocate a CString"
    );
    assert!(
        !len_fn_snippet.contains("mylib::detect_language"),
        "_len companion must not re-execute the wrapped Rust function"
    );
    assert!(
        !len_fn_snippet.contains("clear_last_error"),
        "_len companion must not clear the primary call's error state"
    );
    assert!(
        len_fn_snippet.contains("catch_ffi_panic_preserving_error(0, || last_return_len(\"ml_detect_language\"))"),
        "_len companion must read the recorded length through the panic boundary"
    );
}
