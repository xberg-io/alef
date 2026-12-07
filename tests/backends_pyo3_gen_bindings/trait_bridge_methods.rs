use super::*;

// ---------------------------------------------------------------------------
// ---------------------------------------------------------------------------

#[test]
fn test_gen_sync_method_body_unit_return_no_error() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def("tick", vec![], TypeRef::Unit, false, false, false);
    let body = generator.gen_sync_method_body(&method, &spec);

    assert!(body.contains("Python::attach"), "sync body should use Python::attach");
    assert!(
        body.contains("getattr(\"tick\")") && body.contains("call_method1(\"run\""),
        "should resolve the host method by name and invoke it via the caller's contextvars context"
    );
    assert!(
        body.contains("unwrap_or_else(|e|"),
        "unit return without error should log and discard via unwrap_or_else"
    );
    assert!(
        body.contains("tracing::warn!")
            && body.contains("method = \"tick\"")
            && body.contains("host callback raised; ignoring"),
        "swallowed host exception should be logged with the method name"
    );
}

#[test]
fn test_gen_sync_method_body_string_return_no_error() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def("name", vec![], TypeRef::String, false, false, false);
    let body = generator.gen_sync_method_body(&method, &spec);

    assert!(
        body.contains("getattr(\"name\")"),
        "should resolve the host method by name"
    );
    assert!(
        body.contains("call_method1(\"run\""),
        "should invoke the host method via the caller's contextvars context"
    );
    assert!(body.contains("extract::<String>()"), "should extract String return");
    assert!(
        body.contains("unwrap_or_else(|e|") && body.contains("Default::default()"),
        "infallible string return should log and substitute the default via unwrap_or_else"
    );
    assert!(
        body.contains("tracing::warn!")
            && body.contains("method = \"name\"")
            && body.contains("host callback raised; returning default"),
        "swallowed host exception should be logged with the method name"
    );
}

#[test]
fn test_gen_sync_method_body_with_params_runs_via_contextvars() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def(
        "process",
        vec![make_param_def("input", TypeRef::String, false)],
        TypeRef::String,
        false,
        false,
        false,
    );
    let body = generator.gen_sync_method_body(&method, &spec);

    assert!(
        body.contains("getattr(\"process\")"),
        "single-param method should resolve the host method by name"
    );
    assert!(
        body.contains("call_method1(\"run\", (bound_method, input"),
        "single-param method should forward args through the caller's contextvars context"
    );
}

#[test]
fn test_gen_sync_method_body_with_error_uses_map_err() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def("run", vec![], TypeRef::Unit, false, true, false);
    let body = generator.gen_sync_method_body(&method, &spec);

    assert!(
        body.contains("map_err"),
        "fallible method should have map_err for error conversion"
    );
    assert!(
        body.contains("Error::from("),
        "error path should call the configured error_constructor"
    );
}

#[test]
fn test_gen_async_method_body_uses_spawn_blocking() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def("fetch", vec![], TypeRef::String, true, true, false);
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("spawn_blocking"),
        "async method should use spawn_blocking for Python dispatch"
    );
    assert!(
        body.contains("Python::attach"),
        "async body should re-enter Python GIL inside spawn_blocking"
    );
    assert!(
        body.contains(".await"),
        "async body should await the spawn_blocking result"
    );
}

#[test]
fn test_gen_async_method_body_clones_ref_params() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def(
        "transform",
        vec![make_param_def("data", TypeRef::String, false)],
        TypeRef::String,
        true,
        true,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let data = data.clone()"),
        "owned params should be cloned before spawn_blocking capture"
    );
}

/// A borrowed `Bytes` param is already owned by the caller; cloning the refcounted value is a
/// pointer bump, while the old `to_vec()` copied the whole payload only for `PyBytes::new` to
/// copy it again (two raster copies per OCR page). ~keep
#[test]
fn test_gen_async_method_body_clones_a_borrowed_bytes_param_without_copying_it() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def(
        "process_image",
        vec![make_param_def("image", TypeRef::Bytes, true)],
        TypeRef::Unit,
        true,
        false,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let image = image.clone()"),
        "a borrowed Bytes param must clone the refcounted value, got:\n{body}"
    );
    assert!(
        !body.contains("image.to_vec()"),
        "a borrowed Bytes param must not copy the payload, got:\n{body}"
    );
    assert!(
        body.contains("PyBytes::new(py, &image)"),
        "PyBytes must be built directly from the owned Bytes, got:\n{body}"
    );
}

#[test]
fn test_gen_async_method_body_unit_return() {
    let generator = make_bridge_generator("my_lib");
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let method = make_method_def("shutdown", vec![], TypeRef::Unit, true, true, false);
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("map(|_| ())"),
        "async unit return should map result to ()"
    );
    assert!(
        body.contains("Error::from("),
        "async unit return error path should call the configured error_constructor"
    );
}

fn make_struct_aware_generator(core_import: &str, struct_params: &[&str]) -> Pyo3BridgeGenerator {
    Pyo3BridgeGenerator {
        core_import: core_import.to_string(),
        type_paths: HashMap::new(),
        error_type: "Error".to_string(),
        struct_param_types: struct_params.iter().map(|s| s.to_string()).collect(),
        opaque_param_types: std::collections::HashSet::new(),
        struct_return_types: std::collections::HashSet::new(),
        forwardable_defaulted: std::collections::HashSet::new(),
        options_dataclass_types: std::collections::HashSet::new(),
        unit_enum_return_types: std::collections::HashSet::new(),
        host_param_helpers: Default::default(),
    }
}

fn struct_param_spec<'a>(trait_def: &'a TypeDef, bridge_cfg: &'a TraitBridgeConfig) -> TraitBridgeSpec<'a> {
    TraitBridgeSpec {
        trait_def,
        bridge_config: bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    }
}

#[test]
fn test_sync_struct_param_passed_as_native_object_not_json_string() {
    let generator = make_struct_aware_generator("my_lib", &["Opts"]);
    let trait_def = make_trait_def("Greeter", "my_lib::Greeter", vec![]);
    let bridge_cfg = make_bridge_cfg("Greeter");
    let spec = struct_param_spec(&trait_def, &bridge_cfg);

    let method = make_method_def(
        "greet",
        vec![make_param_def("opts", TypeRef::Named("Opts".to_string()), true)],
        TypeRef::Named("Doc".to_string()),
        false,
        true,
        false,
    );
    let body = generator.gen_sync_method_body(&method, &spec);

    assert!(
        body.contains("Opts::from((*opts).clone())"),
        "struct param must be constructed as the binding's native Python object via From<core>:\n{body}"
    );
    assert!(
        !body.contains("serde_json::to_string(opts)"),
        "struct param must NOT be serialized to a JSON string:\n{body}"
    );
}

#[test]
fn test_async_struct_param_passed_as_native_object_not_json_string() {
    let generator = make_struct_aware_generator("my_lib", &["Opts"]);
    let trait_def = make_trait_def("Greeter", "my_lib::Greeter", vec![]);
    let bridge_cfg = make_bridge_cfg("Greeter");
    let spec = struct_param_spec(&trait_def, &bridge_cfg);

    let method = make_method_def(
        "greet",
        vec![make_param_def("opts", TypeRef::Named("Opts".to_string()), true)],
        TypeRef::Named("Doc".to_string()),
        true,
        true,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let opts_owned = opts.clone();"),
        "async preamble must clone the core struct value for native construction:\n{body}"
    );
    assert!(
        body.contains("Opts::from(opts_owned)"),
        "async struct param must be constructed as the binding's native Python object:\n{body}"
    );
    assert!(
        !body.contains("serde_json::to_string(opts)") && !body.contains("opts_json"),
        "async struct param must NOT be serialized to a JSON string:\n{body}"
    );
}

#[test]
fn test_enum_and_unknown_params_keep_json_string_representation() {
    let generator = make_struct_aware_generator("my_lib", &["Opts"]);
    let trait_def = make_trait_def("Greeter", "my_lib::Greeter", vec![]);
    let bridge_cfg = make_bridge_cfg("Greeter");
    let spec = struct_param_spec(&trait_def, &bridge_cfg);

    let method = make_method_def(
        "greet",
        vec![
            make_param_def("mood", TypeRef::Named("Mood".to_string()), true),
            make_param_def("widget", TypeRef::Named("Widget".to_string()), true),
        ],
        TypeRef::Unit,
        false,
        false,
        false,
    );
    let sync_body = generator.gen_sync_method_body(&method, &spec);
    assert!(
        sync_body.contains("serde_json::to_string(mood)") && sync_body.contains("serde_json::to_string(widget)"),
        "non-struct Named params must keep the JSON-string representation:\n{sync_body}"
    );
    assert!(
        !sync_body.contains("Mood::from(") && !sync_body.contains("Widget::from("),
        "non-struct Named params must NOT be constructed as native objects:\n{sync_body}"
    );
}

#[test]
fn test_defaulted_method_forwarded_with_hasattr_guard_and_delegate() {
    let mut generator = make_bridge_generator("my_lib");
    generator
        .forwardable_defaulted
        .insert("supports_table_detection".to_string());

    let methods = vec![
        make_method_def(
            "supports_language",
            vec![],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
            false,
            false,
        ),
        make_method_def(
            "supports_table_detection",
            vec![],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
            false,
            true,
        ),
    ];
    let trait_def = make_trait_def("OcrBackend", "my_lib::OcrBackend", methods);
    let bridge_cfg = make_bridge_cfg("OcrBackend");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let output = alef::codegen::generators::trait_bridge::gen_bridge_all(&spec, &generator);
    let code = &output.code;

    assert!(
        code.contains("fn supports_table_detection"),
        "opted-in defaulted method must be emitted:\n{code}"
    );
    assert!(
        code.contains("hasattr(\"supports_table_detection\")"),
        "guard must check the Python object with hasattr:\n{code}"
    );
    assert!(
        code.contains("PyOcrBackendBridgeDefaultSupportsTableDetection(self).supports_table_detection()"),
        "fallback must run the Rust default body via the delegate:\n{code}"
    );
    assert!(
        code.contains("struct PyOcrBackendBridgeDefaultSupportsTableDetection"),
        "delegate type must be emitted:\n{code}"
    );
}

#[test]
fn test_defaulted_method_not_in_forwardable_set_stays_omitted() {
    let generator = make_bridge_generator("my_lib");

    let methods = vec![
        make_method_def(
            "supports_language",
            vec![],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
            false,
            false,
        ),
        make_method_def(
            "supports_table_detection",
            vec![],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
            false,
            true,
        ),
    ];
    let trait_def = make_trait_def("OcrBackend", "my_lib::OcrBackend", methods);
    let bridge_cfg = make_bridge_cfg("OcrBackend");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };

    let output = alef::codegen::generators::trait_bridge::gen_bridge_all(&spec, &generator);
    assert!(
        !output.code.contains("fn supports_table_detection"),
        "defaulted method outside the forwardable set must stay omitted:\n{}",
        output.code
    );
}

#[test]
fn test_options_dataclass_param_lifted_before_host_call() {
    let mut generator = make_bridge_generator("my_lib");
    generator.struct_param_types.insert("GreetConfig".to_string());
    generator.options_dataclass_types.insert("GreetConfig".to_string());

    let trait_def = make_trait_def("Greeter", "my_lib::Greeter", vec![]);
    let bridge_cfg = make_bridge_cfg("Greeter");
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Py",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "Error".to_string(),
        error_constructor: "Error::from({msg})".to_string(),
    };
    let method = make_method_def(
        "process",
        vec![ParamDef {
            name: "config".to_string(),
            ty: TypeRef::Named("GreetConfig".to_string()),
            is_ref: true,
            ..Default::default()
        }],
        TypeRef::String,
        false,
        false,
        false,
    );

    let body = generator.gen_sync_method_body(&method, &spec);
    assert!(
        body.contains(
            "__alef_options_from_native(py, \"_from_native_greet_config\", GreetConfig::from((*config).clone()))"
        ),
        "options-dataclass params must be lifted via the generated converter:\n{body}"
    );

    generator.options_dataclass_types.clear();
    let body = generator.gen_sync_method_body(&method, &spec);
    assert!(
        !body.contains("__alef_options_from_native"),
        "non-options structs must keep the native object:\n{body}"
    );
}

fn ocr_config_with_bulk_skipped_bytes() -> TypeDef {
    let mut tessdata = make_field(
        "tessdata_bytes",
        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Bytes)),
        true,
    );
    tessdata.serde_skip = true;
    TypeDef {
        name: "OcrConfig".to_string(),
        rust_path: "my_lib::OcrConfig".to_string(),
        fields: vec![
            make_field("languages", TypeRef::Vec(Box::new(TypeRef::String)), false),
            tessdata,
        ],
        has_serde: true,
        has_default: true,
        is_trait: false,
        ..make_trait_def("OcrConfig", "my_lib::OcrConfig", vec![])
    }
}

/// A host gets the config, not the interpreter's payload: `tessdata_bytes` is serde-skipped,
/// runtime-injected and 4-15 MB per language, so cloning it into the per-call Python object (and
/// then into every `bytes` the host reads) dominated an OCR page. The bridge rebuilds the core
/// config with that field defaulted and hands over the native object built from it. ~keep
#[test]
fn pyo3_bridge_leaves_bulk_skipped_fields_out_of_the_host_config() {
    let mut api = make_api_surface();
    api.types.push(ocr_config_with_bulk_skipped_bytes());
    let trait_def = make_trait_def(
        "OcrBackend",
        "my_lib::OcrBackend",
        vec![
            make_method_def(
                "process_image",
                vec![
                    make_param_def("image", TypeRef::Bytes, true),
                    make_param_def("config", TypeRef::Named("OcrConfig".to_string()), true),
                ],
                TypeRef::Unit,
                true,
                true,
                false,
            ),
            make_method_def(
                "should_process",
                vec![make_param_def("config", TypeRef::Named("OcrConfig".to_string()), true)],
                TypeRef::Primitive(PrimitiveType::Bool),
                false,
                false,
                true,
            ),
        ],
    );
    let bridge_cfg = make_bridge_cfg("OcrBackend");

    let output = alef::backends::pyo3::trait_bridge::gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "my_lib",
        "Error",
        "Error::from({msg})",
        &api,
        &[],
    )
    .expect("trait bridge generation should succeed");
    let code = &output.code;

    assert!(
        code.contains(
            "fn __alef_py_ocr_backend_bridge_ocr_config_host_param(value: &my_lib::OcrConfig) -> my_lib::OcrConfig"
        ),
        "the bridge must emit a host-facing constructor that omits the bulk field:\n{code}"
    );
    assert!(
        code.contains("tessdata_bytes: Default::default(),"),
        "the omitted field must be defaulted:\n{code}"
    );
    assert!(
        !code.contains("value.tessdata_bytes.clone()"),
        "the bulk field must not be cloned:\n{code}"
    );
    assert!(
        code.contains("let config_owned = __alef_py_ocr_backend_bridge_ocr_config_host_param(config);"),
        "the async preamble must build the host-facing value through the constructor:\n{code}"
    );
    assert!(
        code.contains("OcrConfig::from(__alef_py_ocr_backend_bridge_ocr_config_host_param(config))"),
        "a borrowed sync struct param must be built through the host-facing constructor:\n{code}"
    );
}
