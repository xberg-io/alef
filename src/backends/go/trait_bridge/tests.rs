use super::dispatch::gen_trampoline;
use super::helpers::{c_trampoline_signature, substitute_excluded_types};
use super::orchestration::{gen_trait_bridge, gen_trait_bridges_file};
use super::registration::{gen_clear_fn, gen_unregistration_fn};
use crate::core::config::{ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, ReceiverKind, TypeDef, TypeRef};
use std::collections::HashSet;

#[test]
fn callback_signatures_match_ffi_for_scalar_unit_and_json_results() {
    use crate::core::ir::PrimitiveType;

    let cases = [
        (
            TypeRef::Primitive(PrimitiveType::Usize),
            None,
            "uintptr_t user_data",
            "size_t",
            false,
        ),
        (TypeRef::Unit, None, "uintptr_t user_data", "void", false),
        (
            TypeRef::Primitive(PrimitiveType::Usize),
            Some("Error"),
            "uintptr_t user_data, char** out_result, char** out_error",
            "int32_t",
            true,
        ),
        (
            TypeRef::Unit,
            Some("Error"),
            "uintptr_t user_data, char** out_error",
            "int32_t",
            true,
        ),
        (
            TypeRef::String,
            None,
            "uintptr_t user_data, char** out_result, char** out_error",
            "int32_t",
            true,
        ),
        (
            TypeRef::Json,
            None,
            "uintptr_t user_data, char** out_result, char** out_error",
            "int32_t",
            true,
        ),
        (
            TypeRef::Bytes,
            None,
            "uintptr_t user_data, uint8_t** out_result, size_t* out_result_len, char** out_error",
            "int32_t",
            true,
        ),
    ];
    for (return_type, error_type, expected_sig, expected_return, has_error_out) in cases {
        for is_async in [false, true] {
            let method = crate::core::ir::MethodDef {
                name: "process".to_string(),
                return_type: return_type.clone(),
                error_type: error_type.map(str::to_string),
                is_async,
                ..Default::default()
            };
            assert_eq!(c_trampoline_signature("goBridgeProcess", &method, None), expected_sig);
            assert_eq!(super::helpers::c_callback_return_type(&method), expected_return);
            let (ffi_params, ffi_return) = crate::backends::ffi::trait_bridge::FfiBridgeGenerator::c_return_convention(
                &method.return_type,
                error_type.is_some(),
            );
            let ffi_slots: Vec<_> = ffi_params
                .iter()
                .map(|param| param.split(':').next().unwrap())
                .collect();
            let go_sig = c_trampoline_signature("goBridgeProcess", &method, None);
            let go_slots: Vec<_> = go_sig
                .split(", ")
                .skip(1)
                .map(|param| param.split_whitespace().last().unwrap())
                .collect();
            assert_eq!(go_slots, ffi_slots, "{go_sig}");
            let ffi_return = match ffi_return.as_str() {
                "()" => "void",
                "usize" => "size_t",
                "i32" => "int32_t",
                other => panic!("unexpected FFI return type {other}"),
            };
            assert_eq!(expected_return, ffi_return);
            let mut out = String::new();
            gen_trampoline(&mut out, "Bridge", "Bridge", &method, None, false, &HashSet::new());
            assert_eq!(out.contains("outError **C.char"), has_error_out, "{out}");
            let go_header = out.split(") ").next().unwrap();
            for (ffi_slot, go_slot) in [
                ("out_result", "outResult "),
                ("out_result_len", "outResultLen "),
                ("out_error", "outError "),
            ] {
                assert_eq!(go_header.contains(go_slot), ffi_slots.contains(&ffi_slot), "{out}");
            }
            if expected_return == "void" {
                assert!(out.lines().any(|line| line.trim() == "impl.Process()"), "{out}");
                assert!(!out.contains("ret = 0") && !out.contains("return 0"), "{out}");
            } else {
                assert!(out.contains(&format!("ret C.{expected_return}")), "{out}");
            }
        }
    }
}

#[test]
fn infallible_unit_callback_decode_failure_returns_without_a_value() {
    let method = writeback_method(false);
    let method = crate::core::ir::MethodDef {
        error_type: None,
        ..method
    };
    let mut out = String::new();
    gen_trampoline(&mut out, "Bridge", "Bridge", &method, None, false, &HashSet::new());
    assert!(out.contains("not called; returning default:"), "{out}");
    assert!(!out.contains("outError") && !out.contains("return 0"), "{out}");
}

#[test]
fn infallible_unit_writeback_preserves_the_reply_slot() {
    let method = crate::core::ir::MethodDef {
        error_type: None,
        ..writeback_method(true)
    };
    let sig = c_trampoline_signature("goBridgeProcess", &method, Some("document"));
    assert_eq!(sig, "uintptr_t user_data, char* document, char** out_document");
    let mut out = String::new();
    gen_trampoline(
        &mut out,
        "Bridge",
        "Bridge",
        &method,
        Some("document"),
        false,
        &HashSet::new(),
    );
    assert!(out.contains("outDocument **C.char"), "{out}");
    assert!(out.contains("impl.Process(&goDocument)"), "{out}");
    assert!(out.contains("*outDocument = C.CString(string(jsonBytes))"), "{out}");
    assert!(!out.contains("outError") && !out.contains("return 0"), "{out}");
}

#[test]
fn test_register_function_name_format() {
    let ffi_prefix = "sample_crate";
    let trait_name = "OcrBackend";
    let trait_snake = heck::AsSnakeCase(trait_name).to_string();

    let register_fn = format!("{}_register_{}", ffi_prefix, trait_snake);
    assert_eq!(register_fn, "sample_crate_register_ocr_backend");
}

#[test]
fn test_unregister_function_name_format() {
    let ffi_prefix = "sample_crate";
    let trait_name = "PostProcessor";
    let trait_snake = heck::AsSnakeCase(trait_name).to_string();

    let unregister_fn = format!("{}_unregister_{}", ffi_prefix, trait_snake);
    assert_eq!(unregister_fn, "sample_crate_unregister_post_processor");
}

#[test]
fn gen_unregistration_fn_returns_empty_when_none() {
    let cfg = crate::core::config::TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        unregister_fn: None,
        clear_fn: None,
        ..Default::default()
    };
    let result = gen_unregistration_fn(&cfg, "sample_crate", "OcrBackend");
    assert!(result.is_empty(), "expected empty output when unregister_fn is None");
}

#[test]
fn gen_unregistration_fn_emits_wrapper_when_set() {
    let cfg = crate::core::config::TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        unregister_fn: Some("remove_ocr_backend".to_string()),
        clear_fn: None,
        ..Default::default()
    };
    let result = gen_unregistration_fn(&cfg, "sample_crate", "OcrBackend");
    assert!(
        !result.is_empty(),
        "expected non-empty output when unregister_fn is set"
    );
    assert!(
        result.contains("func RemoveOcrBackend(name string) error"),
        "generated function signature not found in:\n{result}"
    );
    assert!(
        result.contains("C.sample_crate_unregister_ocr_backend"),
        "C call not found in:\n{result}"
    );
}

/// The config-driven unregister wrapper deletes the handle from the trait's registry. That
/// registry variable is declared by `handle_registry_var.jinja` as `{stem}Registry`, so the
/// delete must name the same stem — this call site used to omit `trait_snake` from the template
/// context entirely, and minijinja rendered the undefined value as the empty string, emitting a
/// bare `Registry.delete(name)` that only fails at `go build`. ~keep
#[test]
fn a_configured_unregister_wrapper_deletes_from_the_registry_the_declaration_names() {
    let cfg = crate::core::config::TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        unregister_fn: Some("remove_ocr_backend".to_string()),
        clear_fn: None,
        ..Default::default()
    };
    let result = gen_unregistration_fn(&cfg, "sample_crate", "OcrBackend");

    let declared = crate::backends::go::template_env::render(
        "handle_registry_var.jinja",
        crate::alef_context! { trait_snake => super::helpers::registry_var_stem("OcrBackend") },
    );
    let registry_var = declared
        .split_whitespace()
        .next()
        .expect("registry declaration is not empty");
    assert_eq!(registry_var, "ocr_backendRegistry");

    assert!(
        result.contains(&format!("{registry_var}.delete(name)")),
        "unregister wrapper does not delete from `{registry_var}`:\n{result}"
    );
    assert!(
        !result.contains("\tRegistry.delete"),
        "still emitting a bare `Registry.delete`, which is undefined in the generated package:\n{result}"
    );
}

#[test]
fn gen_clear_fn_returns_empty_when_none() {
    let cfg = crate::core::config::TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        unregister_fn: None,
        clear_fn: None,
        ..Default::default()
    };
    let result = gen_clear_fn(&cfg, "sample_crate", "OcrBackend");
    assert!(result.is_empty(), "expected empty output when clear_fn is None");
}

#[test]
fn gen_clear_fn_emits_wrapper_when_set() {
    let cfg = crate::core::config::TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        unregister_fn: None,
        clear_fn: Some("clear_ocr_backends".to_string()),
        ..Default::default()
    };
    let result = gen_clear_fn(&cfg, "sample_crate", "OcrBackend");
    assert!(!result.is_empty(), "expected non-empty output when clear_fn is set");
    assert!(
        result.contains("func ClearOcrBackends() error"),
        "generated function signature not found in:\n{result}"
    );
    assert!(
        result.contains("C.sample_crate_clear_ocr_backend"),
        "C call not found in:\n{result}"
    );
}

#[test]
fn substitute_excluded_types_replaces_excluded_named_with_json() {
    let mut excluded = HashSet::new();
    excluded.insert("InternalDocument");
    let result = substitute_excluded_types(&TypeRef::Named("InternalDocument".to_string()), &excluded);
    assert!(matches!(result, TypeRef::Json), "expected Json, got {:?}", result);
}

#[test]
fn substitute_excluded_types_leaves_non_excluded_named_intact() {
    let excluded: HashSet<&str> = HashSet::new();
    let result = substitute_excluded_types(&TypeRef::Named("ExtractionConfig".to_string()), &excluded);
    match result {
        TypeRef::Named(ref n) => assert_eq!(n, "ExtractionConfig"),
        other => panic!("expected Named, got {:?}", other),
    }
}

#[test]
fn substitute_excluded_types_recurses_into_optional_vec_map() {
    let mut excluded = HashSet::new();
    excluded.insert("X");
    excluded.insert("Y");
    excluded.insert("Z");
    let opt = TypeRef::Optional(Box::new(TypeRef::Named("X".to_string())));
    match substitute_excluded_types(&opt, &excluded) {
        TypeRef::Optional(inner) => assert!(matches!(*inner, TypeRef::Json)),
        other => panic!("expected Optional<Json>, got {:?}", other),
    }
    let v = TypeRef::Vec(Box::new(TypeRef::Named("Y".to_string())));
    match substitute_excluded_types(&v, &excluded) {
        TypeRef::Vec(inner) => assert!(matches!(*inner, TypeRef::Json)),
        other => panic!("expected Vec<Json>, got {:?}", other),
    }
    let m = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Named("Z".to_string())));
    match substitute_excluded_types(&m, &excluded) {
        TypeRef::Map(k, v) => {
            assert!(matches!(*k, TypeRef::String));
            assert!(matches!(*v, TypeRef::Json));
        }
        other => panic!("expected Map<String, Json>, got {:?}", other),
    }
}

/// Regression (#114): the CGo trampoline signature for a Bytes parameter must include
/// a companion `{name}Len C.size_t` parameter.  Without it the trampoline has no way
/// to bound the read when the payload contains embedded NUL bytes (0x00).
#[test]
fn trampoline_bytes_param_includes_len_companion() {
    let method = crate::core::ir::MethodDef {
        name: "process".to_string(),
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
        error_type: Some("Error".to_string()),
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
    };
    let mut out = String::new();
    gen_trampoline(
        &mut out,
        "Ingester",
        "Ingester",
        &method,
        None,
        false,
        &Default::default(),
    );

    assert!(
        out.contains("payloadLen C.size_t"),
        "trampoline must include `payloadLen C.size_t` for Bytes param;\nactual:\n{out}"
    );
    assert!(
        out.contains("unsafe.Slice"),
        "trampoline conversion must use unsafe.Slice for Bytes param;\nactual:\n{out}"
    );
    assert!(
        !out.contains("base64"),
        "trampoline must not use base64 encoding for Bytes param;\nactual:\n{out}"
    );
}

/// Regression (#114): the C preamble extern declaration for a Bytes parameter
/// must include `size_t {name}_len` so the linker resolves the trampoline correctly.
#[test]
fn c_trampoline_signature_bytes_param_includes_len_companion() {
    let method = crate::core::ir::MethodDef {
        name: "process".to_string(),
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
    };
    let sig = c_trampoline_signature("goIngesterProcess", &method, None);
    assert!(
        sig.contains("size_t payload_len"),
        "C preamble sig must include `size_t payload_len`;\nactual:\n{sig}"
    );
}

#[test]
fn trait_bridge_register_uses_c_vtable_helper_and_free_string_callback() {
    let trait_def = TypeDef {
        name: "OcrBackend".to_string(),
        rust_path: "sample_crate::OcrBackend".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![],
        is_opaque: false,
        is_clone: false,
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
    };
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: None,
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
    let mut out = String::new();
    let excluded = HashSet::new();

    gen_trait_bridge(
        &mut out,
        &trait_def,
        &bridge_cfg,
        "sample_crate",
        &excluded,
        &Default::default(),
    );

    assert!(out.contains("vtable := C.sample_crate_ocr_backend_vtable_new("));
    assert!(out.contains("defer C.free(unsafe.Pointer(vtable))"));
    assert!(out.contains("func goOcrBackendFreeString(ptr *C.char)"));
    assert!(out.contains("C.free(unsafe.Pointer(ptr))"));
}

/// GHSA-q5pq-8g86-v9j9: the register wrapper creates its `cgo.Handle` before allocating
/// the C vtable, and the allocation-failure branch returned without deleting it, so the
/// bridge -- and the caller's implementation behind it -- stayed reachable for the life of
/// the process. Every other exit from the function deletes the handle or stores it in the
/// registry; this branch must too. Asserted on the rendered function, in order, so a
/// `handle.Delete()` anywhere else in the output cannot satisfy it. ~keep
#[test]
fn register_wrapper_deletes_the_handle_when_vtable_allocation_fails() {
    let trait_def = TypeDef {
        name: "OcrBackend".to_string(),
        rust_path: "sample_crate::OcrBackend".to_string(),
        is_trait: true,
        ..TypeDef::default()
    };
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: None,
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
    let mut out = String::new();
    let excluded = HashSet::new();

    gen_trait_bridge(
        &mut out,
        &trait_def,
        &bridge_cfg,
        "sample_crate",
        &excluded,
        &Default::default(),
    );

    let handle_created = out
        .find("handle := cgo.NewHandle(bridge)")
        .expect("register wrapper creates the handle");
    let nil_check = out
        .find("if vtable == nil {")
        .expect("register wrapper checks the vtable allocation");
    let allocation_failure_return = out
        .find("return fmt.Errorf(\"failed to allocate %s vtable\", impl.Name())")
        .expect("register wrapper returns on a failed vtable allocation");
    assert!(
        handle_created < nil_check && nil_check < allocation_failure_return,
        "fixture assumption: handle creation precedes the vtable nil check, which precedes its return:\n{out}"
    );

    let branch = &out[nil_check..allocation_failure_return];
    assert!(
        branch.contains("handle.Delete()"),
        "the vtable allocation-failure branch must delete the handle it would otherwise leak:\n{branch}"
    );
}

#[test]
fn substitute_excluded_types_passes_through_primitives_and_other_atoms() {
    let excluded: HashSet<&str> = HashSet::new();
    assert!(matches!(
        substitute_excluded_types(&TypeRef::String, &excluded),
        TypeRef::String
    ));
    assert!(matches!(
        substitute_excluded_types(&TypeRef::Bytes, &excluded),
        TypeRef::Bytes
    ));
    assert!(matches!(
        substitute_excluded_types(&TypeRef::Unit, &excluded),
        TypeRef::Unit
    ));
}

/// Regression (C9): go cgo vtable cimport convention must be consistent.
/// C function signature takes `struct TypeVTable` by value, so Go call must pass
/// value type, not `&vtable` (pointer).  The register_c_call template should emit
/// `vtable` (value), not `&vtable` (pointer).
#[test]
fn register_c_call_passes_vtable_by_value() {
    let trait_def = TypeDef {
        name: "Backend".to_string(),
        rust_path: "test_crate::Backend".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![],
        is_opaque: false,
        is_clone: false,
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
    };
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "Backend".to_string(),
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
    let mut out = String::new();
    let excluded = HashSet::new();

    gen_trait_bridge(
        &mut out,
        &trait_def,
        &bridge_cfg,
        "test_crate",
        &excluded,
        &Default::default(),
    );

    assert!(
        out.contains("C.test_crate_register_backend(\n\t\tcName,\n\t\tvtable,"),
        "register_c_call must pass vtable by value (not &vtable);\nactual:\n{out}"
    );
    assert!(
        !out.contains("&vtable,"),
        "register_c_call must not pass &vtable (pointer);\nactual:\n{out}"
    );
}

#[test]
fn text_processor_interface_and_bridge_wrapper_emitted() {
    let trait_def = TypeDef {
        name: "TextProcessor".to_string(),
        rust_path: "sample_crate::TextProcessor".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![],
        is_opaque: false,
        is_clone: false,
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
    };
    let bridge_cfg = TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "TextProcessor".to_string(),
        super_trait: Some("Plugin".to_string()),
        registry_getter: None,
        register_fn: Some("register_text_processor".to_string()),
        unregister_fn: None,
        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec![],
        bind_via: crate::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
        ffi_skip_methods: vec![],
    };
    let mut out = String::new();
    let excluded = HashSet::new();

    gen_trait_bridge(
        &mut out,
        &trait_def,
        &bridge_cfg,
        "sample_crate",
        &excluded,
        &Default::default(),
    );

    assert!(
        out.contains("type TextProcessor interface"),
        "Go trait bridge must emit interface declaration;\nactual:\n{out}"
    );

    assert!(
        out.contains("type TextProcessorBridge struct"),
        "Go trait bridge must emit bridge wrapper struct;\nactual:\n{out}"
    );

    assert!(
        out.contains("func RegisterTextProcessor(impl TextProcessor)"),
        "RegisterTextProcessor must accept the TextProcessor interface;\nactual:\n{out}"
    );
}

#[test]
fn trampoline_callback_result_name_does_not_collide_with_param_name() {
    let method = crate::core::ir::MethodDef {
        name: "render_result".to_string(),
        params: vec![crate::core::ir::ParamDef {
            name: "result".to_string(),
            ty: TypeRef::Named("ExtractedDocument".to_string()),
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
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: Some("Error".to_string()),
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
    };
    let mut out = String::new();

    gen_trampoline(
        &mut out,
        "Renderer",
        "Renderer",
        &method,
        None,
        false,
        &Default::default(),
    );

    assert!(
        out.contains("callbackResult, err := impl.RenderResult(goResult)"),
        "callback return local must avoid colliding with the `result` parameter;\nactual:\n{out}"
    );
    assert!(
        !out.contains("result, err := impl.RenderResult(goResult)"),
        "callback return local must not reuse the parameter name;\nactual:\n{out}"
    );
    assert!(
        out.contains("cResult := C.CString(callbackResult)"),
        "string result conversion must use the callback return local;\nactual:\n{out}"
    );
}

/// #525 regression: the cgo preamble's vtable-struct declaration must spell the exact struct
/// name the FFI backend emits (`ffi::trait_bridge::vtable_struct_name`, driven by `ffi_prefix`),
/// not a name re-derived from the crate name. `config.name` ("sample_crate_core") is
/// deliberately distinct from `ffi_prefix` ("sc") below — a fixture where the two happen to
/// agree cannot catch a derivation that silently reads the wrong input, since both formulas
/// would then produce the same string by coincidence. The expected value is computed by calling
/// the FFI authority directly rather than hardcoded, so this test cannot drift from it. ~keep
/// Go rejects an unused import, and a bridge whose methods pass only strings never calls `json`.
#[test]
fn should_not_import_json_when_no_bridge_method_uses_it() {
    let api = ApiSurface::default();
    let config = ResolvedCrateConfig {
        name: "sample_crate".to_string(),
        ..Default::default()
    };

    let out = gen_trait_bridges_file(&api, &config, "sample", "sc", "sc.h", "../ffi", "../..");

    assert!(out.contains("\t\"fmt\"\n"), "import block is missing:\n{out}");
    assert!(!out.contains("encoding/json"), "unused import:\n{out}");
}

/// `go vet` reports an integer-to-`unsafe.Pointer` conversion written in Go as a possible misuse
/// of `unsafe.Pointer`, and a `cgo.Handle` is an integer. The registration call therefore hands
/// the handle to a cgo `static inline` helper declared in the same file's preamble, which does
/// the cast in C. ~keep
#[test]
fn gen_trait_bridges_file_casts_the_registered_handle_in_c() {
    let trait_def = TypeDef {
        name: "OcrBackend".to_string(),
        rust_path: "sample_crate_core::OcrBackend".to_string(),
        is_trait: true,
        ..Default::default()
    };
    let bridge_cfg = TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        // The name the helper would take if it were spelled `{prefix}_{trait_snake}_user_data`:
        // the helper must not redeclare this exported registration symbol.
        register_fn: Some("ocr_backend_user_data".to_string()),
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![trait_def],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample_crate_core".to_string(),
        trait_bridges: vec![bridge_cfg],
        ..Default::default()
    };

    let out = gen_trait_bridges_file(&api, &config, "sample_crate_core", "sc", "sc.h", "../ffi", "../..");

    assert!(
        !out.contains("unsafe.Pointer(uintptr("),
        "the registration must not convert an integer to unsafe.Pointer in Go;\nactual:\n{out}"
    );
    assert!(
        out.contains("#include <stdint.h>"),
        "the preamble must include the header that declares uintptr_t;\nactual:\n{out}"
    );
    assert!(
        out.contains("static inline void* _alefOcrBackendUserData(uintptr_t handle) {"),
        "the preamble must declare the helper the registration calls;\nactual:\n{out}"
    );
    assert!(
        out.contains("C._alefOcrBackendUserData(C.uintptr_t(handle)),"),
        "the registration must pass the handle through the helper;\nactual:\n{out}"
    );
    assert!(
        !out.contains("void* sc_ocr_backend_user_data("),
        "the helper must not take the name of the exported registration symbol;\nactual:\n{out}"
    );
}

#[test]
fn gen_trait_bridges_file_vtable_struct_name_comes_from_ffi_prefix_not_crate_name() {
    let trait_def = TypeDef {
        name: "OcrBackend".to_string(),
        rust_path: "sample_crate_core::OcrBackend".to_string(),
        is_trait: true,
        ..Default::default()
    };
    let bridge_cfg = TraitBridgeConfig {
        trait_name: "OcrBackend".to_string(),
        super_trait: Some("Plugin".to_string()),
        register_fn: Some("register_ocr_backend".to_string()),
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![trait_def],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample_crate_core".to_string(),
        trait_bridges: vec![bridge_cfg],
        ..Default::default()
    };
    let ffi_prefix = "sc";

    let out = gen_trait_bridges_file(
        &api,
        &config,
        "sample_crate_core",
        ffi_prefix,
        "sc.h",
        "../ffi",
        "../..",
    );

    // Spelled out rather than composed from the helpers under test: deriving the expectation by
    // calling the same functions the generator calls makes the assertion true by construction and
    // blind to both halves drifting together. `Sc` is the prefix-cased Rust struct name, which the
    // header declares as is. ~keep
    let expected = "ScOcrBackendVTable";
    assert!(
        out.contains(&format!("static inline {expected}* ")),
        "vtable struct declaration must spell `{expected}`;\nactual:\n{out}"
    );

    let crate_name_derivation = "SampleCrateCoreOcrBackendVTable";
    assert!(
        !out.contains(crate_name_derivation),
        "still spelling the crate-name-derived vtable struct name, which the FFI backend never \
         declares:\n{out}"
    );
}

/// #1049 / host write-back: a `&mut` post-processor document gets an `out_document` reply slot
/// in the Go trampoline, after the document argument and before the out_error slot, and the
/// trampoline marshals the (possibly mutated) local back into it.
#[test]
fn writeback_trampoline_declares_out_param_and_marshals_document() {
    let method = writeback_method(true);
    let mut out = String::new();
    gen_trampoline(
        &mut out,
        "PostProcessor",
        "PostProcessor",
        &method,
        Some("document"),
        false,
        &Default::default(),
    );

    let document_at = out.find("document *C.char").expect("document param");
    let out_at = out.find("outDocument **C.char").expect("outDocument param");
    let error_at = out.find("outError **C.char").expect("outError param");
    assert!(
        document_at < out_at && out_at < error_at,
        "outDocument must sit between document and outError;\nactual:\n{out}"
    );
    assert!(
        out.contains("if outDocument != nil {")
            && out.contains("jsonBytes, alefMarshalErr := json.Marshal(goDocument)")
            && out.contains("*outDocument = C.CString(string(jsonBytes))"),
        "trampoline must marshal the mutated document into the reply slot;\nactual:\n{out}"
    );
    assert!(
        out.contains("impl.Process(&goDocument)"),
        "the interface must receive the document by pointer so the host can mutate it;\nactual:\n{out}"
    );
}

/// The C preamble declaration cgo type-checks against the Go trampoline, so it must spell the
/// reply slot in the same position.
#[test]
fn writeback_c_trampoline_signature_places_out_param_after_document() {
    let method = writeback_method(true);
    let sig = c_trampoline_signature("goPostProcessorProcess", &method, Some("document"));
    assert!(
        sig.contains("char* document, char** out_document, char** out_error"),
        "C declaration must place out_document between document and out_error;\nactual:\n{sig}"
    );
}

/// A non-mut post-processor must keep the pre-fix signature byte-for-byte.
#[test]
fn non_mut_trampoline_has_no_writeback_slot() {
    let method = writeback_method(false);
    let mut out = String::new();
    gen_trampoline(
        &mut out,
        "PostProcessor",
        "PostProcessor",
        &method,
        None,
        false,
        &Default::default(),
    );
    let sig = c_trampoline_signature("goPostProcessorProcess", &method, None);

    assert!(
        !out.contains("outDocument") && !out.contains("json.Marshal(goDocument)"),
        "a shared document param must not gain a reply path;\nactual:\n{out}"
    );
    assert!(
        !sig.contains("out_document"),
        "a shared document param must not gain an out slot;\nactual:\n{sig}"
    );
}

/// The vtable constructor assigns the method slot to the trampoline that now declares the reply
/// slot, so the pointer the Rust side invokes has the extra argument.
#[test]
fn writeback_vtable_slot_assignment_uses_the_trampoline() {
    let trait_def = TypeDef {
        name: "PostProcessor".to_string(),
        rust_path: "sample_crate::PostProcessor".to_string(),
        is_trait: true,
        methods: vec![writeback_method(true)],
        ..Default::default()
    };
    let bridge_cfg = TraitBridgeConfig {
        trait_name: "PostProcessor".to_string(),
        register_fn: Some("register_post_processor".to_string()),
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![trait_def],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample_crate".to_string(),
        trait_bridges: vec![bridge_cfg],
        ..Default::default()
    };

    let out = gen_trait_bridges_file(&api, &config, "sample_crate", "sc", "sc.h", "../ffi", "../..");
    assert!(
        out.contains("vtable->process = (void(*)(void))goPostProcessorProcess;"),
        "vtable slot must be assigned the trampoline;\nactual:\n{out}"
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

/// A Rust-defaulted trait method is optional on the Go host interface and uses a nil vtable slot when omitted.
#[test]
fn defaulted_method_is_optional_provider_interface_and_nil_vtable_slot_when_absent() {
    let trait_def = TypeDef {
        name: "Renderer".to_string(),
        rust_path: "sample_crate::Renderer".to_string(),
        is_trait: true,
        methods: vec![
            crate::core::ir::MethodDef {
                name: "render_result".to_string(),
                return_type: TypeRef::String,
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                ..Default::default()
            },
            crate::core::ir::MethodDef {
                name: "capabilities".to_string(),
                return_type: TypeRef::Named("RendererCapabilities".to_string()),
                receiver: Some(crate::core::ir::ReceiverKind::Ref),
                has_default_impl: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let bridge_cfg = TraitBridgeConfig {
        trait_name: "Renderer".to_string(),
        register_fn: Some("register_renderer".to_string()),
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![trait_def],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample_crate".to_string(),
        trait_bridges: vec![bridge_cfg],
        ..Default::default()
    };
    let out = gen_trait_bridges_file(&api, &config, "sample_crate", "sc", "sc.h", "../ffi", "../..");
    let iface_start = out.find("type Renderer interface {").expect("main interface");
    let iface_end = out[iface_start..].find("\n}\n").expect("interface end") + iface_start;
    let main_interface = &out[iface_start..iface_end];
    assert!(
        main_interface.contains("RenderResult()"),
        "required method must stay on the main interface:\n{main_interface}"
    );
    assert!(
        !main_interface.contains("Capabilities()"),
        "defaulted method must not be required on the main interface:\n{main_interface}"
    );
    assert!(
        out.contains("type RendererCapabilitiesProvider interface {"),
        "defaulted method must be exposed through an optional provider interface:\n{out}"
    );
    assert!(
        out.contains("Capabilities() RendererCapabilities"),
        "provider interface must declare the defaulted method:\n{out}"
    );
    assert!(
        out.contains("return b.impl.(RendererCapabilitiesProvider).Capabilities()"),
        "bridge method must dispatch through the optional provider interface:\n{out}"
    );
    assert!(
        out.contains("impl, ok := handle.Value().(RendererCapabilitiesProvider)"),
        "defaulted-method trampoline must assert the provider interface:\n{out}"
    );
    assert!(
        out.contains("if _, ok := impl.(RendererCapabilitiesProvider); ok {"),
        "registration must type-assert the optional provider:\n{out}"
    );
    assert!(
        out.contains("vtable := C.sc_renderer_vtable_new(C.int(hasCapabilities))"),
        "registration must pass provider presence to the vtable constructor:\n{out}"
    );
    assert!(
        out.contains("if (has_capabilities) {")
            && out.contains("vtable->capabilities = (void(*)(void))goRendererCapabilities;"),
        "C vtable helper must leave the defaulted slot nil when the provider is absent:\n{out}"
    );
}

fn renderer_method(
    name: &str,
    return_type: TypeRef,
    receiver: Option<ReceiverKind>,
    has_default_impl: bool,
    returns_ref: bool,
) -> crate::core::ir::MethodDef {
    crate::core::ir::MethodDef {
        name: name.to_string(),
        return_type,
        receiver,
        has_default_impl,
        returns_ref,
        ..Default::default()
    }
}

fn renderer_bridge_output(trait_def: TypeDef) -> String {
    let bridge_cfg = TraitBridgeConfig {
        trait_name: "Renderer".to_string(),
        register_fn: Some("register_renderer".to_string()),
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![trait_def],
        ..Default::default()
    };
    let config = ResolvedCrateConfig {
        name: "sample_crate".to_string(),
        trait_bridges: vec![bridge_cfg],
        ..Default::default()
    };
    gen_trait_bridges_file(&api, &config, "sample_crate", "sc", "sc.h", "../ffi", "../..")
}

/// Fixture for a trait carrying one eligible defaulted method plus a defaulted
/// `&mut self` method and a defaulted `returns_ref` method.
fn renderer_with_non_forwardable_defaulted_methods() -> String {
    renderer_bridge_output(TypeDef {
        name: "Renderer".to_string(),
        rust_path: "sample_crate::Renderer".to_string(),
        is_trait: true,
        methods: vec![
            renderer_method("render_result", TypeRef::String, Some(ReceiverKind::Ref), false, false),
            renderer_method(
                "capabilities",
                TypeRef::Named("RendererCapabilities".to_string()),
                Some(ReceiverKind::Ref),
                true,
                false,
            ),
            renderer_method("mutate", TypeRef::Unit, Some(ReceiverKind::RefMut), true, false),
            renderer_method(
                "supported_mime_types",
                TypeRef::Vec(Box::new(TypeRef::String)),
                Some(ReceiverKind::Ref),
                true,
                true,
            ),
        ],
        ..Default::default()
    })
}

/// A defaulted method outside the shared delegate-safe shape (`&mut self`, borrowed
/// return) cannot be guarded through the FFI default-delegate path, so Go must keep it
/// required on the main interface and populate its vtable slot unconditionally.
#[test]
fn non_forwardable_defaulted_methods_stay_required_in_interface_and_vtable() {
    let out = renderer_with_non_forwardable_defaulted_methods();
    let iface_start = out.find("type Renderer interface {").expect("main interface");
    let iface_end = out[iface_start..].find("\n}\n").expect("interface end") + iface_start;
    let main_interface = &out[iface_start..iface_end];
    assert!(
        main_interface.contains("Mutate()"),
        "defaulted &mut self must stay required:\n{main_interface}"
    );
    assert!(
        main_interface.contains("SupportedMimeTypes()"),
        "defaulted returns_ref method must stay required:\n{main_interface}"
    );
    assert!(
        !main_interface.contains("Capabilities()"),
        "delegate-safe defaulted method must remain optional:\n{main_interface}"
    );
    assert!(
        out.contains("type RendererCapabilitiesProvider interface"),
        "eligible defaulted method must retain its optional provider:\n{out}"
    );
    assert!(
        !out.contains("RendererMutateProvider") && !out.contains("RendererSupportedMimeTypesProvider"),
        "non-forwardable defaulted methods must not get optional provider interfaces:\n{out}"
    );
    assert!(
        !out.contains("has_mutate") && !out.contains("has_supported_mime_types"),
        "vtable constructor must not accept optional flags for non-forwardable methods:\n{out}"
    );
    assert!(
        out.contains("vtable->mutate = (void(*)(void))goRendererMutate;"),
        "defaulted &mut self slot must be assigned unconditionally:\n{out}"
    );
    assert!(
        out.contains("vtable->supported_mime_types = (void(*)(void))goRendererSupportedMimeTypes;"),
        "defaulted returns_ref slot must be assigned unconditionally:\n{out}"
    );
    assert!(
        out.contains("vtable := C.sc_renderer_vtable_new(C.int(hasCapabilities))"),
        "only eligible defaulted methods pass an optional flag:\n{out}"
    );
    assert!(
        out.contains("\tb.impl.Mutate()\n")
            && !out.contains("return b.impl.Mutate()")
            && out.contains("return b.impl.SupportedMimeTypes()"),
        "bridge wrapper must call non-forwardable defaulted methods directly:\n{out}"
    );
    assert!(
        out.contains("impl, ok := handle.Value().(Renderer)"),
        "trampolines for required methods must assert the main interface:\n{out}"
    );
    assert!(
        !out.contains("handle.Value().(RendererMutateProvider)")
            && !out.contains("handle.Value().(RendererSupportedMimeTypesProvider)"),
        "trampolines must not assert optional provider interfaces for non-forwardable methods:\n{out}"
    );
}

/// A trait with a required non-`&self` method cannot support default delegates, so
/// Go must keep its defaulted methods required on the main interface and populate
/// their vtable slots unconditionally.
#[test]
fn required_non_shared_ref_method_keeps_defaulted_method_required() {
    let out = renderer_bridge_output(TypeDef {
        name: "Renderer".to_string(),
        rust_path: "sample_crate::Renderer".to_string(),
        is_trait: true,
        methods: vec![
            renderer_method("render_result", TypeRef::String, Some(ReceiverKind::Ref), false, false),
            renderer_method("mutate", TypeRef::Unit, Some(ReceiverKind::RefMut), false, false),
            renderer_method("consume", TypeRef::Unit, Some(ReceiverKind::Owned), false, false),
            renderer_method("associated", TypeRef::Unit, None, false, false),
            renderer_method(
                "capabilities",
                TypeRef::Named("RendererCapabilities".to_string()),
                Some(ReceiverKind::Ref),
                true,
                false,
            ),
        ],
        ..Default::default()
    });
    let iface_start = out.find("type Renderer interface {").expect("main interface");
    let iface_end = out[iface_start..].find("\n}\n").expect("interface end") + iface_start;
    let main_interface = &out[iface_start..iface_end];
    assert!(
        main_interface.contains("Mutate()")
            && main_interface.contains("Consume()")
            && main_interface.contains("Associated()"),
        "required non-&self methods must stay on the main interface:\n{main_interface}"
    );
    assert!(
        main_interface.contains("Capabilities()"),
        "defaulted method must become required when no delegate is available:\n{main_interface}"
    );
    assert!(
        !out.contains("RendererCapabilitiesProvider"),
        "no optional provider interface may be emitted for a delegate-incapable trait:\n{out}"
    );
    assert!(
        !out.contains("hasCapabilities") && !out.contains("has_capabilities"),
        "vtable constructor must not take an optional flag for the defaulted method:\n{out}"
    );
    assert!(
        out.contains("vtable->capabilities = (void(*)(void))goRendererCapabilities;"),
        "defaulted method slot must be assigned unconditionally:\n{out}"
    );
    assert!(
        out.contains("return b.impl.Capabilities()"),
        "bridge wrapper must call the defaulted method directly on the main interface:\n{out}"
    );
    assert!(
        out.contains("impl, ok := handle.Value().(Renderer)"),
        "trampoline must assert the main interface, not an optional provider:\n{out}"
    );
    assert!(
        !out.contains("handle.Value().(RendererCapabilitiesProvider)"),
        "trampoline must not assert an optional provider for a required method:\n{out}"
    );
}
