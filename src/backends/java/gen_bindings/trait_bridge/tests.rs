use super::*;
use crate::core::ir::{MethodDef, ParamDef, PrimitiveType};

/// Build a `visible_type_names` set containing every `Named` type referenced
/// by the trait method's params or return type, so tests behave as if those
/// types are visible in the generated API.
fn all_named_visible(methods: &[MethodDef]) -> HashSet<&str> {
    fn collect<'a>(ty: &'a TypeRef, out: &mut HashSet<&'a str>) {
        match ty {
            TypeRef::Named(n) => {
                out.insert(n.as_str());
            }
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => collect(inner, out),
            TypeRef::Map(k, v) => {
                collect(k, out);
                collect(v, out);
            }
            _ => {}
        }
    }
    let mut set = HashSet::new();
    for m in methods {
        collect(&m.return_type, &mut set);
        for p in &m.params {
            collect(&p.ty, &mut set);
        }
    }
    set
}

fn make_method(name: &str, return_type: TypeRef, params: Vec<ParamDef>) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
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
    }
}

fn make_trait(name: &str, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("sample_crate::{name}"),
        original_rust_path: format!("sample_crate::{name}"),
        fields: vec![],
        methods,
        is_opaque: true,
        is_clone: false,
        is_copy: false,
        doc: String::new(),
        cfg: None,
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
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

#[test]
fn interface_emisample_package_and_lifecycle_when_super_trait() {
    let trait_def = make_trait("OcrBackend", vec![make_method("process", TypeRef::String, vec![])]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    assert!(files.interface_content.starts_with("package dev.sample_crate;"));
    assert!(files.interface_content.contains("public interface IOcrBackend"));
    assert!(files.interface_content.contains("String name();"));
    assert!(files.interface_content.contains("default void initialize()"));
    assert!(files.interface_content.contains("String process()"));
}

#[test]
fn interface_omits_lifecycle_when_no_super_trait() {
    let trait_def = make_trait("Filter", vec![make_method("apply", TypeRef::String, vec![])]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    assert!(!files.interface_content.contains("String name();"));
    assert!(files.interface_content.contains("String apply()"));
}

#[test]
fn bridge_class_has_register_helper_and_registry() {
    let trait_def = make_trait("OcrBackend", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(body.starts_with("package dev.sample_crate;"));
    assert!(body.contains("public final class OcrBackendBridge"));
    assert!(body.contains("public static void registerOcrBackend(final IOcrBackend impl)"));
    assert!(!body.contains("public static void unregisterOcrBackend(String name)"));
    assert!(!body.contains("public static void clearAllOcrBackend()"));
    assert!(body.contains("ConcurrentHashMap<String, OcrBackendBridge>"));
    assert!(body.contains("OCR_BACKEND_BRIDGES = new ConcurrentHashMap<>()"));
    assert!(body.contains("KRZ_REGISTER_OCR_BACKEND"));
    assert!(body.contains("private void freeString(MemorySegment ptr)"));
    assert!(body.contains("FunctionDescriptor.ofVoid(ValueLayout.ADDRESS)"));
}

#[test]
fn lifecycle_string_callbacks_use_status_and_out_error() {
    let trait_def = make_trait("OcrBackend", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();

    assert!(body.contains("int handleName(MemorySegment userData, MemorySegment outName, MemorySegment outError)"));
    assert!(
        body.contains("int handleVersion(MemorySegment userData, MemorySegment outVersion, MemorySegment outError)")
    );
    assert!(
        body.contains(
            "MethodType.methodType(int.class, MemorySegment.class, MemorySegment.class, MemorySegment.class)"
        )
    );
    assert!(body.contains(
        "FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS)"
    ));
}

#[test]
fn gen_unregistration_fn_emits_method_when_configured() {
    let trait_def = make_trait("OcrBackend", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        Some("unregister_ocr_backend"),
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(body.contains("public static void unregisterOcrBackend(String name)"));
    assert!(body.contains("KRZ_UNREGISTER_OCR_BACKEND"));
    assert!(body.contains("OCR_BACKEND_BRIDGES.remove(name)"));
    assert!(!body.contains("public static void clearAllOcrBackend()"));
}

#[test]
fn gen_unregistration_fn_omits_method_when_none() {
    let trait_def = make_trait("OcrBackend", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(!body.contains("public static void unregisterOcrBackend(String name)"));
}

#[test]
fn gen_clear_fn_emits_method_when_configured() {
    let trait_def = make_trait("OcrBackend", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        Some("clear_ocr_backends"),
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(body.contains("public static void clearOcrBackends()"));
    assert!(body.contains("KRZ_CLEAR_OCR_BACKEND"));
    assert!(body.contains("OCR_BACKEND_BRIDGES.values().forEach(OcrBackendBridge::close)"));
    assert!(body.contains("OCR_BACKEND_BRIDGES.clear()"));
    assert!(!body.contains("public static void unregisterOcrBackend(String name)"));
}

#[test]
fn gen_clear_fn_omits_method_when_none() {
    let trait_def = make_trait("OcrBackend", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(!body.contains("public static void clearOcrBackends()"));
}

#[test]
fn both_unregister_and_clear_emitted_when_both_configured() {
    let trait_def = make_trait("OcrBackend", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        Some("unregister_ocr_backend"),
        Some("clear_ocr_backends"),
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(body.contains("public static void unregisterOcrBackend(String name)"));
    assert!(body.contains("public static void clearOcrBackends()"));
}

#[test]
fn java_param_name_sanitizes_keywords() {
    assert_eq!(java_param_name("default"), "default_");
    assert_eq!(java_param_name("config"), "config");
}

#[test]
fn bridge_class_does_not_json_quote_raw_string_results() {
    let trait_def = make_trait("Renderer", vec![make_method("render", TypeRef::String, vec![])]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();

    assert!(
        body.contains("MemorySegment jsonCs = allocateCallbackString(callbackResult);"),
        "String callback results must be returned as raw UTF-8, got:\n{body}"
    );
    assert!(
        !body.contains("String json = JSON.writeValueAsString(result);"),
        "String callback results must not be JSON-quoted, got:\n{body}"
    );
}

#[test]
fn bridge_class_does_not_double_encode_excluded_named_json_results() {
    let trait_def = make_trait(
        "Renderer",
        vec![make_method(
            "render",
            TypeRef::Named("InternalDocument".to_string()),
            vec![],
        )],
    );
    let visible = HashSet::new();
    let excluded = HashSet::from(["InternalDocument".to_string()]);
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();

    assert!(
        body.contains("String callbackResult = impl.render();"),
        "excluded named return should surface as a raw JSON String, got:\n{body}"
    );
    assert!(
        body.contains("MemorySegment jsonCs = allocateCallbackString(callbackResult);"),
        "excluded named JSON return must be passed through without writeValueAsString, got:\n{body}"
    );
}

#[test]
fn bridge_class_callback_result_name_does_not_collide_with_param_name() {
    let trait_def = make_trait(
        "Renderer",
        vec![make_method(
            "render_result",
            TypeRef::String,
            vec![ParamDef {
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
        )],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();

    assert!(
        body.contains("ExtractedDocument result = JSON.readValue(result_json, ExtractedDocument.class);"),
        "parameter local should keep its semantic name;\nactual:\n{body}"
    );
    assert!(
        body.contains("String callbackResult = impl.render_result(result);"),
        "callback return local must avoid colliding with the `result` parameter;\nactual:\n{body}"
    );
    assert!(
        !body.contains("String result = impl.render_result(result);"),
        "callback return local must not reuse the parameter name;\nactual:\n{body}"
    );
}

#[test]
fn bridge_class_unmarshals_path_and_bytes() {
    let trait_def = make_trait(
        "OcrBackend",
        vec![make_method(
            "process_image",
            TypeRef::String,
            vec![
                ParamDef {
                    name: "image_bytes".to_string(),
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
                },
                ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("OcrConfig".to_string()),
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
                },
                ParamDef {
                    name: "path".to_string(),
                    ty: TypeRef::Path,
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
                },
            ],
        )],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(body.contains("toArray(ValueLayout.JAVA_BYTE)"));
    assert!(body.contains("OcrConfig"));
    assert!(body.contains("Paths.get("));
}

/// Regression (#114): the Panama FFM handler signature for a Bytes parameter must include
/// a `long {name}Len` companion, and the unmarshal expression must use that length to
/// bound the MemorySegment read (`reinterpret(len)` not `reinterpret(Long.MAX_VALUE)`).
/// Without the companion parameter, embedded NUL bytes (0x00) in the payload cause the
/// callee to read past the end of the buffer.
#[test]
fn bridge_handler_bytes_param_includes_len_companion_and_bounded_reinterpret() {
    let trait_def = make_trait(
        "Processor",
        vec![make_method(
            "ingest",
            TypeRef::Unit,
            vec![crate::core::ir::ParamDef {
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
        )],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();

    assert!(
        body.contains("long payloadLen"),
        "handler signature must include `long payloadLen` for Bytes param;\nactual:\n{body}"
    );
    assert!(
        body.contains("reinterpret(payloadLen)"),
        "Bytes unmarshal must use `reinterpret(payloadLen)`;\nactual:\n{body}"
    );
    assert!(
        !body.contains("Long.MAX_VALUE"),
        "Bytes unmarshal must not use `Long.MAX_VALUE` (unbounded read);\nactual:\n{body}"
    );
}

#[test]
fn bridge_handler_emits_primitive_param_as_java_primitive_not_memory_segment() {
    let trait_def = make_trait(
        "Logger",
        vec![make_method(
            "log",
            TypeRef::Unit,
            vec![
                ParamDef {
                    name: "level".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::U8),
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
                },
                ParamDef {
                    name: "msg".to_string(),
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
                },
            ],
        )],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let body = files.bridge_content.as_str();
    assert!(body.contains(
        "private int handleLog(MemorySegment userData, byte level, MemorySegment msg_in, MemorySegment outError)"
    ));
}

#[test]
fn adapter_bridge_implements_hand_authored_interface_for_text_processor() {
    let trait_def = make_trait("TextProcessor", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let content = gen_trait_adapter_bridge_file(&trait_def, "dev.sample_crate", true, &visible, &excluded, &[]);

    assert!(
        content.contains("public final class TextProcessorAdapter implements ITextProcessor"),
        "adapter must declare `implements ITextProcessor`;\nactual:\n{content}"
    );
}

#[test]
fn adapter_bridge_implements_hand_authored_interface_for_asset_loader() {
    let trait_def = make_trait("AssetLoader", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let content = gen_trait_adapter_bridge_file(&trait_def, "dev.sample_crate", true, &visible, &excluded, &[]);

    assert!(
        content.contains("public final class AssetLoaderAdapter implements IAssetLoader"),
        "adapter must declare `implements IAssetLoader`;\nactual:\n{content}"
    );
}

#[test]
fn adapter_without_super_trait_omits_lifecycle_overrides() {
    let trait_def = make_trait("Renderer", vec![]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let content = gen_trait_adapter_bridge_file(&trait_def, "dev.sample_crate", false, &visible, &excluded, &[]);

    assert!(!content.contains("public String name()"));
    assert!(!content.contains("public String version()"));
    assert!(!content.contains("public void initialize()"));
    assert!(!content.contains("public void shutdown()"));
}

/// `String -> String` method must NOT pull in `java.util.List` or `java.util.Map`.
#[test]
fn interface_primitive_signatures_emit_no_collection_imports() {
    let trait_def = make_trait("PostProcessor", vec![make_method("process", TypeRef::String, vec![])]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let interface = files.interface_content.as_str();
    assert!(
        !interface.contains("import java.util.List;"),
        "primitive-only interface must not import java.util.List;\nactual:\n{interface}"
    );
    assert!(
        !interface.contains("import java.util.Map;"),
        "primitive-only interface must not import java.util.Map;\nactual:\n{interface}"
    );
}

/// A method returning `Vec<String>` must produce exactly one `import java.util.List;`.
#[test]
fn interface_vec_return_emits_list_import_only() {
    let trait_def = make_trait(
        "Reader",
        vec![make_method(
            "read_lines",
            TypeRef::Vec(Box::new(TypeRef::String)),
            vec![],
        )],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let interface = files.interface_content.as_str();
    assert!(
        interface.contains("import java.util.List;"),
        "Vec return must trigger java.util.List import;\nactual:\n{interface}"
    );
    assert!(
        !interface.contains("import java.util.Map;"),
        "Vec-only return must not import java.util.Map;\nactual:\n{interface}"
    );
    assert_eq!(
        interface.matches("import java.util.List;").count(),
        1,
        "exactly one List import expected;\nactual:\n{interface}"
    );
}

/// Bridge file mirrors the same rule: only emit `import java.util.List;` when a
/// trait method actually uses `List<...>`. Primitive-only signatures must not.
#[test]
fn bridge_primitive_signatures_emit_no_collection_imports() {
    let trait_def = make_trait("PostProcessor", vec![make_method("process", TypeRef::String, vec![])]);
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let bridge = files.bridge_content.as_str();
    assert!(
        !bridge.contains("import java.util.List;"),
        "primitive-only bridge must not import java.util.List;\nactual:\n{bridge}"
    );
    assert!(
        !bridge.contains("import java.util.Map;"),
        "primitive-only bridge must not import java.util.Map;\nactual:\n{bridge}"
    );
}

/// A bridge whose trait method takes a `Vec<String>` parameter must import `List`.
#[test]
fn bridge_vec_param_emits_list_import() {
    let trait_def = make_trait(
        "Reader",
        vec![make_method(
            "read",
            TypeRef::String,
            vec![ParamDef {
                name: "tags".to_string(),
                ty: TypeRef::Vec(Box::new(TypeRef::String)),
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
        )],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let bridge = files.bridge_content.as_str();
    assert!(
        bridge.contains("import java.util.List;"),
        "Vec param must trigger java.util.List import;\nactual:\n{bridge}"
    );
}

/// Helper: count how many lines (newline-separated) the longest Java method in
/// `body` spans, scanning between `private void initStub*` headers and the next
/// dedented `}` at column 4 (typical of the trait_bridge.jinja indentation).
fn longest_init_stub_helper_line_count(body: &str) -> usize {
    let mut max_lines = 0usize;
    let mut current_start: Option<usize> = None;
    for (idx, line) in body.lines().enumerate() {
        if line.trim_start().starts_with("private void initStub")
            || line.trim_start().starts_with("private void initializeStubs")
        {
            current_start = Some(idx);
        } else if let Some(start) = current_start
            && line == "    }"
        {
            let span = idx - start + 1;
            if span > max_lines {
                max_lines = span;
            }
            current_start = None;
        }
    }
    max_lines
}

fn make_void_method(name: &str) -> MethodDef {
    make_method(name, TypeRef::Unit, vec![])
}

fn assert_dispatcher_calls_every_init_stub_helper(body: &str, stub_pascals: &[&str]) {
    let dispatcher_start = body.find("private void initializeStubs()").expect("dispatcher present");
    let dispatcher_end = body[dispatcher_start..]
        .find("\n    }")
        .map(|n| dispatcher_start + n)
        .expect("dispatcher closes");
    let dispatcher = &body[dispatcher_start..dispatcher_end];
    for pascal in stub_pascals {
        let needle = format!("initStub{pascal}(");
        assert!(
            dispatcher.contains(&needle),
            "dispatcher must call {needle};\ndispatcher:\n{dispatcher}"
        );
    }
}

/// Bridge with N=8 stubs (4 lifecycle + 2 trait + free_string + free_user_data).
/// Each helper method (incl. dispatcher) must stay well under 80 lines.
#[test]
fn bridge_with_eight_stubs_keeps_every_init_method_under_eighty_lines() {
    let trait_def = make_trait(
        "OcrBackend",
        vec![make_void_method("recognize"), make_void_method("recognize_batch")],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let bridge = files.bridge_content.as_str();
    let max_lines = longest_init_stub_helper_line_count(bridge);
    assert!(
        max_lines <= 80,
        "no init method should exceed 80 lines; longest was {max_lines};\nbridge:\n{bridge}"
    );
    assert_dispatcher_calls_every_init_stub_helper(
        bridge,
        &[
            "Name",
            "Version",
            "Initialize",
            "Shutdown",
            "Recognize",
            "RecognizeBatch",
            "FreeString",
            "FreeUserData",
        ],
    );
}

/// Bridge with N=15 stubs (4 lifecycle + 9 trait + 2 frees) — mimics OcrBackend
/// scale that motivated the MethodLength violation. Confirms the per-stub split
/// continues to honour the cap.
#[test]
fn bridge_with_fifteen_stubs_keeps_every_init_method_under_eighty_lines() {
    let trait_def = make_trait(
        "OcrBackend",
        vec![
            make_void_method("recognize"),
            make_void_method("recognize_batch"),
            make_void_method("detect"),
            make_void_method("rotate"),
            make_void_method("preprocess"),
            make_void_method("classify"),
            make_void_method("segment"),
            make_void_method("layout"),
            make_void_method("export"),
        ],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let bridge = files.bridge_content.as_str();
    let max_lines = longest_init_stub_helper_line_count(bridge);
    assert!(
        max_lines <= 80,
        "no init method should exceed 80 lines; longest was {max_lines};\nbridge:\n{bridge}"
    );
    assert_dispatcher_calls_every_init_stub_helper(
        bridge,
        &[
            "Name",
            "Version",
            "Initialize",
            "Shutdown",
            "Recognize",
            "RecognizeBatch",
            "Detect",
            "Rotate",
            "Preprocess",
            "Classify",
            "Segment",
            "Layout",
            "Export",
            "FreeString",
            "FreeUserData",
        ],
    );
}

/// Regression: a required trait method whose return type is excluded from the Java
/// surface still owns a vtable slot. `backend_type` returns an enum that xberg excludes
/// via `[crates.java].exclude_types`; dropping its slot shifted every later function
/// pointer one word left, so `supported_languages` was dispatched as `backend_type` and
/// the final slot read past the allocation.
#[test]
fn vtable_keeps_a_slot_for_a_method_returning_an_invisible_type() {
    let methods = vec![
        make_method(
            "process_image",
            TypeRef::Named("ExtractedDocument".to_string()),
            vec![ParamDef {
                name: "image_bytes".to_string(),
                ty: TypeRef::Bytes,
                ..ParamDef::default()
            }],
        ),
        make_method("supports_language", TypeRef::Primitive(PrimitiveType::Bool), vec![]),
        make_method("backend_type", TypeRef::Named("OcrBackendType".to_string()), vec![]),
        make_method("supported_languages", TypeRef::Vec(Box::new(TypeRef::String)), vec![]),
    ];
    let trait_def = make_trait("OcrBackend", methods);

    // Everything except the excluded enum is visible, exactly as the Java backend builds
    // `visible_type_names` from a surface that no longer contains the excluded type. ~keep
    let mut visible = all_named_visible(&trait_def.methods);
    visible.remove("OcrBackendType");
    let excluded: HashSet<String> = ["OcrBackendType".to_string()].into_iter().collect();

    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );

    assert_eq!(
        files.vtable_slot_names,
        vec![
            "free_string",
            "free_user_data",
            "name_fn",
            "version_fn",
            "initialize_fn",
            "shutdown_fn",
            "process_image",
            "supports_language",
            "backend_type",
            "supported_languages",
        ],
        "Java must claim one slot per Rust vtable field, in Rust declaration order"
    );

    let stub_writes: Vec<&str> = files
        .bridge_content
        .lines()
        .filter(|line| line.contains("ValueLayout.ADDRESS.byteSize());"))
        .map(str::trim)
        .collect();
    assert_eq!(
        stub_writes,
        vec![
            "initStubFreeString(1L * ValueLayout.ADDRESS.byteSize());",
            "initStubFreeUserData(2L * ValueLayout.ADDRESS.byteSize());",
            "initStubName(3L * ValueLayout.ADDRESS.byteSize());",
            "initStubVersion(4L * ValueLayout.ADDRESS.byteSize());",
            "initStubInitialize(5L * ValueLayout.ADDRESS.byteSize());",
            "initStubShutdown(6L * ValueLayout.ADDRESS.byteSize());",
            "initStubProcessImage(7L * ValueLayout.ADDRESS.byteSize());",
            "initStubSupportsLanguage(8L * ValueLayout.ADDRESS.byteSize());",
            "initStubBackendType(9L * ValueLayout.ADDRESS.byteSize());",
            "initStubSupportedLanguages(10L * ValueLayout.ADDRESS.byteSize());",
        ],
        "each stub must be written at its own index, in declaration order"
    );

    let layout_slots = files
        .bridge_content
        .lines()
        .filter(|line| line.trim() == "ValueLayout.ADDRESS," || line.trim() == "ValueLayout.ADDRESS")
        .count();
    assert_eq!(
        layout_slots, 10,
        "VTABLE_LAYOUT must be exactly as wide as the number of stubs written into it"
    );

    assert!(
        files
            .interface_content
            .contains("String backend_type() throws Exception"),
        "an excluded return type degrades to a JSON String rather than removing the method;\nactual:\n{}",
        files.interface_content
    );
}

/// #1049 / host write-back: the Panama upcall stub for a `&mut` post-processor document carries
/// the `out_document` reply segment after the document and before out_error, and the handler
/// marshals the (possibly mutated) managed document into it.
#[test]
fn writeback_process_stub_declares_out_document_and_marshals_it() {
    let mut document = ParamDef {
        name: "document".to_string(),
        ty: TypeRef::Named("Document".to_string()),
        ..Default::default()
    };
    document.is_ref = true;
    document.is_mut = true;
    let trait_def = make_trait(
        "PostProcessor",
        vec![make_method("process", TypeRef::Unit, vec![document])],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );

    assert!(
        files.bridge_content.contains(
            "private int handleProcess(MemorySegment userData, MemorySegment document_in, MemorySegment outDocument, MemorySegment outError)"
        ),
        "handler must declare outDocument between document and outError;\nactual:\n{}",
        files.bridge_content
    );
    assert!(
        files
            .bridge_content
            .contains("FunctionDescriptor.of(ValueLayout.JAVA_INT, ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS)"),
        "function descriptor must carry the extra reply pointer;\nactual:\n{}",
        files.bridge_content
    );
    // An upcall receives its out-pointers as zero-length segments, so an unwidened `set` throws.
    for slot in [
        "outDocument.set(",
        "outError.set(",
        "outName.set(",
        "outVersion.set(",
        "outResult.set(",
    ] {
        assert!(
            !files.bridge_content.contains(slot),
            "`{slot}..)` writes through a zero-length segment;\nactual:\n{}",
            files.bridge_content
        );
    }
    assert!(
        files.bridge_content.contains(
            "outDocument.reinterpret(ValueLayout.ADDRESS.byteSize()).set(ValueLayout.ADDRESS, 0, \
                 allocateCallbackString(__alef_wb_json))"
        ),
        "handler must marshal the mutated document into the reply slot;\nactual:\n{}",
        files.bridge_content
    );
    assert!(
        files
            .bridge_content
            .contains("vtable.set(ValueLayout.ADDRESS, offset, stubProcess);"),
        "vtable slot must be assigned the upcall stub;\nactual:\n{}",
        files.bridge_content
    );
    assert!(
        files
            .interface_content
            .contains("Document process(Document document) throws Exception;"),
        "interface must let the host return the updated document;\nactual:\n{}",
        files.interface_content
    );
    assert!(
        files
            .bridge_content
            .contains("Document __alef_wb_result = impl.process(document);"),
        "handler must capture the host's returned document;\nactual:\n{}",
        files.bridge_content
    );
}

#[test]
fn writeback_param_not_last_keeps_vtable_order() {
    let mut document = ParamDef {
        name: "document".to_string(),
        ty: TypeRef::Named("Document".to_string()),
        ..Default::default()
    };
    document.is_ref = true;
    document.is_mut = true;
    let config = ParamDef {
        name: "config".to_string(),
        ty: TypeRef::Named("Config".to_string()),
        is_ref: true,
        ..Default::default()
    };
    let trait_def = make_trait(
        "PostProcessor",
        vec![make_method("process", TypeRef::Unit, vec![document, config])],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );

    assert!(
        files.bridge_content.contains(
            "private int handleProcess(MemorySegment userData, MemorySegment document_in, MemorySegment outDocument, MemorySegment config_in, MemorySegment outError)"
        ),
        "outDocument must follow document, not config;\nactual:\n{}",
        files.bridge_content
    );
    assert!(
        files.bridge_content.contains(
            "ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS, ValueLayout.ADDRESS"
        ),
        "descriptor must mirror the vtable slot order;\nactual:\n{}",
        files.bridge_content
    );
}

#[test]
fn non_mut_java_process_has_no_writeback_slot() {
    let document = ParamDef {
        name: "document".to_string(),
        ty: TypeRef::Named("Document".to_string()),
        is_ref: true,
        ..Default::default()
    };
    let trait_def = make_trait(
        "PostProcessor",
        vec![make_method("process", TypeRef::Unit, vec![document])],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );

    assert!(
        !files.bridge_content.contains("outDocument") && !files.bridge_content.contains("__alef_wb_json"),
        "a shared document param must not gain a reply path;\nactual:\n{}",
        files.bridge_content
    );
}

/// #1121: a Rust trait method with a default body is optional on the Java host interface and
/// its vtable slot stays null unless the implementation overrides the interface default.
#[test]
fn defaulted_trait_method_is_optional_and_skipped_in_vtable_until_overridden() {
    let mut capabilities = make_method(
        "capabilities",
        TypeRef::Named("RendererCapabilities".to_string()),
        vec![],
    );
    capabilities.has_default_impl = true;
    let trait_def = make_trait(
        "Renderer",
        vec![make_method("render", TypeRef::String, vec![]), capabilities],
    );
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );

    let interface = files.interface_content.as_str();
    assert!(
        interface
            .contains("    /** capabilities. */\n    default RendererCapabilities capabilities() throws Exception {"),
        "defaulted method must have a default body with normal Java indentation:\n{interface}"
    );
    assert!(
        interface.contains("    }\n}") && !interface.contains("}}"),
        "the interface must close each method on its own line and end with a single brace:\n{interface}"
    );
    assert!(
        interface.contains("throw new UnsupportedOperationException(\"IRenderer.capabilities is not overridden\");"),
        "default body must signal that the host did not override the method:\n{interface}"
    );
    assert!(
        interface.contains("String render() throws Exception;"),
        "required method must remain abstract:\n{interface}"
    );
    assert!(
        !interface.contains("RendererCapabilities capabilities() throws Exception;"),
        "defaulted method must not stay abstract:\n{interface}"
    );

    let bridge = files.bridge_content.as_str();
    assert!(
        bridge.contains("if (!isOverridden(\"capabilities\")) {"),
        "optional stub must be skipped when the host did not override it:\n{bridge}"
    );
    assert!(
        !bridge.contains("if (!isOverridden(\"render\")) {"),
        "required stub must always be installed:\n{bridge}"
    );
    assert!(
        bridge.contains("return !impl.getClass().getMethod(methodName, method.getParameterTypes()).isDefault();"),
        "override check must inspect whether the resolved interface method is a default:\n{bridge}"
    );
    assert!(
        bridge.contains("this.vtable.fill((byte) 0);"),
        "vtable must be zeroed so skipped slots remain null:\n{bridge}"
    );
    assert_eq!(
        files.vtable_slot_names,
        vec!["free_string", "free_user_data", "render", "capabilities"],
        "optional methods must keep their vtable slot even when their pointer is left null"
    );
}

fn mut_param_method(ty_name: &str) -> (TypeDef, HashSet<&'static str>) {
    let mut param = ParamDef {
        name: "document".to_string(),
        ty: TypeRef::Named(ty_name.to_string()),
        ..Default::default()
    };
    param.is_ref = true;
    param.is_mut = true;
    let trait_def = make_trait(
        "PostProcessor",
        vec![make_method("process", TypeRef::Unit, vec![param])],
    );
    (trait_def, HashSet::new())
}

#[test]
fn writeback_null_return_skips_out_slot() {
    let (trait_def, _) = mut_param_method("Document");
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
    );
    let bridge = &files.bridge_content;
    assert!(
        bridge.contains("if (__alef_wb_result != null) {"),
        "a null host return must leave the out slot untouched;\nactual:\n{bridge}"
    );
    assert!(
        !bridge.contains("\"null\" :"),
        "must not serialise a literal null document;\nactual:\n{bridge}"
    );
}

#[test]
fn writeback_opaque_mut_param_is_not_written_back() {
    let (trait_def, _) = mut_param_method("Handle");
    let visible = all_named_visible(&trait_def.methods);
    let excluded = HashSet::new();
    let opaque: HashSet<String> = ["Handle".to_string()].into_iter().collect();
    let files = gen_trait_bridge_files_with_opaque(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &excluded,
        &[],
        &opaque,
    );
    assert!(
        !files.bridge_content.contains("__alef_wb_json"),
        "opaque handle must not use the JSON write-back channel;\nactual:\n{}",
        files.bridge_content
    );
    assert!(
        files
            .bridge_content
            .contains("MemorySegment document_in, MemorySegment outDocument"),
        "the Rust vtable always passes the reply slot, so the handler must declare it;\nactual:\n{}",
        files.bridge_content
    );
    assert!(
        files.interface_content.contains("void process(Handle document)"),
        "interface must keep a void return for an opaque handle;\nactual:\n{}",
        files.interface_content
    );
}

#[test]
fn two_mut_params_with_one_opaque_declare_no_reply_slot_and_write_nothing() {
    let mut_param = |name: &str, ty: &str| ParamDef {
        name: name.to_string(),
        ty: TypeRef::Named(ty.to_string()),
        is_ref: true,
        is_mut: true,
        ..Default::default()
    };
    let trait_def = make_trait(
        "PostProcessor",
        vec![make_method(
            "process",
            TypeRef::Unit,
            vec![mut_param("document", "Document"), mut_param("handle", "Handle")],
        )],
    );
    let visible = all_named_visible(&trait_def.methods);
    let opaque: HashSet<String> = ["Handle".to_string()].into_iter().collect();
    let files = gen_trait_bridge_files_with_opaque(
        &trait_def,
        "krz",
        "dev.sample_crate",
        false,
        None,
        None,
        &visible,
        &HashSet::new(),
        &[],
        &opaque,
    );
    let bridge = &files.bridge_content;
    assert!(!bridge.contains("outDocument"), "{bridge}");
    assert!(!bridge.contains("__alef_wb_json"), "{bridge}");
    assert!(
        files.interface_content.contains("void process("),
        "{}",
        files.interface_content
    );
}

/// Returned strings get an arena each, closed by `freeString`; the vtable leads with its size.
#[test]
fn bridge_frees_each_callback_string_and_sizes_the_vtable() {
    let trait_def = make_trait("OcrBackend", vec![make_method("process", TypeRef::String, vec![])]);
    let visible = all_named_visible(&trait_def.methods);
    let files = gen_trait_bridge_files(
        &trait_def,
        "krz",
        "dev.sample_crate",
        true,
        None,
        None,
        &visible,
        &HashSet::new(),
        &[],
    );
    let body = files.bridge_content.as_str();

    for line in [
        "this.vtable.set(ValueLayout.JAVA_LONG, 0L, VTABLE_SIZE);",
        "ValueLayout.JAVA_LONG,",
        "Arena stringArena = Arena.ofShared();",
        "Arena stringArena = callbackStrings.remove(ptr.address());",
        "stringArena.close();",
        "MemorySegment message = allocateCallbackString(",
        "allocateCallbackString(impl.name())",
        "allocateCallbackString(impl.version())",
        "Arena.global());",
        "NATIVE_OWNED.put(bridge.userData, bridge);",
        "NATIVE_OWNED.remove(bridge.userData);",
    ] {
        assert!(body.contains(line), "missing `{line}`:\n{body}");
    }
    assert!(
        !body.contains(" arena.allocateFrom("),
        "no callback string may live in the bridge arena:\n{body}"
    );
}
