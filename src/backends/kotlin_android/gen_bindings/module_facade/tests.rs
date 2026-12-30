use super::*;
use crate::core::ir::{FunctionDef, ParamDef, PrimitiveType, TypeRef};

fn make_get_language_fn() -> FunctionDef {
    FunctionDef {
        name: "get_language".to_string(),
        rust_path: "sample_capsule::get_language".to_string(),
        original_rust_path: String::new(),
        params: vec![ParamDef {
            name: "name".to_string(),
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
        return_type: TypeRef::Named("Language".to_string()),
        original_return_type: None,
        is_async: false,
        error_type: None,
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
    }
}

#[test]
fn capsule_wrapper_errors_when_construct_expr_empty() {
    let func = make_get_language_fn();
    let cfg = HostCapsuleTypeConfig {
        host_type: "com.example.Language".to_string(),
        package: String::new(),
        package_version: String::new(),
        construct_expr: String::new(),
        ..Default::default()
    };
    let mut body = String::new();
    emit_capsule_function_wrapper(&mut body, &func, "SampleBridge", &cfg);
    assert!(
        body.contains("ALEF ERROR"),
        "empty construct_expr must produce ALEF ERROR. Got:\n{body}"
    );
    assert!(
        body.contains("construct_expr"),
        "error must name the missing field. Got:\n{body}"
    );
}

#[test]
fn capsule_wrapper_errors_when_host_type_empty() {
    let func = make_get_language_fn();
    let cfg = HostCapsuleTypeConfig {
        host_type: String::new(),
        package: String::new(),
        package_version: String::new(),
        construct_expr: "com.example.Language({ptr})".to_string(),
        ..Default::default()
    };
    let mut body = String::new();
    emit_capsule_function_wrapper(&mut body, &func, "SampleBridge", &cfg);
    assert!(
        body.contains("ALEF ERROR"),
        "empty host_type must produce ALEF ERROR. Got:\n{body}"
    );
    assert!(
        body.contains("host_type"),
        "error must name the missing field. Got:\n{body}"
    );
}

#[test]
fn capsule_wrapper_constructs_host_language_without_alef_close_path() {
    let func = make_get_language_fn();
    let cfg = HostCapsuleTypeConfig {
        host_type: "dev.runtime.Language".into(),
        package: String::new(),
        package_version: String::new(),
        construct_expr: "dev.runtime.Language({ptr})".into(),
        ..Default::default()
    };
    let mut body = String::new();
    emit_capsule_function_wrapper(&mut body, &func, "SampleBridge", &cfg);

    assert!(body.contains("return dev.runtime.Language(capsulePtr)"), "{body}");
    assert!(
        !body.contains("nativeFreeLanguage"),
        "capsule ownership belongs to the host runtime: {body}"
    );
}

#[test]
fn opaque_handle_header_clears_ownership_before_idempotent_free() {
    let rendered = crate::backends::kotlin_android::template_env::render(
        "handle_wrapper_header.jinja",
        crate::alef_context! {
            class_name => "ResourceHandle",
            bridge_name => "SampleBridge",
            free_name => "nativeFreeResourceHandle",
        },
    );

    assert!(rendered.contains("@Synchronized get()"), "{rendered}");
    assert!(
        rendered.contains("check(nativeHandle != 0L) { \"ResourceHandle is closed\" }"),
        "{rendered}"
    );
    assert!(rendered.contains("if (ownedHandle == 0L) return"), "{rendered}");
    let clear = rendered.find("nativeHandle = 0L").expect("ownership clear");
    let free = rendered
        .find("nativeFreeResourceHandle(ownedHandle)")
        .expect("native free");
    assert!(clear < free, "ownership must clear before native free: {rendered}");
}

#[test]
fn capsule_type_gets_no_handle_wrapper_class_or_free_call() {
    let language_type = crate::core::ir::TypeDef {
        name: "Language".to_string(),
        rust_path: "sample_capsule::Language".to_string(),
        is_opaque: true,
        is_return_type: true,
        ..Default::default()
    };
    let api = crate::core::ir::ApiSurface {
        types: vec![language_type],
        functions: vec![make_get_language_fn()],
        ..Default::default()
    };
    let capsule_config = HostCapsuleTypeConfig {
        host_type: "dev.runtime.Language".to_string(),
        package: String::new(),
        package_version: String::new(),
        construct_expr: "dev.runtime.Language({ptr})".to_string(),
        ..Default::default()
    };
    let config = crate::core::config::ResolvedCrateConfig {
        kotlin_android: Some(crate::core::config::KotlinAndroidConfig {
            capsule_types: std::collections::HashMap::from([("Language".to_string(), capsule_config)]),
            ..Default::default()
        }),
        ..Default::default()
    };
    let visible_functions: Vec<&crate::core::ir::FunctionDef> = api.functions.iter().collect();
    let mut files = Vec::new();

    super::handle_wrappers::emit_handle_wrappers(
        &api,
        &super::handle_wrappers::HandleWrapperContext {
            config: &config,
            kotlin_source_dir: std::path::Path::new("src/main/kotlin"),
            package: "dev.sample",
            bridge_name: "SampleBridge",
        },
        &mut files,
        &visible_functions,
    );

    assert!(
        files.is_empty(),
        "a capsule-typed return must not get a handle-wrapper .kt file: {files:?}"
    );
}

#[test]
fn android_trait_bridge_lifecycle_functions_are_managed_by_bridge_object() {
    let config = crate::core::config::ResolvedCrateConfig {
        trait_bridges: vec![crate::core::config::TraitBridgeConfig {
            trait_name: "DocumentExtractor".to_string(),
            register_fn: Some("register_document_extractor".to_string()),
            unregister_fn: Some("unregister_document_extractor".to_string()),
            clear_fn: Some("clear_document_extractors".to_string()),
            ..crate::core::config::TraitBridgeConfig::default()
        }],
        ..crate::core::config::ResolvedCrateConfig::default()
    };

    assert!(trait_bridge_manages_android_function(
        "register_document_extractor",
        &config
    ));
    assert!(trait_bridge_manages_android_function(
        "unregister_document_extractor",
        &config
    ));
    assert!(trait_bridge_manages_android_function(
        "clear_document_extractors",
        &config
    ));
    assert!(!trait_bridge_manages_android_function(
        "list_document_extractors",
        &config
    ));
}

/// Regression: Jackson deprecated `ObjectMapper.setSerializationInclusion(...)` (since 2.13,
/// in favor of `setDefaultPropertyInclusion(...)`). The two are drop-in equivalents on
/// `ObjectMapper` itself — no need to migrate the whole facade mapper to `JsonMapper.builder()`
/// — so the fix is a straight rename that keeps the same mutable-chain construction style.
#[test]
fn facade_jackson_config_uses_the_non_deprecated_default_property_inclusion_setter() {
    let rendered = crate::backends::kotlin_android::template_env::render(
        "kotlin_android_json_mapper.jinja",
        crate::alef_context! {
            mapper_object => "SampleBridgeJson",
            duration_millis_module => crate::backends::kotlin::duration_millis_jackson_module(8),
        },
    );

    assert!(
        rendered.contains(
            "JsonInclude.Value.construct(\n                    com.fasterxml.jackson.annotation.JsonInclude.Include.NON_NULL,\n                    com.fasterxml.jackson.annotation.JsonInclude.Include.ALWAYS,"
        ),
        "facade mapper must configure inclusion via the non-deprecated setter: {rendered}"
    );
    assert!(
        !rendered.contains(".setSerializationInclusion("),
        "facade mapper must not call the deprecated (since Jackson 2.13) setSerializationInclusion: {rendered}"
    );
}

/// Regression: `kotlin.time.Duration` is an inline class over a `Long`, and Jackson with no
/// codec writes its raw bit pattern (nanoseconds shifted by the unit bit) — `100.milliseconds`
/// became `200000000` on the wire, which the Rust `duration_ms` adapter read as ~2.3 days.
/// a consumer's fixed-wait kotlin_android e2e test hung on exactly that until the CI
/// job timeout. Every mapper that marshals a DTO across JNI must carry the millisecond codec.
#[test]
fn every_android_dto_mapper_encodes_kotlin_duration_as_milliseconds() {
    let module = crate::backends::kotlin::duration_millis_jackson_module(8);
    let facade = crate::backends::kotlin_android::template_env::render(
        "kotlin_android_json_mapper.jinja",
        crate::alef_context! {
            mapper_object => "SampleBridgeJson",
            duration_millis_module => module.clone(),
            byte_array_module => crate::backends::kotlin::byte_array_jackson_module(12),
        },
    );
    let streaming = crate::backends::kotlin_android::template_env::render(
        "android_streaming_mapper.jinja",
        crate::alef_context! {
            duration_millis_module => module.clone(),
            byte_array_module => crate::backends::kotlin::byte_array_jackson_module(8),
        },
    );
    let value_method = crate::backends::kotlin::template_env::render(
        "value_method_mapper.jinja",
        crate::alef_context! {
            name => "VALUE_METHOD_MAPPER",
            duration_millis_module => crate::backends::kotlin::duration_millis_jackson_module(4),
            byte_array_module => crate::backends::kotlin::byte_array_jackson_module(4),
        },
    );
    for (name, rendered) in [
        ("facade", facade),
        ("streaming", streaming),
        ("value-method", value_method),
    ] {
        assert!(
            rendered.contains("gen.writeNumber(value.inWholeMilliseconds)"),
            "{name} mapper must serialize kotlin.time.Duration as whole milliseconds, got:\n{rendered}"
        );
        assert!(
            rendered.contains("with(kotlin.time.Duration) { p.longValue.milliseconds }"),
            "{name} mapper must deserialize a millisecond integer into kotlin.time.Duration, got:\n{rendered}"
        );
        assert!(
            rendered.contains("for (b in value) gen.writeNumber(b.toInt() and 0xff)"),
            "{name} mapper must serialize ByteArray as an integer array, got:\n{rendered}"
        );
        let codec_at = rendered
            .find("kotlin.time.Duration::class.java")
            .expect("codec present");
        let kotlin_module_at = rendered.find("KotlinModule.Builder()").unwrap_or(usize::MAX);
        assert!(
            codec_at < kotlin_module_at,
            "{name} mapper must register the Duration codec before the KotlinModule, got:\n{rendered}"
        );
    }
}

fn list_param(name: &str, element: &str) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty: TypeRef::Vec(Box::new(TypeRef::Named(element.to_string()))),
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
    }
}

#[test]
fn a_list_of_dtos_is_serialized_through_a_writer_pinned_to_the_element_type() {
    let opaque = HashSet::new();
    let rendered = facade_types::bridge_arg(&list_param("actions", "PageAction"), &opaque);

    // ~keep A bare mapper.writeValueAsString(list) erases the element type to Object, and Jackson
    // ~keep then resolves each element's serializer from its runtime class with no base-type
    // ~keep context -- so the @JsonTypeInfo discriminator on a sealed base is never written and
    // ~keep the native side rejects the payload with "missing field `type`". Pinning the declared
    // ~keep element type is what makes polymorphic serialization fire, and it is what the Java
    // ~keep emitter has always done.
    assert!(
        rendered.contains("constructCollectionType"),
        "a List<Dto> argument must be written through a type-pinned writer, got: {rendered}"
    );
    assert!(
        rendered.contains("PageAction::class.java"),
        "the writer must name the element type, got: {rendered}"
    );
}

#[test]
fn a_list_of_strings_is_serialized_without_a_type_pinned_writer() {
    let opaque = HashSet::new();
    let mut param = list_param("urls", "unused");
    param.ty = TypeRef::Vec(Box::new(TypeRef::String));
    let rendered = facade_types::bridge_arg(&param, &opaque);

    assert_eq!(
        rendered, "mapper.writeValueAsString(urls)",
        "a list of scalars has no polymorphism to preserve and should stay plain"
    );
}

#[test]
fn optional_u32_uses_minus_one_for_none_and_passes_zero_through() {
    let param = ParamDef {
        name: "max_findings".to_string(),
        ty: TypeRef::Primitive(PrimitiveType::U32),
        optional: true,
        ..Default::default()
    };

    let rendered = facade_types::bridge_arg(&param, &HashSet::new());

    assert_eq!(rendered, "maxFindings ?: -1");
}

/// Android trait dispatchers and the module facade must share one configured Jackson mapper
/// (including the Duration codec). The shared object file is emitted whenever an active trait
/// bridge exists, and every dispatcher and facade references it rather than constructing a
/// bare `jacksonObjectMapper()`.
#[test]
fn shared_json_mapper_file_is_emitted_for_active_trait_bridge() {
    let config = crate::core::config::ResolvedCrateConfig {
        name: "demo".to_string(),
        trait_bridges: vec![crate::core::config::TraitBridgeConfig {
            trait_name: "DocumentExtractor".to_string(),
            register_fn: Some("register_document_extractor".to_string()),
            ..crate::core::config::TraitBridgeConfig::default()
        }],
        ..crate::core::config::ResolvedCrateConfig::default()
    };
    let api = crate::core::ir::ApiSurface::default();
    let mut files = Vec::new();
    super::emit_shared_json_mapper(
        &api,
        &config,
        std::path::Path::new("generated"),
        "dev.sample",
        &mut files,
    );
    assert_eq!(files.len(), 1, "one shared mapper file must be emitted");
    assert!(
        files[0].path.ends_with("DemoBridgeJson.kt"),
        "shared mapper file must be named after the bridge class: {:?}",
        files[0].path
    );
    assert!(
        files[0].content.contains("internal object DemoBridgeJson")
            && files[0]
                .content
                .contains("val mapper: com.fasterxml.jackson.databind.ObjectMapper"),
        "mapper object must expose a shared mapper: {}",
        files[0].content
    );

    let no_bridge = crate::core::config::ResolvedCrateConfig {
        name: "demo".to_string(),
        ..crate::core::config::ResolvedCrateConfig::default()
    };
    let mut empty = Vec::new();
    super::emit_shared_json_mapper(
        &api,
        &no_bridge,
        std::path::Path::new("generated"),
        "dev.sample",
        &mut empty,
    );
    assert!(
        empty.is_empty(),
        "no mapper file when no facade or bridge needs Jackson"
    );
}
