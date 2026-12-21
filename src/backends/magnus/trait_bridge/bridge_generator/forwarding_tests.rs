use super::*;

fn make_generator() -> MagnusBridgeGenerator {
    MagnusBridgeGenerator {
        core_import: "sample_core".to_string(),
        type_paths: HashMap::new(),
        error_type: "SampleError".to_string(),
        error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        struct_param_types: std::collections::HashSet::new(),
        opaque_param_types: std::collections::HashSet::new(),
        opaque_type_names: std::collections::HashSet::new(),
        struct_return_types: std::collections::HashSet::new(),
        forwardable_defaulted: std::collections::HashSet::new(),
        plugin_version_is_fallible: false,
    }
}

fn make_trait() -> crate::core::ir::TypeDef {
    crate::core::ir::TypeDef {
        name: "OcrBackend".to_string(),
        rust_path: "sample_core::OcrBackend".to_string(),
        is_trait: true,
        is_opaque: true,
        methods: vec![
            crate::core::ir::MethodDef {
                name: "supports_language".to_string(),
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                cfg: None,
                return_type: crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                ..Default::default()
            },
            crate::core::ir::MethodDef {
                name: "supports_table_detection".to_string(),
                has_default_impl: true,
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                cfg: None,
                return_type: crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

#[test]
fn opaque_callback_argument_uses_native_arc_wrapper() {
    let mut generator = make_generator();
    generator.opaque_param_types.insert("Control".into());
    let expression = generator.ruby_arg_expr_custom(&TypeRef::Named("Control".into()), "control");
    assert!(expression.contains("Control { inner: std::sync::Arc::new(control.clone()) }"));
    assert!(expression.contains("into_value_with(&ruby)"));
    assert!(!expression.contains("serde_json"));
    assert!(
        generator
            .ruby_arg_expr_custom(&TypeRef::Named("Unknown".into()), "unknown")
            .contains("serde_json")
    );
}

#[test]
fn presence_uses_construction_time_flag_and_wrapper_gains_field() {
    let mut generator = make_generator();
    generator
        .forwardable_defaulted
        .insert("supports_table_detection".to_string());
    let trait_def = make_trait();
    let bridge = crate::core::config::TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        ..crate::core::config::TraitBridgeConfig::default()
    };
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge,
        core_import: "sample_core",
        wrapper_prefix: "Rb",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "SampleError".to_string(),
        error_constructor: "SampleError::Message { message: {msg} }".to_string(),
    };

    let check = generator
        .gen_method_presence_check(&trait_def.methods[1], &spec)
        .unwrap();
    assert_eq!(check, "self.has_supports_table_detection");

    let fields = generator.extra_bridge_fields(&spec);
    assert_eq!(
        fields,
        vec![
            ("has_supports_table_detection".to_string(), "bool".to_string()),
            (
                "runtime_dispatcher".to_string(),
                "RbOcrBackendBridgeRuntimeDispatcher".to_string()
            )
        ]
    );

    let ctor = generator.gen_constructor(&spec);
    assert!(
        ctor.contains("has_supports_table_detection: rb_obj.respond_to(\"supports_table_detection\", false)"),
        "constructor must capture the flag under the GVL:\n{ctor}"
    );

    let output = crate::codegen::generators::trait_bridge::gen_bridge_all(&spec, &generator);
    assert!(
        output.code.contains("has_supports_table_detection: bool,"),
        "wrapper struct must declare the flag field:\n{}",
        output.code
    );
    assert!(
        output
            .code
            .contains("RbOcrBackendBridgeDefaultSupportsTableDetection(self).supports_table_detection()"),
        "fallback must run the Rust default via the delegate:\n{}",
        output.code
    );
    assert!(
        output
            .code
            .contains("Err(_) if alef_magnus_is_detached_ruby_thread() =>"),
        "sync trait bridge must re-acquire GVL on the calling Ruby thread when detached:\n{}",
        output.code
    );
    assert!(
        output
            .code
            .contains("alef_magnus_run_with_gvl(|ruby| callback(ruby, self.inner.get_inner_with(ruby)))"),
        "detached Ruby thread must run the callback via alef_magnus_run_with_gvl:\n{}",
        output.code
    );
}
#[test]
fn writeback_method_assigns_host_returned_document() {
    let mut generator = make_generator();
    generator.struct_param_types.insert("Document".into());
    generator.struct_return_types.insert("Document".into());
    let trait_def = crate::core::ir::TypeDef {
        name: "PostProcessor".to_string(),
        rust_path: "sample_core::PostProcessor".to_string(),
        is_trait: true,
        is_opaque: true,
        methods: vec![crate::core::ir::MethodDef {
            name: "process".to_string(),
            params: vec![
                crate::core::ir::ParamDef {
                    name: "result".to_string(),
                    ty: TypeRef::Named("Document".into()),
                    is_ref: true,
                    is_mut: true,
                    ..Default::default()
                },
                crate::core::ir::ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("Config".into()),
                    is_ref: true,
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Unit,
            error_type: Some("Error".to_string()),
            receiver: Some(crate::core::ir::ReceiverKind::Ref),
            ..Default::default()
        }],
        ..Default::default()
    };
    let bridge = crate::core::config::TraitBridgeConfig {
        trait_name: "PostProcessor".to_string(),
        ..crate::core::config::TraitBridgeConfig::default()
    };
    let spec = TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge,
        core_import: "sample_core",
        wrapper_prefix: "Rb",
        type_paths: HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "SampleError".to_string(),
        error_constructor: "SampleError::Message { message: {msg} }".to_string(),
    };
    let output = crate::codegen::generators::trait_bridge::gen_bridge_all(&spec, &generator);
    assert!(
        output.code.contains("return Ok(None);"),
        "writeback callback must report no update for a nil return:\n{}",
        output.code
    );
    assert!(
        output.code.contains("*result = __alef_update;"),
        "the update must be applied through the &mut param after dispatch:\n{}",
        output.code
    );
    assert_eq!(
        output.code.matches("*result =").count(),
        1,
        "the callback itself must not assign through the reference:\n{}",
        output.code
    );
}

#[test]
fn infallible_writeback_never_substitutes_a_default_document() {
    let mut generator = make_generator();
    generator.struct_param_types.insert("Document".into());
    for is_async in [false, true] {
        let trait_def = crate::core::ir::TypeDef {
            name: "PostProcessor".to_string(),
            rust_path: "sample_core::PostProcessor".to_string(),
            is_trait: true,
            methods: vec![crate::core::ir::MethodDef {
                name: "process".to_string(),
                params: vec![crate::core::ir::ParamDef {
                    name: "result".to_string(),
                    ty: TypeRef::Named("Document".into()),
                    is_ref: true,
                    is_mut: true,
                    ..Default::default()
                }],
                return_type: TypeRef::Unit,
                is_async,
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                ..Default::default()
            }],
            ..Default::default()
        };
        let bridge = crate::core::config::TraitBridgeConfig {
            trait_name: "PostProcessor".to_string(),
            ..crate::core::config::TraitBridgeConfig::default()
        };
        let spec = TraitBridgeSpec {
            trait_def: &trait_def,
            bridge_config: &bridge,
            core_import: "sample_core",
            wrapper_prefix: "Rb",
            type_paths: HashMap::new(),
            lifetime_type_names: std::collections::HashSet::new(),
            error_type: "SampleError".to_string(),
            error_constructor: "SampleError::Message { message: {msg} }".to_string(),
        };
        let body = if is_async {
            generator.gen_async_method_body(&trait_def.methods[0], &spec)
        } else {
            generator.gen_sync_method_body(&trait_def.methods[0], &spec)
        };
        assert!(body.contains("-> Option<sample_core::Document>"), "{body}");
        assert!(body.contains("let __alef_update = {"), "{body}");
        assert!(body.contains("if let Some(__alef_update) = __alef_update {"), "{body}");
        assert!(body.contains("host returned an unusable write-back value"), "{body}");
        assert_eq!(body.matches("*result =").count(), 1, "{body}");
    }
}
