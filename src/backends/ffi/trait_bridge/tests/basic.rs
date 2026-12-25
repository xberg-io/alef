use super::*;

/// The single source of truth Go's cgo preamble must call instead of re-deriving the vtable
/// struct name from `crate_name` (alef#525). Table-driven per `centralized-naming`: covers a
/// hyphenated prefix, since `to_class_name` treats `-` as a word boundary. ~keep
#[test]
fn vtable_struct_name_is_pascal_prefix_plus_trait_name_plus_vtable() {
    let cases = [
        ("ml", "OcrBackend", "MlOcrBackendVTable"),
        ("sample_core", "PostProcessor", "SampleCorePostProcessorVTable"),
        ("sample-core", "PostProcessor", "SampleCorePostProcessorVTable"),
        ("sc", "Validator", "ScValidatorVTable"),
    ];
    for (prefix, trait_name, expected) in cases {
        assert_eq!(
            vtable_struct_name(prefix, trait_name),
            expected,
            "prefix={prefix}, trait={trait_name}"
        );
    }
}

#[test]
fn test_vtable_struct_is_repr_c() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = sample_bridge_cfg("OcrBackend");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(code.contains("#[repr(C)]"), "vtable must be #[repr(C)]");
    assert!(
        code.contains("MlOcrBackendVTable"),
        "vtable name must include prefix + trait name"
    );
}

/// The C#, Java, Go and Zig bridges lay out their vtables from `vtable_slot_names`, so it must
/// list the fields of the emitted Rust struct in order.
#[test]
fn vtable_struct_fields_match_the_shared_slot_names() {
    let trait_def = make_trait_def(
        "OcrBackend",
        vec![
            make_method("process", TypeRef::String, true, false),
            make_method("status", TypeRef::Primitive(PrimitiveType::I32), false, true),
        ],
    );
    let mut bridge_cfg = sample_bridge_cfg("OcrBackend");
    bridge_cfg.super_trait = Some("Plugin".to_string());

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &sample_api(),
    );

    let fields: Vec<&str> = code
        .split_once("pub struct MlOcrBackendVTable {")
        .and_then(|(_, rest)| rest.split_once("\n}"))
        .expect("vtable struct")
        .0
        .lines()
        .filter_map(|line| line.trim().strip_prefix("pub "))
        .filter_map(|field| field.split_once(':'))
        .map(|(name, _)| name)
        .collect();
    let mut expected = vec!["struct_size".to_string()];
    expected.extend(crate::codegen::generators::trait_bridge::vtable_slot_names(
        &trait_def,
        true,
        &[],
    ));
    assert_eq!(fields, expected);
}

#[test]
fn test_vtable_has_method_fn_ptrs() {
    let trait_def = make_trait_def(
        "OcrBackend",
        vec![
            make_method("process", TypeRef::String, true, false),
            make_method("status", TypeRef::Primitive(PrimitiveType::I32), false, true),
        ],
    );
    let bridge_cfg = sample_bridge_cfg("OcrBackend");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(code.contains("pub process:"), "vtable must have fn ptr for 'process'");
    assert!(code.contains("pub status:"), "vtable must have fn ptr for 'status'");
    assert!(
        code.contains("pub free_user_data:"),
        "vtable must have free_user_data destructor"
    );
}

#[test]
fn test_vtable_fn_ptrs_take_user_data() {
    let trait_def = make_trait_def(
        "Checker",
        vec![make_method(
            "ping",
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
            false,
        )],
    );
    let bridge_cfg = sample_bridge_cfg("Checker");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "lib",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("user_data: *const std::ffi::c_void"),
        "every vtable fn pointer must accept user_data as first param"
    );
}

#[test]
fn test_bridge_struct_fields() {
    let trait_def = make_trait_def("Runner", vec![make_method("run", TypeRef::Unit, true, false)]);
    let bridge_cfg = sample_bridge_cfg("Runner");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "my_lib",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(code.contains("vtable: MyLibRunnerVTable"), "bridge must hold vtable");
    assert!(
        code.contains("user_data: *const std::ffi::c_void"),
        "bridge must hold user_data"
    );
    assert!(code.contains("cached_name: String"), "bridge must hold cached_name");
}

#[test]
fn test_bridge_is_send_sync() {
    let trait_def = make_trait_def("Worker", vec![make_method("work", TypeRef::Unit, false, false)]);
    let bridge_cfg = sample_bridge_cfg("Worker");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "w",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("unsafe impl Send for WWorkerBridge"),
        "bridge must be Send"
    );
    assert!(
        code.contains("unsafe impl Sync for WWorkerBridge"),
        "bridge must be Sync"
    );
}

#[test]
fn test_bridge_has_drop_impl_for_free_user_data() {
    let trait_def = make_trait_def("Plugin", vec![make_method("tick", TypeRef::Unit, false, false)]);
    let bridge_cfg = sample_bridge_cfg("Plugin");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "p",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("impl Drop for PPluginBridge"),
        "bridge must implement Drop"
    );
    assert!(code.contains("free_user_data"), "Drop impl must call free_user_data");
}

#[test]
fn test_super_trait_generates_plugin_impl() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: None,
        register_fn: None,

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: crate::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "kr",
        "sample_crate",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("impl sample_crate::Plugin for KrOcrBackendBridge"),
        "must generate Plugin impl"
    );
    assert!(code.contains("fn name(&self)"), "Plugin impl must have name()");
    assert!(code.contains("fn version(&self)"), "Plugin impl must have version()");
    assert!(
        code.contains("fn initialize(&self)"),
        "Plugin impl must have initialize()"
    );
    assert!(code.contains("fn shutdown(&self)"), "Plugin impl must have shutdown()");
}

#[test]
fn test_register_fn_generates_extern_c() {
    let trait_def = make_trait_def("OcrBackend", vec![make_method("process", TypeRef::String, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: Some("sample_crate::registry::get_ocr".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: crate::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "kr",
        "sample_crate",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("extern \"C\" fn kr_register_ocr_backend"),
        "register fn must be extern C with correct name"
    );
    assert!(
        code.contains("extern \"C\" fn kr_unregister_ocr_backend"),
        "unregister fn must be extern C with correct name"
    );
    assert!(code.contains("#[unsafe(no_mangle)]"), "register fn must be no_mangle");
    assert_eq!(
        code.matches("#[unsafe(no_mangle)]").count(),
        code.matches("catch_ffi_panic(").count(),
        "every Rust-owned trait bridge export must have a panic guard"
    );
}

#[test]
fn test_register_fn_validates_name_null() {
    let trait_def = make_trait_def("MyTrait", vec![make_method("do_thing", TypeRef::Unit, true, false)]);
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "MyTrait".to_string(),
        super_trait: None,
        registry_getter: Some("my_lib::get_registry".to_string()),
        register_fn: Some("register_my_trait".to_string()),

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: Vec::new(),
        bind_via: crate::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("if name.is_null()"),
        "register fn must check for null name"
    );
}

#[test]
fn test_register_fn_validates_required_fn_ptrs() {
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
        bind_via: crate::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("vtable_ref.transform.is_none()"),
        "required fn ptr must be validated non-null"
    );
}

#[test]
fn test_safety_comments_present() {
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
        bind_via: crate::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    };
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("// SAFETY:"),
        "generated code must contain SAFETY comments"
    );
    assert!(
        code.contains("unsafe"),
        "generated code must use unsafe for raw pointer ops"
    );
}

#[test]
fn test_trait_impl_generated() {
    let trait_def = make_trait_def("Scanner", vec![make_method("scan", TypeRef::String, true, false)]);
    let bridge_cfg = sample_bridge_cfg("Scanner");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "sc",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("impl my_lib::Scanner for ScScannerBridge"),
        "must generate trait impl"
    );
    assert!(code.contains("fn scan("), "trait impl must contain the method");
}

#[test]
fn test_string_param_marshalled_to_c_char() {
    let trait_def = make_trait_def(
        "Greeter",
        vec![MethodDef {
            name: "greet".to_string(),
            params: vec![ParamDef {
                name: "message".to_string(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                sanitized: false,
                typed_default: None,
                is_ref: true,
                is_mut: false,
                newtype_wrapper: None,
                original_type: None,
                map_is_ahash: false,
                map_key_is_cow: false,
                vec_inner_is_ref: false,
                map_is_btree: false,
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: None,
            doc: String::new(),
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
        }],
    );
    let bridge_cfg = sample_bridge_cfg("Greeter");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "g",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("*const std::ffi::c_char"),
        "string param must map to *const c_char in vtable"
    );
}

#[test]
fn test_c_param_type_mappings() {
    assert_eq!(
        FfiBridgeGenerator::c_param_type(&TypeRef::String),
        "*const std::ffi::c_char"
    );
    assert_eq!(FfiBridgeGenerator::c_param_type(&TypeRef::Bytes), "*const u8");
    assert_eq!(
        FfiBridgeGenerator::c_param_type(&TypeRef::Primitive(PrimitiveType::Bool)),
        "i32"
    );
    assert_eq!(FfiBridgeGenerator::c_param_type(&TypeRef::Duration), "u64");
}

#[test]
fn test_c_return_convention_unit_fallible() {
    let (out_params, ret) = FfiBridgeGenerator::c_return_convention(&TypeRef::Unit, true);
    assert_eq!(ret, "i32");
    assert_eq!(out_params.len(), 1);
    assert!(out_params[0].contains("out_error"));
}

#[test]
fn test_c_return_convention_string_infallible() {
    let (out_params, ret) = FfiBridgeGenerator::c_return_convention(&TypeRef::String, false);
    assert_eq!(out_params.len(), 2);
    assert!(out_params[0].contains("out_result"));
    assert!(out_params.iter().any(|p| p.contains("out_error")));
    assert_eq!(ret, "i32");
}

/// A defaulted method's null vtable slot must route to the trait's Rust default body.
#[test]
fn defaulted_method_routes_null_vtable_slot_to_trait_default_delegate() {
    use crate::backends::ffi::trait_bridge::gen_trait_bridge;

    let required = make_method("render_result", TypeRef::String, true, false);
    let optional = make_method(
        "capabilities",
        TypeRef::Named("RendererCapabilities".to_string()),
        false,
        true,
    );
    let trait_def = make_trait_def("Renderer", vec![required, optional]);
    let bridge_cfg = sample_bridge_cfg("Renderer");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("if self.vtable.capabilities.is_none() {"),
        "defaulted method must guard the null vtable slot before calling it:\n{code}"
    );
    assert!(
        code.contains("return MlRendererBridgeDefaultCapabilities(self).capabilities();"),
        "null vtable slot must delegate to the Rust default body:\n{code}"
    );
    assert!(
        code.contains("struct MlRendererBridgeDefaultCapabilities<'a>(&'a MlRendererBridge);"),
        "default delegate for the omitted method must be emitted:\n{code}"
    );
    assert!(
        code.contains("impl my_lib::Renderer for MlRendererBridgeDefaultCapabilities<'_>"),
        "default delegate must implement the trait:\n{code}"
    );
    assert!(
        !code.contains("vtable_ref.capabilities.is_none()"),
        "registration must not require a defaulted method's vtable slot:\n{code}"
    );
    assert!(
        code.contains("fn render_result(&self) -> std::result::Result<String, my_lib::MyError>"),
        "delegate trait impl must still forward required methods:\n{code}"
    );
}

/// Non-forwardable defaulted methods (`&mut self`, borrowed returns) cannot use the
/// shared guard-and-delegate path, so FFI must make them required vtable entries and
/// populate any borrowed-slice cache instead of emitting a null-slot fallback.
#[test]
fn non_forwardable_defaulted_methods_stay_required_in_ffi_vtable_and_cache() {
    use crate::backends::ffi::trait_bridge::gen_trait_bridge;

    let required = make_method("render_result", TypeRef::String, true, false);
    let optional = make_method(
        "capabilities",
        TypeRef::Named("RendererCapabilities".to_string()),
        false,
        true,
    );
    let mut ref_mut = make_method("mutate", TypeRef::Unit, false, true);
    ref_mut.receiver = Some(ReceiverKind::RefMut);
    let mut borrowed = make_method(
        "supported_mime_types",
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        true,
    );
    borrowed.returns_ref = true;
    let trait_def = make_trait_def("Renderer", vec![required, optional, ref_mut, borrowed]);
    let mut bridge_cfg = sample_bridge_cfg("Renderer");
    bridge_cfg.register_fn = Some("register_renderer".to_string());
    bridge_cfg.registry_getter = Some("my_lib::get_registry".to_string());
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        code.contains("if self.vtable.capabilities.is_none() {"),
        "delegate-safe defaulted method must keep its null-slot guard:\n{code}"
    );
    assert!(
        !code.contains("if self.vtable.mutate.is_none() {") && !code.contains("MlRendererBridgeDefaultMutate"),
        "defaulted &mut self method must not use the default-delegate guard:\n{code}"
    );
    assert!(
        !code.contains("if self.vtable.supported_mime_types.is_none() {")
            && !code.contains("MlRendererBridgeDefaultSupportedMimeTypes"),
        "defaulted returns_ref method must not use the default-delegate guard:\n{code}"
    );
    assert!(
        code.contains("vtable_ref.mutate.is_none()"),
        "registration must require a defaulted &mut self vtable slot:\n{code}"
    );
    assert!(
        code.contains("vtable_ref.supported_mime_types.is_none()"),
        "registration must require a defaulted returns_ref vtable slot:\n{code}"
    );
    assert!(
        !code.contains("vtable_ref.capabilities.is_none()"),
        "registration must leave delegate-safe defaulted slot optional:\n{code}"
    );
    assert!(
        code.contains("supported_mime_types_strs: &'static [&'static str]"),
        "bridge struct must cache the required borrowed-slice result:\n{code}"
    );
    assert!(
        code.contains("self.supported_mime_types_strs") && code.contains("Box::leak"),
        "constructor must populate the borrowed-slice cache:\n{code}"
    );
    assert!(
        code.contains("fn mutate(&mut self)"),
        "FFI trait impl must keep the &mut self receiver signature:\n{code}"
    );
}

/// A defaulted method forwarded through the guard path may call a
/// non-forwardable defaulted `&self`/`returns_ref` method from its Rust default
/// body. FFI emits that method in the bridge impl and requires its vtable slot,
/// so the delegate must route it back through the bridge to reach host overrides
/// just as a direct call does. A `&mut self` method cannot be forwarded from the
/// delegate's `&'a Wrapper` and keeps the Rust default body.
#[test]
fn default_delegate_forwards_bridge_implemented_non_forwardable_defaulted_methods() {
    use crate::backends::ffi::trait_bridge::gen_trait_bridge;

    let optional = make_method(
        "capabilities",
        TypeRef::Named("RendererCapabilities".to_string()),
        false,
        true,
    );
    let mut borrowed = make_method(
        "supported_mime_types",
        TypeRef::Vec(Box::new(TypeRef::String)),
        false,
        true,
    );
    borrowed.returns_ref = true;
    let mut ref_mut = make_method("mutate", TypeRef::Unit, false, true);
    ref_mut.receiver = Some(ReceiverKind::RefMut);
    let trait_def = make_trait_def("Renderer", vec![optional, borrowed, ref_mut]);
    let bridge_cfg = sample_bridge_cfg("Renderer");
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    let marker = "impl my_lib::Renderer for MlRendererBridgeDefaultCapabilities<'_>";
    let start = code.find(marker).expect("default delegate trait impl missing");
    let rest = &code[start..];
    let end = rest.find("\n}\n").map_or(rest.len(), |i| i + 2);
    let delegate = &rest[..end];

    assert!(
        delegate.contains("fn supported_mime_types(&self) -> &[&str]")
            && delegate.contains("my_lib::Renderer::supported_mime_types(self.0)"),
        "FFI default delegate must forward a non-forwardable defaulted returns_ref method:\n{delegate}"
    );
    assert!(
        !delegate.contains("fn mutate") && !delegate.contains("my_lib::Renderer::mutate"),
        "delegate must not forward a &mut self method from its shared &'a Wrapper:\n{delegate}"
    );
}

/// A trait with any required own method outside `&self` cannot support a default
/// delegate: the delegate holds `&'a Wrapper` and cannot forward `&mut self`, owned
/// `self`, or an associated function. FFI must therefore keep its defaulted methods
/// required and emit no guard or delegate for them.
#[test]
fn required_non_shared_ref_method_suppresses_ffi_default_delegates() {
    use crate::backends::ffi::trait_bridge::gen_trait_bridge;

    let required = make_method("render_result", TypeRef::String, true, false);
    let mut mutate = make_method("mutate", TypeRef::Unit, false, false);
    mutate.receiver = Some(ReceiverKind::RefMut);
    let mut consume = make_method("consume", TypeRef::Unit, false, false);
    consume.receiver = Some(ReceiverKind::Owned);
    let mut associated = make_method("associated", TypeRef::Unit, false, false);
    associated.receiver = None;
    let optional = make_method(
        "capabilities",
        TypeRef::Named("RendererCapabilities".to_string()),
        false,
        true,
    );
    let trait_def = make_trait_def("Renderer", vec![required, mutate, consume, associated, optional]);
    let mut bridge_cfg = sample_bridge_cfg("Renderer");
    bridge_cfg.register_fn = Some("register_renderer".to_string());
    bridge_cfg.registry_getter = Some("my_lib::get_registry".to_string());
    let api = sample_api();

    let code = gen_trait_bridge(
        &trait_def,
        &bridge_cfg,
        "ml",
        "my_lib",
        "MyError",
        "MyError::from({msg})",
        None,
        &api,
    );

    assert!(
        !code.contains("MlRendererBridgeDefaultCapabilities"),
        "delegate must not be emitted for a trait with a non-&self required method:\n{code}"
    );
    assert!(
        !code.contains("if self.vtable.capabilities.is_none()"),
        "defaulted method must not take the guard path without a delegate:\n{code}"
    );
    assert!(
        code.contains("vtable_ref.capabilities.is_none()"),
        "defaulted method must be required in registration when no delegate is available:\n{code}"
    );
    assert!(
        code.contains("fn mutate(&mut self)"),
        "required &mut self method must still be emitted in the bridge impl:\n{code}"
    );
    assert!(
        code.contains("fn consume(self)"),
        "required owned self method must still be emitted in the bridge impl:\n{code}"
    );
    assert!(
        code.contains("fn associated()"),
        "required receiverless method must still be emitted in the bridge impl:\n{code}"
    );
}

/// Compiles the emitted vtable, bridge and registration code and drives it the way a C host
/// built against another layout would.
#[test]
fn registration_reads_a_sized_vtable_and_frees_user_data_only_after_success() {
    let trait_def = make_trait_def("Backend", vec![make_method("run", TypeRef::Unit, false, true)]);
    let mut bridge_cfg = sample_bridge_cfg("Backend");
    bridge_cfg.register_fn = Some("register_backend".to_string());
    bridge_cfg.registry_getter = Some("registry".to_string());
    let generator = FfiBridgeGenerator {
        prefix: "ml".to_string(),
        core_import: "my_lib".to_string(),
        type_paths: std::collections::HashMap::new(),
        error_type: "MyError".to_string(),
        plugin_error_constructor: None,
        lifetime_type_names: std::collections::HashSet::new(),
    };
    let spec = crate::codegen::generators::trait_bridge::TraitBridgeSpec {
        trait_def: &trait_def,
        bridge_config: &bridge_cfg,
        core_import: "my_lib",
        wrapper_prefix: "Ml",
        type_paths: std::collections::HashMap::new(),
        lifetime_type_names: std::collections::HashSet::new(),
        error_type: "MyError".to_string(),
        error_constructor: "MyError::from({msg})".to_string(),
    };
    let generated = [
        generator.gen_vtable_struct(&spec),
        generator.gen_bridge_struct(&spec),
        generator.gen_bridge_drop(&spec),
        generator.gen_constructor_impl(&spec),
        generator.gen_registration_fn_impl(&spec),
    ]
    .join("\n");
    let out_error =
        crate::backends::ffi::template_env::render("ffi_set_out_error_helper.jinja", crate::alef_context! {});

    let source = format!(
        r#"#![allow(dead_code)]
use std::sync::Arc;
use std::sync::atomic::{{AtomicBool, AtomicUsize, Ordering}};

mod my_lib {{
    pub trait Backend: Send + Sync {{}}
}}

static REJECT: AtomicBool = AtomicBool::new(false);
static FREED: AtomicUsize = AtomicUsize::new(0);
static REGISTRY: std::sync::Mutex<Registry> = std::sync::Mutex::new(Registry(Vec::new()));

struct Registry(Vec<Arc<dyn my_lib::Backend>>);

impl Registry {{
    fn register(&mut self, backend: Arc<dyn my_lib::Backend>) -> Result<(), String> {{
        if REJECT.load(Ordering::SeqCst) {{
            return Err("rejected".to_string());
        }}
        self.0.push(backend);
        Ok(())
    }}

    fn remove(&mut self, _name: &str) -> Result<(), String> {{
        self.0.clear();
        Ok(())
    }}
}}

struct Lock;

impl Lock {{
    fn write(&self) -> std::sync::MutexGuard<'static, Registry> {{
        REGISTRY.lock().unwrap()
    }}
}}

fn registry() -> Lock {{
    Lock
}}

fn catch_ffi_panic<T>(_fallback: T, body: impl FnOnce() -> T) -> T {{
    body()
}}

{out_error}

{generated}

impl my_lib::Backend for MlBackendBridge {{}}

unsafe extern "C" fn free_string(_: *mut std::ffi::c_char) {{}}

unsafe extern "C" fn free_user_data(_: *mut std::ffi::c_void) {{
    FREED.fetch_add(1, Ordering::SeqCst);
}}

/// A vtable from a host that knows none of the callbacks.
#[repr(C)]
struct Shorter {{
    struct_size: usize,
    free_string: Option<unsafe extern "C" fn(*mut std::ffi::c_char)>,
    free_user_data: Option<unsafe extern "C" fn(*mut std::ffi::c_void)>,
}}

fn register(struct_size: usize) -> i32 {{
    let vtable = Shorter {{ struct_size, free_string: Some(free_string), free_user_data: Some(free_user_data) }};
    let mut error: *mut std::ffi::c_char = std::ptr::null_mut();
    // SAFETY: every pointer is valid for the call, and `struct_size` never exceeds `Shorter`.
    let status = unsafe {{
        ml_register_backend(
            c"host".as_ptr(),
            (&raw const vtable).cast(),
            std::ptr::null(),
            &raw mut error,
        )
    }};
    if !error.is_null() {{
        // SAFETY: the error string was allocated by `CString::into_raw`.
        drop(unsafe {{ std::ffi::CString::from_raw(error) }});
    }}
    status
}}

fn main() {{
    let full = std::mem::size_of::<Shorter>();
    assert!(full < std::mem::size_of::<MlBackendVTable>(), "the host layout must be shorter");

    assert_eq!(register(full), 0, "a shorter vtable is accepted");
    assert_eq!(FREED.load(Ordering::SeqCst), 0, "a registered bridge keeps user_data");
    REGISTRY.lock().unwrap().0.clear();
    assert_eq!(FREED.load(Ordering::SeqCst), 1, "dropping a registered bridge frees user_data");

    assert_eq!(register(full - 1), 1, "a vtable that stops inside the destructors is rejected");
    assert_eq!(FREED.load(Ordering::SeqCst), 1);

    REJECT.store(true, Ordering::SeqCst);
    assert_eq!(register(full), 1, "the registry rejects the bridge");
    assert_eq!(FREED.load(Ordering::SeqCst), 1, "a rejected registration leaves user_data with the caller");
}}
"#
    );

    let directory = tempfile::tempdir().expect("temporary directory");
    let source_path = directory.path().join("vtable.rs");
    let binary_path = directory.path().join("vtable-test");
    std::fs::write(&source_path, source).expect("write harness");
    let compile = std::process::Command::new("rustc")
        .current_dir(directory.path())
        .args(["--edition=2024", "-o"])
        .arg(&binary_path)
        .arg(&source_path)
        .output()
        .expect("run rustc");
    assert!(compile.status.success(), "{}", String::from_utf8_lossy(&compile.stderr));
    let run = std::process::Command::new(&binary_path)
        .current_dir(directory.path())
        .output()
        .expect("run vtable harness");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}
