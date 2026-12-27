use super::*;

fn make_trait_def(name: &str) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("sample_crate::{}", name),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        is_trait: true,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

fn make_bridge_cfg(trait_name: &str, super_trait: Option<&str>) -> TraitBridgeConfig {
    TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: trait_name.to_string(),
        param_name: None,
        type_alias: None,
        exclude_languages: vec![],
        super_trait: super_trait.map(|s| s.to_string()),
        registry_getter: None,
        register_fn: None,

        unregister_fn: None,

        clear_fn: None,
        register_extra_args: None,
        bind_via: crate::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: Vec::new(),
    }
}

#[test]
fn test_interface_contains_lifecycle_when_super_trait_set() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", Some("Plugin"));
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public interface ITextBackend"));
    assert!(content.contains("string Name { get; }"));
    assert!(content.contains("string Version { get; }"));
    assert!(content.contains("void Initialize();"));
    assert!(content.contains("void Shutdown();"));
}

#[test]
fn test_interface_omits_lifecycle_when_super_trait_empty() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public interface ITextBackend"));
    assert!(!content.contains("string Name { get; }"));
}

#[test]
fn test_bridge_class_exists() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public sealed class TextBackendBridge : IDisposable"));
    assert!(content.contains("private delegate void FreeStringFn(IntPtr ptr);"));
    assert!(content.contains("FreeStringCallback"));
    assert!(content.contains("Marshal.FreeCoTaskMem(ptr);"));
}

#[test]
fn test_bool_callback_param_uses_int_boundary_type() {
    let mut trait_def = make_trait_def("Checker");
    trait_def.methods = vec![crate::core::ir::MethodDef {
        name: "check".to_string(),
        params: vec![crate::core::ir::ParamDef {
            name: "enabled".to_string(),
            ty: TypeRef::Primitive(PrimitiveType::Bool),
            optional: false,
            default: None,
            sanitized: false,
            typed_default: None,
            is_ref: false,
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
    }];
    let bridge_cfg = make_bridge_cfg("Checker", None);
    let bridges = vec![("Checker".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["Checker"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("private delegate int CheckFn(IntPtr userData, int enabled);"));
}

#[test]
fn test_registry_no_super_trait_requires_explicit_name_param() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public static class TextBackendRegistry"));
    assert!(content.contains("public static IntPtr Register(ITextBackend impl, string name)"));
    assert!(!content.contains("public static void Unregister(string name)"));
    assert!(!content.contains("impl.Name"));
}

#[test]
fn test_registry_with_super_trait_reads_name_from_impl() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", Some("Plugin"));
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public static class TextBackendRegistry"));
    assert!(content.contains("public static IntPtr Register(ITextBackend impl)"));
    assert!(!content.contains("Register(ITextBackend impl, string name)"));
    assert!(content.contains("impl.Name"));
}

#[test]
fn test_exclude_languages_skips_csharp() {
    let trait_def = make_trait_def("TextBackend");
    let mut bridge_cfg = make_bridge_cfg("TextBackend", None);
    bridge_cfg.exclude_languages = vec!["csharp".to_string()];
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(!content.contains("interface ITextBackend"));
    assert!(!content.contains("class TextBackendBridge"));
}

#[test]
fn test_native_methods_declarations_without_unregister() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content =
        gen_native_methods_trait_bridges("SampleCrate", "sample_crate", &bridges, &visible_types, false, "ulong");

    assert!(content.contains("RegisterTextBackend"));
    assert!(!content.contains("UnregisterTextBackend"));
    assert!(content.contains("[DllImport"));
    assert!(content.contains("sample_crate_register_text_backend"));
    assert!(!content.contains("sample_crate_unregister_text_backend"));
}

#[test]
fn test_native_methods_declarations_with_configured_unregister() {
    let trait_def = make_trait_def("TextBackend");
    let mut bridge_cfg = make_bridge_cfg("TextBackend", None);
    bridge_cfg.register_fn = Some("sample_crate_register_text_backend".to_string());
    bridge_cfg.unregister_fn = Some("sample_crate_unregister_text_backend".to_string());
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content =
        gen_native_methods_trait_bridges("SampleCrate", "sample_crate", &bridges, &visible_types, false, "ulong");

    assert!(content.contains("RegisterTextBackend"));
    assert!(content.contains("UnregisterTextBackend"));
    assert!(content.contains("[DllImport"));
    assert!(content.contains("sample_crate_register_text_backend"));
    assert!(content.contains("sample_crate_unregister_text_backend"));
}

#[test]
fn test_native_methods_register_unregister_use_derived_ffi_symbol_not_alias() {
    let trait_def = make_trait_def("Renderer");
    let mut bridge_cfg = make_bridge_cfg("Renderer", None);
    bridge_cfg.register_fn = Some("register_renderer".to_string());
    bridge_cfg.unregister_fn = Some("unregister_renderer".to_string());
    bridge_cfg.clear_fn = Some("clear_renderers".to_string());
    let bridges = vec![("Renderer".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["Renderer"].into_iter().collect();
    let content =
        gen_native_methods_trait_bridges("SampleCrate", "sample_crate", &bridges, &visible_types, false, "ulong");

    assert!(content.contains("EntryPoint = \"sample_crate_register_renderer\""));
    assert!(content.contains("EntryPoint = \"sample_crate_unregister_renderer\""));
    assert!(content.contains("EntryPoint = \"sample_crate_clear_renderer\""));
    assert!(!content.contains("EntryPoint = \"register_renderer\""));
    assert!(!content.contains("EntryPoint = \"unregister_renderer\""));
    assert!(!content.contains("EntryPoint = \"clear_renderers\""));
    assert!(!content.contains("sample_crate_clear_renderers"));
}

#[test]
fn test_native_methods_clear_uses_derived_ffi_symbol_not_alias() {
    let trait_def = make_trait_def("TextBackend");
    let mut bridge_cfg = make_bridge_cfg("TextBackend", None);
    bridge_cfg.clear_fn = Some("clear_text_backends".to_string());
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content =
        gen_native_methods_trait_bridges("SampleCrate", "sample_crate", &bridges, &visible_types, false, "ulong");

    assert!(content.contains("EntryPoint = \"sample_crate_clear_text_backend\""));
    assert!(!content.contains("sample_crate_clear_text_backends"));
    assert!(!content.contains("EntryPoint = \"clear_text_backends\""));
    assert!(content.contains("ClearTextBackend("));
}

#[test]
fn test_native_methods_omits_clear_when_not_configured() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content =
        gen_native_methods_trait_bridges("SampleCrate", "sample_crate", &bridges, &visible_types, false, "ulong");

    assert!(!content.contains("sample_crate_clear_text_backend"));
    assert!(!content.contains("ClearTextBackend("));
}

#[test]
fn test_registry_emits_clear_when_configured() {
    let trait_def = make_trait_def("TextBackend");
    let mut bridge_cfg = make_bridge_cfg("TextBackend", None);
    bridge_cfg.clear_fn = Some("clear_text_backends".to_string());
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public static void Clear()"));
    assert!(content.contains("NativeMethods.ClearTextBackend(out var outError)"));
}

#[test]
fn test_registry_omits_clear_when_not_configured() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(!content.contains("NativeMethods.ClearTextBackend("));
}

#[test]
fn test_registry_emits_unregister_when_configured() {
    let trait_def = make_trait_def("TextBackend");
    let mut bridge_cfg = make_bridge_cfg("TextBackend", None);
    bridge_cfg.unregister_fn = Some("sample_crate_unregister_text_backend".to_string());
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public static class TextBackendRegistry"));
    assert!(content.contains("public static void Unregister(string name)"));
    assert!(content.contains("NativeMethods.UnregisterTextBackend(name, out var outError)"));
}

#[test]
fn test_registry_omits_unregister_when_not_configured() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public static class TextBackendRegistry"));
    assert!(!content.contains("public static void Unregister(string name)"));
    assert!(!content.contains("NativeMethods.UnregisterTextBackend"));
}

/// Regression (#114): the `[UnmanagedFunctionPointer]` delegate type for a Bytes parameter
/// must include `UIntPtr {name}Len` immediately after the `IntPtr {name}` field.
/// The callback marshalling must use `Marshal.Copy(ptr, dst, 0, len)` rather than reading
/// bytes as a NUL-terminated JSON string, which silently truncates payloads containing 0x00.
#[test]
fn test_bridge_delegate_bytes_param_includes_len_companion() {
    let mut trait_def = make_trait_def("Processor");
    trait_def.methods.push(crate::core::ir::MethodDef {
        name: "ingest".to_string(),
        params: vec![crate::core::ir::ParamDef {
            name: "payload".to_string(),
            ty: TypeRef::Bytes,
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
    });
    let bridge_cfg = make_bridge_cfg("Processor", None);
    let bridges = vec![("Processor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["Processor"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        content.contains("UIntPtr payloadLen"),
        "delegate signature must include `UIntPtr payloadLen` for Bytes param;\nactual:\n{content}"
    );
    assert!(
        content.contains("Marshal.Copy(payload"),
        "callback must use Marshal.Copy for Bytes param;\nactual:\n{content}"
    );
    assert!(
        !content.contains("MarshalBytesFromIntPtr"),
        "callback must not use MarshalBytesFromIntPtr;\nactual:\n{content}"
    );
}

#[test]
fn test_bridge_class_has_register_static_method_with_super_trait() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", Some("Plugin"));
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public sealed class TextBackendBridge : IDisposable"));
    assert!(content.contains("public static IntPtr Register(ITextBackend impl)"));
    assert!(content.contains("var name = impl.Name;"));
}

#[test]
fn test_bridge_class_has_register_static_method_without_super_trait() {
    let trait_def = make_trait_def("TextBackend");
    let bridge_cfg = make_bridge_cfg("TextBackend", None);
    let bridges = vec![("TextBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["TextBackend"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("public sealed class TextBackendBridge : IDisposable"));
    assert!(content.contains("public static IntPtr Register(ITextBackend impl, string name)"));
}

/// Regression: enum return types are visible in the interface, so the interface
/// declares the actual enum type. The callback receives the enum and must serialize it
/// using .ToFfiJson() extension method.
#[test]
fn test_trait_method_enum_return_uses_toffijson_serialization() {
    let mut trait_def = make_trait_def("PostProcessor");
    trait_def.methods.push(crate::core::ir::MethodDef {
        name: "processing_stage".to_string(),
        params: vec![],
        return_type: TypeRef::Named("ProcessingStage".to_string()),
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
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
    });
    let bridge_cfg = make_bridge_cfg("PostProcessor", Some("Plugin"));
    let bridges = vec![("PostProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["PostProcessor", "ProcessingStage"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(content.contains("ProcessingStage ProcessingStage { get; }"));
    assert!(content.contains("methodResult.ToFfiJson()"));
    assert!(!content.contains("ToJsonString(methodResult)"));
}

#[test]
fn should_hand_a_string_result_to_rust_without_json_encoding_it() {
    let mut trait_def = make_trait_def("TextProcessor");
    trait_def.methods.push(crate::core::ir::MethodDef {
        name: "process".to_string(),
        return_type: TypeRef::String,
        error_type: Some("SampleError".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..Default::default()
    });
    let bridge_cfg = make_bridge_cfg("TextProcessor", Some("Plugin"));
    let bridges = vec![("TextProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = HashSet::new();

    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        content.contains("methodResult"),
        "the method slot must be generated:\n{content}"
    );
    assert!(
        !content.contains("ToJsonString(methodResult)"),
        "a JSON-encoded string reaches Rust with its quotes:\n{content}"
    );
}

#[test]
fn bridge_adapter_implements_hand_authored_interface_for_text_processor() {
    let trait_def = make_trait_def("TextProcessor");
    let bridge_cfg = make_bridge_cfg("TextProcessor", Some("Plugin"));
    let bridges = vec![("TextProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = HashSet::new();
    let result = gen_bridge_adapters_file("SampleCrate", &bridges, &visible_types);
    let (filename, content) = result.expect("gen_bridge_adapters_file should return Some for non-empty bridges");

    assert_eq!(filename, "BridgeAdapters.cs");
    assert!(
        content.contains("sealed class _TextProcessorBridgeAdapter : ITextProcessor"),
        "adapter must declare conformance to ITextProcessor;\nactual:\n{content}"
    );
}

#[test]
fn bridge_adapter_delegates_to_inner_impl_for_asset_loader() {
    let trait_def = make_trait_def("AssetLoader");
    let bridge_cfg = make_bridge_cfg("AssetLoader", Some("Plugin"));
    let bridges = vec![("AssetLoader".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = HashSet::new();
    let result = gen_bridge_adapters_file("SampleCrate", &bridges, &visible_types);
    let (filename, content) = result.expect("gen_bridge_adapters_file must return Some");

    assert_eq!(filename, "BridgeAdapters.cs");
    assert!(
        content.contains("sealed class _AssetLoaderBridgeAdapter : IAssetLoader"),
        "adapter must declare conformance to IAssetLoader;\nactual:\n{content}"
    );
}

/// Ordered slot-comment identities the bridge class writes, e.g. `["name_fn", "process_image_fn"]`.
///
/// Read back out of the emitted C# rather than off the returned slot list so the two are
/// independent witnesses of the same layout.
fn emitted_slot_comments(content: &str) -> Vec<String> {
    content
        .lines()
        .filter_map(|line| line.trim().strip_prefix("// Slot "))
        .filter_map(|rest| rest.split_once(": "))
        .map(|(_, name)| name.to_string())
        .collect()
}

fn make_method(name: &str, return_type: TypeRef) -> crate::core::ir::MethodDef {
    crate::core::ir::MethodDef {
        name: name.to_string(),
        return_type,
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        cfg: None,
        ..crate::core::ir::MethodDef::default()
    }
}

fn ocr_shaped_trait() -> TypeDef {
    let mut trait_def = make_trait_def("OcrBackend");
    trait_def.methods = vec![
        make_method("supports_language", TypeRef::Primitive(PrimitiveType::Bool)),
        make_method("backend_type", TypeRef::Named("OcrBackendType".to_string())),
        make_method("supported_languages", TypeRef::Vec(Box::new(TypeRef::String))),
    ];
    trait_def
}

#[test]
fn vtable_slots_follow_rust_vtable_field_order() {
    let trait_def = ocr_shaped_trait();
    let bridge_cfg = make_bridge_cfg("OcrBackend", Some("Plugin"));
    let bridges = vec![("OcrBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["OcrBackend", "OcrBackendType"].into_iter().collect();

    let emitted = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types);

    assert_eq!(
        emitted.vtable_slot_names,
        vec![(
            "OcrBackend".to_string(),
            vec![
                "free_string".to_string(),
                "free_user_data".to_string(),
                "name_fn".to_string(),
                "version_fn".to_string(),
                "initialize_fn".to_string(),
                "shutdown_fn".to_string(),
                "supports_language".to_string(),
                "backend_type".to_string(),
                "supported_languages".to_string(),
            ]
        )],
        "C# must claim one slot per Rust vtable field, in Rust declaration order"
    );
    assert_eq!(
        emitted.vtable_slot_names[0].1,
        crate::codegen::generators::trait_bridge::vtable_slot_names(&trait_def, true, &[]),
        "the emitted layout must be exactly the Rust vtable struct's field order"
    );
    assert_eq!(
        emitted_slot_comments(&emitted.content),
        vec![
            "free_string",
            "free_user_data",
            "name_fn",
            "version_fn",
            "initialize_fn",
            "shutdown_fn",
            "supports_language_fn",
            "backend_type_fn",
            "supported_languages_fn",
        ],
        "each slot must be written once, at its own index, in declaration order"
    );
    assert!(
        emitted.content.contains("Marshal.AllocHGlobal(IntPtr.Size * 10)"),
        "the block must be exactly as wide as the number of slots written into it;\nactual:\n{}",
        emitted.content
    );
}

/// Regression: `ffi_skip_methods` removes a method from the Rust vtable struct, so C# must
/// not keep writing a slot for it. An extra slot shifts every later function pointer one word
/// right, so Rust reads `free_user_data` out of the `free_string` slot.
#[test]
fn ffi_skip_methods_do_not_claim_a_vtable_slot() {
    let trait_def = ocr_shaped_trait();
    let mut bridge_cfg = make_bridge_cfg("OcrBackend", Some("Plugin"));
    bridge_cfg.ffi_skip_methods = vec!["backend_type".to_string()];
    let bridges = vec![("OcrBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["OcrBackend", "OcrBackendType"].into_iter().collect();

    let emitted = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types);

    assert_eq!(
        emitted.vtable_slot_names[0].1,
        vec![
            "free_string",
            "free_user_data",
            "name_fn",
            "version_fn",
            "initialize_fn",
            "shutdown_fn",
            "supports_language",
            "supported_languages",
        ],
        "a skipped method is absent from the C ABI, so it must not occupy a C# slot"
    );
    assert_eq!(
        emitted_slot_comments(&emitted.content),
        vec![
            "free_string",
            "free_user_data",
            "name_fn",
            "version_fn",
            "initialize_fn",
            "shutdown_fn",
            "supports_language_fn",
            "supported_languages_fn",
        ],
        "the skipped method must not be written into the block either"
    );
    assert!(
        emitted.content.contains("Marshal.AllocHGlobal(IntPtr.Size * 9)"),
        "the block must shrink with the slot list;\nactual:\n{}",
        emitted.content
    );
    assert!(
        !emitted.content.contains("BackendTypeFn"),
        "a skipped method must not get a delegate, a callback, or an interface member;\nactual:\n{}",
        emitted.content
    );
    assert!(
        !emitted.content.contains("BackendType"),
        "a skipped method must not survive anywhere in the bridge;\nactual:\n{}",
        emitted.content
    );
}

/// A super-trait method reaching the trait's own IR method list is served by the four fixed
/// leading plugin slots, so it must not also claim a per-method slot.
#[test]
fn super_trait_sourced_method_does_not_claim_a_vtable_slot() {
    let mut trait_def = ocr_shaped_trait();
    let mut inherited = make_method("initialize", TypeRef::Unit);
    inherited.trait_source = Some("Plugin".to_string());
    trait_def.methods.insert(0, inherited);
    let bridge_cfg = make_bridge_cfg("OcrBackend", Some("Plugin"));
    let bridges = vec![("OcrBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["OcrBackend", "OcrBackendType"].into_iter().collect();

    let emitted = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types);

    assert_eq!(
        emitted.vtable_slot_names[0].1,
        crate::codegen::generators::trait_bridge::vtable_slot_names(&trait_def, true, &[]),
        "an inherited method must not add a ninth slot ahead of the trait's own methods"
    );
    assert_eq!(
        emitted_slot_comments(&emitted.content).len(),
        9,
        "the inherited method is already covered by initialize_fn;\nactual:\n{}",
        emitted.content
    );
    assert_eq!(
        emitted.content.matches("void Initialize();").count(),
        1,
        "the interface must declare Initialize once, from the plugin lifecycle block;\nactual:\n{}",
        emitted.content
    );
}

#[test]
fn bridge_adapter_omits_methods_that_have_no_vtable_slot() {
    let trait_def = ocr_shaped_trait();
    let mut bridge_cfg = make_bridge_cfg("OcrBackend", Some("Plugin"));
    bridge_cfg.ffi_skip_methods = vec!["backend_type".to_string()];
    let bridges = vec![("OcrBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["OcrBackend", "OcrBackendType"].into_iter().collect();

    let (_filename, content) =
        gen_bridge_adapters_file("SampleCrate", &bridges, &visible_types).expect("adapters file");

    assert!(
        content.contains("_impl.SupportsLanguage"),
        "the adapter must still forward the methods the interface declares;\nactual:\n{content}"
    );
    assert!(
        !content.contains("BackendType"),
        "forwarding a method the interface does not declare would not compile;\nactual:\n{content}"
    );
}

/// #1049 / host write-back: the C# delegate and callback for a `&mut` post-processor document
/// must declare the `out_document` reply slot after the document argument, the vtable slot must
/// be assigned that callback, and the callback must marshal the mutated managed document into it.
#[test]
fn writeback_callback_declares_out_param_and_marshals_document() {
    let mut trait_def = make_trait_def("PostProcessor");
    trait_def.methods = vec![writeback_method(true)];
    let bridge_cfg = make_bridge_cfg("PostProcessor", None);
    let bridges = vec![("PostProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["PostProcessor", "Document"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        content.contains(
            "private delegate int ProcessFn(IntPtr userData, IntPtr document, IntPtr outDocument, out IntPtr outError);"
        ),
        "delegate must declare the reply slot after the document and trailing outError;\nactual:\n{content}"
    );
    assert!(
        content.contains(
            "private int ProcessFnCallback(IntPtr userData, IntPtr document, IntPtr outDocument, out IntPtr outError)"
        ),
        "callback must declare the reply slot after the document and trailing outError;\nactual:\n{content}"
    );
    assert!(
        content.contains("Document Process(Document Document)"),
        "interface must let the host return the updated document;\nactual:\n{content}"
    );
    assert!(
        content.contains("var methodResult = bridge._impl.Process(managed_document)"),
        "callback must capture the host's returned document;\nactual:\n{content}"
    );
    assert!(
        content.contains("var processFn = new ProcessFn(ProcessFnCallback);"),
        "vtable slot must pass the callback trampoline;\nactual:\n{content}"
    );
    assert!(
        content.contains("Marshal.WriteIntPtr(")
            && content.contains("outDocument,")
            && content.contains("Marshal.StringToCoTaskMemUTF8(__wb_json)"),
        "callback must marshal the mutated document into the reply slot;\nactual:\n{content}"
    );
}

/// A written-back parameter that is not the last one must still place its `out` slot directly
/// after that parameter (matching the C vtable), before later parameters and trailing outError.
#[test]
fn writeback_param_not_last_keeps_vtable_order() {
    let mut trait_def = make_trait_def("PostProcessor");
    let mut method = writeback_method(true);
    method.params.push(crate::core::ir::ParamDef {
        name: "config".to_string(),
        ty: TypeRef::Named("Config".to_string()),
        ..Default::default()
    });
    trait_def.methods = vec![method];
    let bridge_cfg = make_bridge_cfg("PostProcessor", None);
    let bridges = vec![("PostProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["PostProcessor", "Document", "Config"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        content.contains(
            "private int ProcessFnCallback(IntPtr userData, IntPtr document, IntPtr outDocument, IntPtr config, out IntPtr outError)"
        ),
        "outDocument must follow document, not config;\nactual:\n{content}"
    );
}

/// A shared (`&Document`) post-processor must keep the pre-fix signature.
#[test]
fn non_mut_csharp_callback_has_no_writeback_slot() {
    let mut trait_def = make_trait_def("PostProcessor");
    trait_def.methods = vec![writeback_method(false)];
    let bridge_cfg = make_bridge_cfg("PostProcessor", None);
    let bridges = vec![("PostProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["PostProcessor", "Document"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        !content.contains("outDocument != IntPtr.Zero") && !content.contains("__wb_json"),
        "a shared document param must not gain a reply path;\nactual:\n{content}"
    );
}

fn writeback_method(is_mut: bool) -> crate::core::ir::MethodDef {
    crate::core::ir::MethodDef {
        name: "process".to_string(),
        params: vec![crate::core::ir::ParamDef {
            name: "document".to_string(),
            ty: TypeRef::Named("Document".to_string()),
            is_ref: true,
            is_mut,
            ..Default::default()
        }],
        return_type: TypeRef::Unit,
        error_type: Some("Error".to_string()),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..Default::default()
    }
}

#[test]
fn defaulted_method_is_optional_capability_interface_and_nil_vtable_slot_when_absent() {
    let mut required = make_method("render_result", TypeRef::String);
    required.params = vec![crate::core::ir::ParamDef {
        name: "result".to_string(),
        ty: TypeRef::Named("ExtractedDocument".to_string()),
        ..Default::default()
    }];
    let mut optional = make_method("capabilities", TypeRef::Named("RendererCapabilities".to_string()));
    optional.has_default_impl = true;
    let mut trait_def = make_trait_def("Renderer");
    trait_def.methods = vec![required, optional];
    let bridge_cfg = make_bridge_cfg("Renderer", Some("Plugin"));
    let bridges = vec![("Renderer".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["Renderer", "ExtractedDocument", "RendererCapabilities"]
        .into_iter()
        .collect();

    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    let main_start = content.find("public interface IRenderer").expect("main interface");
    let main_end = content[main_start..].find("\n}").expect("interface end") + main_start;
    let main_interface = &content[main_start..main_end];
    assert!(
        main_interface.contains("string RenderResult(ExtractedDocument Result);"),
        "required method must stay on the main interface:\n{main_interface}"
    );
    assert!(
        !main_interface.contains("RendererCapabilities Capabilities { get; }"),
        "defaulted method must not be required on the main interface:\n{main_interface}"
    );
    assert!(
        content.contains("public interface IRenderer : IRendererCapabilitiesProvider {"),
        "main interface must extend the optional capability interface so old implementations keep compiling:\n{content}"
    );
    assert!(
        content.contains("public interface IRendererCapabilitiesProvider {"),
        "defaulted method must be exposed through an optional capability interface:\n{content}"
    );
    assert!(
        content.contains("RendererCapabilities Capabilities => throw new global::System.NotSupportedException"),
        "capability interface must default the optional member so new hosts compile without it:\n{content}"
    );
    assert!(
        main_interface
            .contains("new RendererCapabilities Capabilities => ((IRendererCapabilitiesProvider)this).Capabilities;"),
        "main interface must also declare the defaulted member so explicit implementations keep compiling:\n{main_interface}"
    );
    assert!(
        content.contains(
            "if (TraitBridgeOptionalMembers.IsOverridden(_impl, typeof(IRenderer), typeof(IRendererCapabilitiesProvider), \"Capabilities\")) {"
        ),
        "vtable setup must reflect whether the implementation overrides the optional member:\n{content}"
    );
    assert!(
        content.contains("OverridesMember(implementation, traitInterface, memberName)")
            && content.contains("OverridesMember(implementation, providerInterface, memberName)"),
        "override detection must inspect both the main and provider interface maps:\n{content}"
    );
    assert!(
        content.contains("var capabilitiesFn = new CapabilitiesFn(CapabilitiesFnCallback);"),
        "provider-present branch must register the callback delegate:\n{content}"
    );
    let ptr_size = std::mem::size_of::<*const ()>();
    // Slots: struct_size, free_string, free_user_data, name, version, initialize, shutdown,
    // render_result, capabilities.
    let nil_slot = format!("WriteIntPtr(_vtable, {}, IntPtr.Zero)", 8 * ptr_size);
    assert!(
        content.contains(&nil_slot),
        "provider-absent branch must explicitly leave the vtable slot nil:\n{content}"
    );
    assert!(
        content.contains("((IRenderer)bridge._impl).Capabilities"),
        "callback must dispatch through the main interface so explicit implementations resolve:\n{content}"
    );

    let (_filename, adapters) =
        gen_bridge_adapters_file("SampleCrate", &bridges, &visible_types).expect("adapter file");
    assert!(
        adapters.contains("_impl.RenderResult("),
        "adapter must still forward required methods:\n{adapters}"
    );
    assert!(
        !adapters.contains("Capabilities"),
        "adapter must not forward a defaulted method the main interface does not declare:\n{adapters}"
    );
}

#[test]
fn defaulted_ocr_backend_member_keeps_explicit_main_interface_implementation_shape() {
    let mut trait_def = ocr_shaped_trait();
    trait_def.methods[2].has_default_impl = true;
    let bridge_cfg = make_bridge_cfg("OcrBackend", None);
    let bridges = vec![("OcrBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["OcrBackend", "OcrBackendType"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        content.contains("public interface IOcrBackend : IOcrBackendSupportedLanguagesProvider {"),
        "main interface must inherit the provider interface:\n{content}"
    );
    assert!(
        content.contains(
            "new List<string> SupportedLanguages => ((IOcrBackendSupportedLanguagesProvider)this).SupportedLanguages;"
        ),
        "main interface must declare the defaulted member so `IOcrBackend.SupportedLanguages` explicit implementations compile:\n{content}"
    );
    assert!(
        content.contains(
            "if (TraitBridgeOptionalMembers.IsOverridden(_impl, typeof(IOcrBackend), typeof(IOcrBackendSupportedLanguagesProvider), \"SupportedLanguages\")) {"
        ),
        "vtable slot must detect overrides through both interface maps:\n{content}"
    );
    assert!(
        content.contains("((IOcrBackend)bridge._impl).SupportedLanguages")
            && !content.contains("((IOcrBackendSupportedLanguagesProvider)bridge._impl)"),
        "callback must dispatch through the main interface so old explicit implementations run:\n{content}"
    );
}

#[test]
fn defaulted_method_with_params_uses_provider_cast_in_method_callback() {
    let mut optional = make_method("render_note", TypeRef::String);
    optional.params = vec![crate::core::ir::ParamDef {
        name: "text".to_string(),
        ty: TypeRef::String,
        ..Default::default()
    }];
    optional.has_default_impl = true;
    let mut trait_def = make_trait_def("Renderer");
    trait_def.methods = vec![optional];
    let bridge_cfg = make_bridge_cfg("Renderer", None);
    let bridges = vec![("Renderer".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["Renderer"].into_iter().collect();

    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        content.contains("public interface IRendererRenderNoteProvider {"),
        "defaulted method provider interface missing:\n{content}"
    );
    assert!(
        content.contains("public interface IRenderer : IRendererRenderNoteProvider {"),
        "main interface must extend the provider interface:\n{content}"
    );
    assert!(
        content.contains("string RenderNote(string Text) => throw new global::System.NotSupportedException"),
        "provider method must have a default implementation:\n{content}"
    );
    assert!(
        content.contains("new string RenderNote(string Text) => ((IRendererRenderNoteProvider)this).RenderNote(Text);"),
        "main interface must forward the defaulted method so explicit implementations keep compiling:\n{content}"
    );
    assert!(
        content.contains("((IRenderer)bridge._impl).RenderNote("),
        "callback for a defaulted method with params must cast to the main interface:\n{content}"
    );
}

/// A defaulted `&mut self` or borrowed-return method cannot use the shared
/// default-delegate machinery, so C# must keep it on the required interface and
/// populate its vtable slot unconditionally.
#[test]
fn non_forwardable_defaulted_methods_stay_required_in_interface_vtable_and_adapter() {
    let mut mutate = make_method("mutate", TypeRef::Unit);
    mutate.receiver = Some(crate::core::ir::ReceiverKind::RefMut);
    mutate.has_default_impl = true;
    let mut supported = make_method("supported_mime_types", TypeRef::Vec(Box::new(TypeRef::String)));
    supported.returns_ref = true;
    supported.has_default_impl = true;
    let mut optional = make_method("capabilities", TypeRef::Named("RendererCapabilities".to_string()));
    optional.has_default_impl = true;

    let mut trait_def = make_trait_def("Renderer");
    trait_def.methods = vec![mutate, supported, optional];
    let bridge_cfg = make_bridge_cfg("Renderer", None);
    let bridges = vec![("Renderer".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["Renderer", "RendererCapabilities"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    let main_start = content.find("public interface IRenderer").expect("main interface");
    let main_end = content[main_start..].find("\n}").expect("interface end") + main_start;
    let main_interface = &content[main_start..main_end];
    assert!(
        main_interface.contains("void Mutate();"),
        "defaulted &mut self must stay required on the main interface:\n{main_interface}"
    );
    assert!(
        main_interface.contains("List<string> SupportedMimeTypes { get; }"),
        "defaulted returns_ref method must stay required on the main interface:\n{main_interface}"
    );
    assert!(
        !main_interface.contains("RendererCapabilities Capabilities { get; }"),
        "delegate-safe defaulted method must remain optional:\n{main_interface}"
    );
    assert!(
        content.contains("public interface IRendererCapabilitiesProvider {"),
        "eligible defaulted method must retain its optional provider interface:\n{content}"
    );
    assert!(
        !content.contains("IRendererMutateProvider") && !content.contains("IRendererSupportedMimeTypesProvider"),
        "non-forwardable defaulted methods must not get optional provider interfaces:\n{content}"
    );
    assert!(
        !content.contains("IsOverridden(_impl, typeof(IRenderer), typeof(IRendererMutateProvider)")
            && !content.contains("IsOverridden(_impl, typeof(IRenderer), typeof(IRendererSupportedMimeTypesProvider)"),
        "non-forwardable vtable slots must not be conditionally nil:\n{content}"
    );
    assert!(
        content.contains("var mutateFn = new MutateFn(MutateFnCallback);")
            && content.contains("var supportedMimeTypesFn = new SupportedMimeTypesFn(SupportedMimeTypesFnCallback);"),
        "non-forwardable vtable slots must be assigned unconditionally:\n{content}"
    );
    assert!(
        content.contains("bridge._impl.Mutate();")
            && content.contains("var methodResult = bridge._impl.SupportedMimeTypes;"),
        "callbacks must invoke non-forwardable defaulted methods directly:\n{content}"
    );
    assert!(
        !content.contains("((IRendererMutateProvider)bridge._impl)")
            && !content.contains("((IRendererSupportedMimeTypesProvider)bridge._impl)"),
        "callbacks must not cast non-forwardable methods to provider interfaces:\n{content}"
    );

    let (_filename, adapters) =
        gen_bridge_adapters_file("SampleCrate", &bridges, &visible_types).expect("adapter file");
    assert!(
        adapters.contains("_impl.Mutate()") && adapters.contains("_impl.SupportedMimeTypes"),
        "adapter must forward non-forwardable defaulted methods that stay on the main interface:\n{adapters}"
    );
}

/// The generated adapter wraps a user implementation; the bridge must unwrap it before
/// probing/casting optional provider interfaces so adapter-wrapped overrides survive.
#[test]
fn bridge_adapter_unwraps_inner_impl_preserving_optional_provider_overrides() {
    let mut optional = make_method("capabilities", TypeRef::Named("RendererCapabilities".to_string()));
    optional.has_default_impl = true;
    let mut trait_def = make_trait_def("Renderer");
    trait_def.methods = vec![optional];
    let bridge_cfg = make_bridge_cfg("Renderer", None);
    let bridges = vec![("Renderer".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["Renderer", "RendererCapabilities"].into_iter().collect();

    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;
    assert!(
        content.contains("internal interface IBridgeAdapterAccessor {"),
        "shared adapter accessor interface must be declared:\n{content}"
    );
    assert!(
        content.contains(
            "while (impl is IBridgeAdapterAccessor accessor && accessor.InnerImplementation is IRenderer inner)"
        ),
        "bridge constructor must unwrap the adapter before provider probing/casting:\n{content}"
    );
    assert!(
        content.contains(
            "if (TraitBridgeOptionalMembers.IsOverridden(_impl, typeof(IRenderer), typeof(IRendererCapabilitiesProvider), \"Capabilities\")) {"
        ),
        "unwrapped implementation must be the provider probe target:\n{content}"
    );
    assert!(
        content.contains("((IRenderer)bridge._impl).Capabilities"),
        "unwrapped implementation must be the callback cast target:\n{content}"
    );

    let (_filename, adapters) =
        gen_bridge_adapters_file("SampleCrate", &bridges, &visible_types).expect("adapter file");
    assert!(
        adapters.contains("public sealed class _RendererBridgeAdapter : IRenderer, IBridgeAdapterAccessor"),
        "adapter must expose the accessor interface:\n{adapters}"
    );
    assert!(
        adapters.contains("object IBridgeAdapterAccessor.InnerImplementation => _impl;"),
        "adapter must expose its wrapped implementation:\n{adapters}"
    );
}

/// A trait with any required own method outside `&self` cannot support default
/// delegates, so C# must keep its defaulted methods on the required interface and
/// populate their vtable slots unconditionally.
#[test]
fn required_non_shared_ref_method_keeps_defaulted_method_required() {
    let mut required = make_method("render_result", TypeRef::String);
    required.params = vec![crate::core::ir::ParamDef {
        name: "result".to_string(),
        ty: TypeRef::Named("ExtractedDocument".to_string()),
        is_ref: true,
        ..Default::default()
    }];
    let mut mutate = make_method("mutate", TypeRef::Unit);
    mutate.receiver = Some(crate::core::ir::ReceiverKind::RefMut);
    let mut consume = make_method("consume", TypeRef::Unit);
    consume.receiver = Some(crate::core::ir::ReceiverKind::Owned);
    let mut associated = make_method("associated", TypeRef::Unit);
    associated.receiver = None;
    let mut optional = make_method("capabilities", TypeRef::Named("RendererCapabilities".to_string()));
    optional.has_default_impl = true;

    let mut trait_def = make_trait_def("Renderer");
    trait_def.methods = vec![required, mutate, consume, associated, optional];
    let bridge_cfg = make_bridge_cfg("Renderer", None);
    let bridges = vec![("Renderer".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["Renderer", "ExtractedDocument", "RendererCapabilities"]
        .into_iter()
        .collect();

    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    let main_start = content.find("public interface IRenderer {").expect("main interface");
    let main_end = content[main_start..].find("\n}").expect("interface end") + main_start;
    let main_interface = &content[main_start..main_end];
    assert!(
        main_interface.contains("void Mutate();")
            && main_interface.contains("void Consume();")
            && main_interface.contains("void Associated();"),
        "required non-&self methods must stay on the main interface:\n{main_interface}"
    );
    assert!(
        main_interface.contains("RendererCapabilities Capabilities { get; }"),
        "defaulted method must become required when no delegate is available:\n{main_interface}"
    );
    assert!(
        !content.contains("IRendererCapabilitiesProvider"),
        "no optional provider interface may be emitted for a delegate-incapable trait:\n{content}"
    );
    assert!(
        !content.contains("IsOverridden(_impl"),
        "vtable slot must be assigned unconditionally:\n{content}"
    );
    assert!(
        content.contains("var capabilitiesFn = new CapabilitiesFn(CapabilitiesFnCallback);"),
        "callback delegate must be registered unconditionally:\n{content}"
    );
    assert!(
        content.contains("bridge._impl.Capabilities")
            && !content.contains("((IRenderer)bridge._impl)")
            && !content.contains("((IRendererCapabilitiesProvider)bridge._impl)"),
        "callback must invoke the method directly on the main interface:\n{content}"
    );

    let (_filename, adapters) =
        gen_bridge_adapters_file("SampleCrate", &bridges, &visible_types).expect("adapter file");
    assert!(
        adapters.contains("_impl.Capabilities"),
        "adapter must forward the defaulted method now required by the interface:\n{adapters}"
    );
}

#[test]
fn writeback_null_return_skips_out_slot() {
    let mut trait_def = make_trait_def("PostProcessor");
    trait_def.methods = vec![writeback_method(true)];
    let bridge_cfg = make_bridge_cfg("PostProcessor", None);
    let bridges = vec![("PostProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["PostProcessor", "Document"].into_iter().collect();
    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert!(
        content.contains("if (outDocument != IntPtr.Zero && methodResult != null)"),
        "a null host return must leave the out slot untouched;\nactual:\n{content}"
    );
    assert!(
        !content.contains("\"null\""),
        "must not serialise a literal null document;\nactual:\n{content}"
    );
}

#[test]
fn writeback_opaque_mut_param_is_not_written_back() {
    let mut trait_def = make_trait_def("PostProcessor");
    trait_def.methods = vec![writeback_method(true)];
    let bridge_cfg = make_bridge_cfg("PostProcessor", None);
    let bridges = vec![("PostProcessor".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["PostProcessor", "Document"].into_iter().collect();
    let opaque: HashSet<String> = ["Document".to_string()].into_iter().collect();
    let content = gen_trait_bridges_file_with_opaque(
        "SampleCrate",
        "sample_crate",
        &bridges,
        &visible_types,
        &opaque,
        &Default::default(),
    )
    .content;

    assert!(
        !content.contains("outDocument != IntPtr.Zero") && !content.contains("__wb_json"),
        "an opaque handle must not use the JSON write-back channel;\nactual:\n{content}"
    );
}

fn render_bridge(method: crate::core::ir::MethodDef, opaque: &[&str]) -> String {
    let mut trait_def = make_trait_def("Checker");
    trait_def.methods = vec![method];
    let bridge_cfg = make_bridge_cfg("Checker", None);
    let bridges = vec![("Checker".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = ["Checker", "Handle"].into_iter().collect();
    let opaque: HashSet<String> = opaque.iter().map(|name| (*name).to_string()).collect();
    gen_trait_bridges_file_with_opaque(
        "SampleCrate",
        "sample_crate",
        &bridges,
        &visible_types,
        &opaque,
        &Default::default(),
    )
    .content
}

#[test]
fn opaque_mut_param_keeps_the_native_reply_slot_without_writing_it() {
    let mut method = make_method("process", TypeRef::Unit);
    method.params = vec![crate::core::ir::ParamDef {
        name: "document".to_string(),
        ty: TypeRef::Named("Handle".to_string()),
        is_ref: true,
        is_mut: true,
        ..Default::default()
    }];
    let content = render_bridge(method, &["Handle"]);

    assert!(content.contains("void Process(Handle Document);"), "{content}");
    assert!(
        content.contains("IntPtr document, IntPtr outDocument)"),
        "the Rust vtable always passes the reply slot:\n{content}"
    );
    assert!(!content.contains("__wb_json"), "{content}");
}

#[test]
fn fallible_primitive_property_is_read_without_parentheses() {
    let mut method = make_method("ready", TypeRef::Primitive(PrimitiveType::Bool));
    method.error_type = Some("Error".to_string());
    let content = render_bridge(method, &[]);

    assert!(content.contains("bool Ready { get; }"), "{content}");
    assert!(content.contains("var methodResult = bridge._impl.Ready;"), "{content}");
    assert!(!content.contains("_impl.Ready()"), "{content}");
}

#[test]
fn a_byte_buffer_return_crosses_with_its_length() {
    let content = render_bridge(make_method("payload", TypeRef::Bytes), &[]);
    assert!(
        content.contains("out IntPtr outResult, out UIntPtr outResultLen, out IntPtr outError"),
        "{content}"
    );
    assert!(
        content.contains("outResultLen = (UIntPtr)__result_bytes.Length;"),
        "{content}"
    );
    assert!(!content.contains("ToJsonString(methodResult)"), "{content}");
}

#[test]
fn optional_and_fallible_scalar_returns_cross_through_out_result() {
    let mut fallible_duration = make_method("payload", TypeRef::Duration);
    fallible_duration.error_type = Some("Error".to_string());
    for method in [
        fallible_duration,
        make_method("payload", TypeRef::Optional(Box::new(TypeRef::String))),
        make_method(
            "payload",
            TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U32))),
        ),
    ] {
        let return_type = method.return_type.clone();
        let content = render_bridge(method, &[]);
        assert!(content.contains("out IntPtr outResult"), "{return_type:?}:\n{content}");
        assert!(
            content.contains("ToJsonString(methodResult)"),
            "{return_type:?}:\n{content}"
        );
    }
}

#[test]
fn infallible_duration_returns_cross_as_the_native_return() {
    let duration = render_bridge(make_method("timeout", TypeRef::Duration), &[]);
    assert!(duration.contains("private ulong TimeoutFnCallback("), "{duration}");
    assert!(duration.contains("delegate ulong "), "{duration}");
    assert!(duration.contains("return methodResult;"), "{duration}");
    assert!(!duration.contains("outResult"), "{duration}");
}

#[test]
fn two_mut_params_with_one_opaque_declare_no_reply_slot_and_write_nothing() {
    let mut method = make_method("process", TypeRef::Unit);
    let mut_param = |name: &str, ty: &str| crate::core::ir::ParamDef {
        name: name.to_string(),
        ty: TypeRef::Named(ty.to_string()),
        is_ref: true,
        is_mut: true,
        ..Default::default()
    };
    method.params = vec![mut_param("document", "Document"), mut_param("handle", "Handle")];
    let content = render_bridge(method, &["Handle"]);

    assert!(
        !content.contains("outDocument"),
        "the vtable is ambiguous for two `&mut` params and passes no reply slot:\n{content}"
    );
    assert!(!content.contains("__wb_json"), "{content}");
}

/// `out_error` is a Rust string, so only the library's allocator may free it.
#[test]
fn registration_errors_are_freed_by_the_library_and_the_vtable_declares_its_size() {
    let trait_def = ocr_shaped_trait();
    let mut bridge_cfg = make_bridge_cfg("OcrBackend", Some("Plugin"));
    bridge_cfg.unregister_fn = Some("unregister_ocr_backend".to_string());
    bridge_cfg.clear_fn = Some("clear_ocr_backends".to_string());
    let bridges = vec![("OcrBackend".to_string(), &bridge_cfg, &trait_def)];
    let visible_types: HashSet<&str> = vec!["OcrBackend", "OcrBackendType"].into_iter().collect();

    let content = gen_trait_bridges_file("SampleCrate", "sample_crate", &bridges, &visible_types).content;

    assert_eq!(content.matches("NativeMethods.FreeString(outError);").count(), 4);
    assert!(!content.contains("FreeCoTaskMem(outError)"), "{content}");
    assert!(
        content.contains("Marshal.WriteIntPtr(_vtable, 0, new IntPtr(IntPtr.Size * "),
        "struct_size must be written first:\n{content}"
    );
}
