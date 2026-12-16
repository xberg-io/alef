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

/// `Bytes + is_ref` is a borrowed `&[u8]` in the generated trait impl (see
/// `trait_bridge::formatting::format_param_type`), not a refcounted `bytes::Bytes`. The
/// `'static` `spawn_blocking` closure cannot capture the borrow (E0521), so the bridge builds the
/// Python `bytes` object once while the slice is still alive — off the async worker — and moves
/// the owned `Py<PyBytes>` into the closure. The old `to_vec()` then `PyBytes::new` copied each
/// page image twice (#1047).
#[test]
fn test_gen_async_method_body_owns_a_borrowed_bytes_param() {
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
        body.contains(
            "let image = crate::alef_run_off_worker(|| Python::attach(|py| pyo3::types::PyBytes::new(py, image).unbind()));"
        ),
        "a borrowed byte slice must become one owned PyBytes before the 'static closure, got:\n{body}"
    );
    assert!(
        !body.contains("image.to_vec()"),
        "the slice must not be copied into an intermediate Vec<u8> as well (#1047), got:\n{body}"
    );
    assert_eq!(
        body.matches("PyBytes::new(py,").count(),
        1,
        "the image must be turned into Python bytes exactly once, got:\n{body}"
    );
    assert!(
        !body.contains("PyBytes::new(py, &image)"),
        "the closure must pass the owned Py<PyBytes>, not build a second copy, got:\n{body}"
    );
}

/// `Option<&[u8]>` reaches the generator as `TypeRef::Bytes` + `is_ref` + `optional`, and its
/// generated signature is `Option<&[u8]>`. An ownership step must map the inner slice to a
/// `Vec<u8>` so the `'static` closure holds no borrow.
#[test]
fn test_gen_async_method_body_owns_an_optional_borrowed_bytes_param() {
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

    let param = ParamDef {
        optional: true,
        ..make_param_def("image", TypeRef::Bytes, true)
    };
    let method = make_method_def("process_image", vec![param], TypeRef::Unit, true, false, false);
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let image = image.map(|v| {"),
        "an optional borrowed slice must be mapped to an owned Option<Py<PyBytes>>, got:\n{body}"
    );
    assert!(
        !body.contains("<[u8]>::to_vec"),
        "the slice must not be copied into an intermediate Vec<u8> as well (#1047), got:\n{body}"
    );
    assert_eq!(
        body.matches("PyBytes::new(py,").count(),
        1,
        "the optional slice must become Python bytes exactly once, got:\n{body}"
    );
    assert!(
        !body.contains(".as_deref().map(|v| pyo3::types::PyBytes::new(py, v))"),
        "the closure must pass the owned handle, not build a second copy, got:\n{body}"
    );
}

/// Owned parameters (`Vec<u8>`, `String`) cross into the closure by value, so the existing
/// `clone()` is correct and must stay.
#[test]
fn test_gen_async_method_body_clones_owned_bytes_and_string_params() {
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
        vec![
            make_param_def("payload", TypeRef::Bytes, false),
            make_param_def("text", TypeRef::String, false),
        ],
        TypeRef::Unit,
        true,
        false,
        false,
    );
    let body = generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let payload = payload.clone();"),
        "an owned Vec<u8> must still be cloned before the closure captures it, got:\n{body}"
    );
    assert!(
        body.contains("let text = text.clone();"),
        "an owned String must still be cloned before the closure captures it, got:\n{body}"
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
        wire_schema_return_types: std::collections::HashSet::new(),
        forwardable_defaulted: std::collections::HashSet::new(),
        options_dataclass_types: std::collections::HashSet::new(),
        unit_enum_return_types: std::collections::HashSet::new(),
        swap_writeback_types: Default::default(),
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

/// #1124: a named DTO return from a host callback is accepted as its native pyclass (when one
/// exists), the public `options.py` dataclass, a dict/mapping, or a JSON string, for both sync
/// and async methods. Before the fix only the native pyclass and a JSON string worked on sync
/// and only the native pyclass and a dict on async.
#[test]
fn test_named_dto_return_accepts_native_dataclass_mapping_and_json() {
    for has_native_binding in [true, false] {
        let mut generator = make_struct_aware_generator("my_lib", &[]);
        if has_native_binding {
            generator.struct_return_types.insert("Doc".to_string());
        } else {
            generator.options_dataclass_types.insert("Doc".to_string());
        }
        let trait_def = make_trait_def("Renderer", "my_lib::Renderer", vec![]);
        let bridge_cfg = make_bridge_cfg("Renderer");
        let spec = struct_param_spec(&trait_def, &bridge_cfg);

        for is_async in [false, true] {
            let method = make_method_def(
                "capabilities",
                vec![],
                TypeRef::Named("Doc".to_string()),
                is_async,
                true,
                false,
            );
            let body = if is_async {
                generator.gen_async_method_body(&method, &spec)
            } else {
                generator.gen_sync_method_body(&method, &spec)
            };
            if has_native_binding {
                assert!(
                    body.contains("extract::<Doc>()"),
                    "native binding fast path must stay (has_native={has_native_binding}, is_async={is_async}):\n{body}"
                );
            } else {
                assert!(
                    !body.contains("extract::<Doc>()"),
                    "a DTO without a native binding must not try extracting one (is_async={is_async}):\n{body}"
                );
            }
            assert!(
                body.contains("__dataclass_fields__")
                    && body.contains("import(\"dataclasses\")")
                    && body.contains("call_method1(\"asdict\""),
                "the public dataclass must convert via dataclasses.asdict (has_native={has_native_binding}, is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("import(\"json\")")
                    && body.contains("call_method1(\"dumps\"")
                    && body.contains("extract::<String>()"),
                "mapping and JSON string returns must serialize through json (has_native={has_native_binding}, is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("serde_json::from_str::<Doc>")
                    || body.contains("serde_json::from_str::<my_lib::Doc>")
                    || body.contains("serde_json::from_value::<Doc>")
                    || body.contains("serde_json::from_value::<my_lib::Doc>"),
                "all accepted forms must deserialize into the core return type (has_native={has_native_binding}, is_async={is_async}):\n{body}"
            );
            assert!(
                body.contains("native object, a dataclass or mapping matching the fields of `Doc`, or a JSON string"),
                "deserialize error must document the accepted shapes (has_native={has_native_binding}, is_async={is_async}):\n{body}"
            );
        }
    }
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

/// The async methods used to take the GIL on the caller's thread twice (a `clone_ref` and a
/// `copy_context`) before hopping to the blocking pool. A tokio worker parked in `attach` stalls
/// the whole runtime, so both acquisitions must happen inside `spawn_blocking`. ~keep
#[test]
fn test_gen_async_method_bodies_take_the_gil_inside_spawn_blocking() {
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

    let shapes = [
        make_method_def("unit", vec![], TypeRef::Unit, true, false, false),
        make_method_def("string", vec![], TypeRef::String, true, false, false),
        make_method_def("named", vec![], TypeRef::Named("Doc".to_string()), true, false, false),
    ];
    for method in shapes {
        let body = generator.gen_async_method_body(&method, &spec);
        let spawn = body.find("spawn_blocking").expect("async body spawns a blocking task");
        let attach = body
            .find("Python::attach")
            .expect("async body attaches inside the task");
        assert!(
            spawn < attach,
            "method '{}' must not touch the GIL before `spawn_blocking`:\n{body}",
            method.name
        );
        assert_eq!(
            body.matches("Python::attach").count(),
            1,
            "method '{}' must acquire the GIL exactly once, inside the blocking task:\n{body}",
            method.name
        );
        assert!(
            body.contains("std::sync::Arc::clone(&self.inner)") && body.contains("(*__alef_inner).clone_ref(py)"),
            "method '{}' must share the handle by refcount and clone the Python pointer under the \
             GIL it takes in the blocking task:\n{body}",
            method.name
        );
    }
}

/// A pyo3 0.30 `Python::import`/`call_method0` already returns a `Bound`, so rebinding the
/// captured context with `.into_bound(py)` does not compile: `Bound` only has that method
/// through the `BoundObject` trait, which the generated module does not import. Every async
/// bridge shape must call `ctx.run` on the `Bound` the import produced. ~keep
#[test]
fn test_gen_async_method_bodies_use_the_bound_context_directly() {
    let mut generator = make_struct_aware_generator("my_lib", &["Doc"]);
    generator.struct_return_types.insert("Doc".to_string());
    let trait_def = make_trait_def("MyTrait", "my_lib::MyTrait", vec![]);
    let bridge_cfg = make_bridge_cfg("MyTrait");
    let spec = struct_param_spec(&trait_def, &bridge_cfg);
    let writeback_method = MethodDef {
        params: vec![ParamDef {
            is_mut: true,
            ..make_param_def("doc", TypeRef::Named("Doc".to_string()), true)
        }],
        ..make_method_def("update", vec![], TypeRef::Unit, true, true, false)
    };

    // Each marker is emitted by exactly one template, so a shape that falls through to another
    // template fails here instead of passing a no-op assertion.
    let mut bodies = vec![
        (
            "named return",
            generator.gen_async_method_body(
                &make_method_def("lookup", vec![], TypeRef::Named("Doc".to_string()), true, true, false),
                &spec,
            ),
            "serde_json::from_str::<Doc>",
        ),
        (
            "unit return",
            generator.gen_async_method_body(
                &make_method_def("tick", vec![], TypeRef::Unit, true, true, false),
                &spec,
            ),
            "map(|_| ())",
        ),
        (
            "non-unit return",
            generator.gen_async_method_body(
                &make_method_def("name", vec![], TypeRef::String, true, true, false),
                &spec,
            ),
            "extract::<String>()",
        ),
        (
            "mut writeback",
            generator.gen_async_method_body(&writeback_method, &spec),
            "let __alef_updated",
        ),
    ];

    generator.swap_writeback_types.insert("Doc".to_string());
    bodies.push((
        "mut writeback swap",
        generator.gen_async_method_body(&writeback_method, &spec),
        "std::mem::take",
    ));

    for (shape, body, marker) in bodies {
        assert!(
            body.contains(marker),
            "{shape} body must use its own template (missing `{marker}`):\n{body}"
        );
        assert!(
            body.contains("ctx.call_method1(\"run\""),
            "{shape} body must invoke the host method through the captured context:\n{body}"
        );
        assert!(
            !body.contains(".into_bound(py)"),
            "{shape} body must use the `Bound` that `Python::import` already returned; pyo3 0.30 \
             rejects rebinding it with `.into_bound(py)`:\n{body}"
        );
    }
}

fn make_doc_writeback_generator(swap: bool) -> Pyo3BridgeGenerator {
    let mut generator = make_struct_aware_generator("my_lib", &["Doc", "DocConfig"]);
    if swap {
        generator.swap_writeback_types.insert("Doc".to_string());
    }
    generator
}

fn doc_writeback_method() -> MethodDef {
    MethodDef {
        params: vec![
            ParamDef {
                is_mut: true,
                ..make_param_def("result", TypeRef::Named("Doc".to_string()), true)
            },
            make_param_def("config", TypeRef::Named("DocConfig".to_string()), true),
        ],
        ..make_method_def("process", vec![], TypeRef::Unit, true, true, false)
    }
}

/// A writeback type whose binding DTO keeps every core field is taken out of the caller and
/// swapped back: cloning it first copied the whole document into every post-processor callback
/// for nothing, and the field-by-field merge afterwards was redundant. ~keep
#[test]
fn test_async_mut_writeback_swaps_a_lossless_document_instead_of_cloning_it() {
    let generator = make_doc_writeback_generator(true);
    let trait_def = make_trait_def("PostProcessor", "my_lib::PostProcessor", vec![]);
    let bridge_cfg = make_bridge_cfg("PostProcessor");
    let spec = struct_param_spec(&trait_def, &bridge_cfg);

    let body = generator.gen_async_method_body(&doc_writeback_method(), &spec);

    assert!(
        body.contains("let __alef_doc = std::mem::take(result);"),
        "the document must be taken out of the caller instead of cloned:\n{body}"
    );
    assert!(
        !body.contains("result.clone()") && !body.contains("let result_owned = result"),
        "a lossless writeback must not clone the document:\n{body}"
    );
    assert!(
        body.contains("*result = __alef_document;"),
        "the document must be put back:\n{body}"
    );
    assert!(
        body.contains("if py_result.is_none()") && body.contains("obj.borrow().clone()"),
        "`None` (host left the object alone) must read the unchanged document back out of it:\n{body}"
    );
    assert!(
        !body.contains("__alef_post_processor_process_merge_public_fields("),
        "a whole-document swap must not fall back to the field merge:\n{body}"
    );
    assert!(
        body.contains("Err((<Doc>::from(__alef_native.bind(py).borrow().clone()), error))"),
        "a host error must restore the caller's document before propagating:\n{body}"
    );
    assert!(
        body.contains("Ok(__alef_outcome) => __alef_outcome,")
            && !body.contains(".map_err(|e| (Doc::default(),")
            && !body.contains(".map_err(|e| (<Doc>::default(),"),
        "the blocking task's join error must be matched into the same `(document, error)` shape, \
         not propagated through `?`:\n{body}"
    );
}

/// A writeback type that drops a field at the binding boundary (here `#[serde(skip)]`) must keep
/// the clone-and-merge path: replacing the whole value would silently reset that field. ~keep
#[test]
fn test_async_mut_writeback_keeps_clone_and_merge_for_a_lossy_type() {
    let generator = make_doc_writeback_generator(true);
    let trait_def = make_trait_def("PostProcessor", "my_lib::PostProcessor", vec![]);
    let bridge_cfg = make_bridge_cfg("PostProcessor");
    let spec = struct_param_spec(&trait_def, &bridge_cfg);

    let mut method = doc_writeback_method();
    method.is_async = true;
    // Only the swap-eligibility input differs: the caller resolves it from the type's fields.
    let mut lossy_generator = generator;
    lossy_generator.swap_writeback_types.clear();
    let body = lossy_generator.gen_async_method_body(&method, &spec);

    assert!(
        body.contains("let result_owned = result.clone();"),
        "a lossy writeback type must keep cloning the document:\n{body}"
    );
    assert!(
        !body.contains("std::mem::take(result)"),
        "a lossy writeback type must not be taken:\n{body}"
    );
    assert!(
        body.contains("__alef_py_post_processor_bridge_process_merge_public_fields(result, __alef_value);"),
        "a lossy writeback type must merge public fields back:\n{body}"
    );
}

pub(super) fn ocr_config_with_bulk_skipped_bytes() -> TypeDef {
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
