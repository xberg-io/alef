use super::*;

/// Enum-level rustdoc and per-variant rustdoc must be emitted on the generated
/// `#[napi(string_enum)]` so napi-derive forwards them to JSDoc on the
/// `export declare enum` and its members in the `.d.ts`.
#[test]
fn enum_and_variant_docs_emitted_as_rustdoc() {
    let backend = NapiBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "AssetCategory".to_string(),
            rust_path: "test_lib::AssetCategory".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Document".to_string(),
                    fields: vec![],
                    doc: "A textual document (HTML, PDF, …).".to_string(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Image".to_string(),
                    fields: vec![],
                    doc: String::new(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
            ],
            methods: vec![],
            doc: "The category of a downloaded asset.".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config();
    let files = backend.generate_bindings(&api, &config).expect("should succeed");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs")
        .content
        .clone();

    assert!(
        content.contains("/// The category of a downloaded asset."),
        "enum-level rustdoc must precede the napi enum attribute; content:\n{content}"
    );
    assert!(
        content.contains("/// A textual document (HTML, PDF, …)."),
        "variant-level rustdoc must precede the variant declaration; content:\n{content}"
    );
}

/// A function with a single-line rustdoc must emit a single `///` line above
/// the `#[napi]` attribute. A function with a multi-line rustdoc must emit one `///` line per source line.
#[test]
fn function_doc_emitted_as_rustdoc_single_and_multiline() {
    let backend = NapiBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![
            FunctionDef {
                name: "scrape_one".to_string(),
                rust_path: "test_lib::scrape_one".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Scrape a single URL.".to_string(),
                cfg: None,
                sanitized: false,
                return_sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
            FunctionDef {
                name: "crawl".to_string(),
                rust_path: "test_lib::crawl".to_string(),
                original_rust_path: String::new(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: "Crawl a site recursively.\n\nFollows links up to a configured depth.".to_string(),
                cfg: None,
                sanitized: false,
                return_sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
        ],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config();
    let files = backend.generate_bindings(&api, &config).expect("should succeed");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs")
        .content
        .clone();

    assert!(
        content.contains("/// Scrape a single URL."),
        "single-line function rustdoc must be emitted as one `///` line; content:\n{content}"
    );
    assert!(
        content.contains("/// Crawl a site recursively."),
        "multi-line function rustdoc must emit first line; content:\n{content}"
    );
    assert!(
        content.contains("/// Follows links up to a configured depth."),
        "multi-line function rustdoc must emit each line; content:\n{content}"
    );
}

#[test]
fn test_vec_vec_string_field_conversion_emits_no_trailing_angle_bracket() {
    let backend = NapiBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "LinkMetadata".to_string(),
            rust_path: "test_lib::LinkMetadata".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("href", TypeRef::String, false), {
                let mut f = make_field(
                    "attributes",
                    TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(TypeRef::String)))),
                    false,
                );
                f.sanitized = true;
                f
            }],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_default: false,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: "Link metadata.".to_string(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &make_config()).unwrap();
    let lib_rs = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .unwrap();
    let content = lib_rs.content.as_str();

    assert!(
        content.contains(".collect::<Vec<Vec<String>>>()"),
        "non-optional Vec<Vec<String>> collect must end with `>()`; content:\n{content}"
    );
    assert!(
        !content.contains(".collect::<Vec<Vec<String>>>()>"),
        "stray `>` after collect type ascription must not appear; content:\n{content}"
    );
}

#[test]
fn test_trait_bridge_function_uses_alias_rust_path_outside_visitor_module() {
    let backend = NapiBackend;
    let mut config = make_config();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "Renderer".to_string(),
        type_alias: Some("RendererHandle".to_string()),
        context_type: Some("RenderContext".to_string()),
        result_type: Some("RenderResult".to_string()),
        ..Default::default()
    }]);
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "Renderer".to_string(),
                rust_path: "test_lib::callbacks::Renderer".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "render".to_string(),
                    params: vec![ParamDef {
                        name: "context".to_string(),
                        ty: TypeRef::Named("RenderContext".to_string()),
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
                        core_wrapper: alef::core::ir::CoreWrapper::None,
                    }],
                    return_type: TypeRef::Named("RenderResult".to_string()),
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
                    has_default_impl: true,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    version: Default::default(),
                }],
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
            },
            TypeDef {
                name: "RenderContext".to_string(),
                rust_path: "test_lib::callbacks::RenderContext".to_string(),
                original_rust_path: String::new(),
                fields: vec![make_field("depth", TypeRef::Primitive(PrimitiveType::U32), false)],
                methods: vec![],
                is_opaque: false,
                is_clone: false,
                is_copy: false,
                doc: String::new(),
                cfg: None,
                is_trait: false,
                has_default: false,
                has_stripped_cfg_fields: false,
                is_return_type: false,
                serde_rename_all: None,
                has_serde: true,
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
            },
            TypeDef {
                name: "RendererHandle".to_string(),
                rust_path: "test_lib::callbacks::RendererHandle".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: true,
                is_clone: true,
                is_copy: false,
                doc: String::new(),
                cfg: None,
                is_trait: false,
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
            },
        ],
        functions: vec![FunctionDef {
            name: "render_page".to_string(),
            rust_path: "test_lib::render_page".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "renderer".to_string(),
                ty: TypeRef::Named("RendererHandle".to_string()),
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
                core_wrapper: alef::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Unit,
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
        }],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "RenderResult".to_string(),
            rust_path: "test_lib::callbacks::RenderResult".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Continue".to_string(),
                fields: vec![],
                doc: String::new(),
                is_default: true,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: false,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            }],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            is_copy: false,
            has_serde: true,
            has_default: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend
        .generate_bindings(&api, &config)
        .expect("should generate bindings");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs should be generated")
        .content
        .as_str();

    assert!(
        content.contains("as test_lib::callbacks::RendererHandle"),
        "bridge cast must use RendererHandle rust_path; content:\n{content}"
    );
    assert!(
        !content.contains("test_lib::visitor::RendererHandle"),
        "bridge cast must not assume visitor module; content:\n{content}"
    );
}

/// Regression: the napi `#[napi(constructor)]` for an opaque type with `&mut self`
/// methods (stored as `Arc<Mutex<T>>`) must `Mutex::new`-wrap the core value.
/// Previously it emitted `Arc::new(T::new())`, which mismatched the `Arc<Mutex<T>>`
/// field and failed to compile (E0308 in ts-pack-core-node JsParser).
#[test]
fn napi_constructor_mutex_wraps_when_type_has_mut_methods() {
    let backend = NapiBackend;
    let counter = TypeDef {
        name: "Counter".to_string(),
        rust_path: "test_lib::Counter".to_string(),
        is_opaque: true,
        has_default: true,
        methods: vec![
            MethodDef {
                name: "new".to_string(),
                return_type: TypeRef::Named("Counter".to_string()),
                receiver: None,
                cfg: None,
                ..Default::default()
            },
            MethodDef {
                name: "increment".to_string(),
                return_type: TypeRef::Unit,
                receiver: Some(ReceiverKind::RefMut),
                cfg: None,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![counter],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &make_config()).unwrap();
    let lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs generated");

    assert!(
        lib.content
            .contains("std::sync::Arc::new(std::sync::Mutex::new(test_lib::Counter::new()))"),
        "constructor for a Mutex-wrapped opaque type must Mutex::new-wrap the core value. Got:\n{}",
        lib.content
    );
}

/// Data-carrying tagged enums are emitted as objects, not string enums, so there is no set of
/// string literals to widen to and the field must keep its nominal type.
#[test]
fn tagged_data_enum_field_keeps_its_nominal_ts_type() {
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Envelope".to_string(),
            rust_path: "test_lib::Envelope".to_string(),
            fields: vec![make_field("payload", TypeRef::Named("Payload".to_string()), false)],
            ..Default::default()
        }],
        enums: vec![EnumDef {
            name: "Payload".to_string(),
            rust_path: "test_lib::Payload".to_string(),
            variants: vec![EnumVariant {
                name: "Text".to_string(),
                fields: vec![make_field("_0", TypeRef::String, false)],
                ..Default::default()
            }],
            serde_tag: Some("type".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };

    let files = NapiBackend.generate_bindings(&api, &make_config()).unwrap();
    let content: String = files.iter().map(|f| f.content.as_str()).collect::<Vec<_>>().join("\n");

    assert!(
        !content.contains("ts_type = \"Payload"),
        "a tagged data enum has no string literals to widen to; got:\n{content}"
    );
}

/// napi re-emits a gated method's `#[cfg]` rather than filtering it: `#[napi]` expands to a real
/// Rust item and the scaffolded node crate declares every referenced cfg feature as a default-on
/// passthrough, so `rustc` resolves the gate.
///
/// The registration side is what makes this safe to do one-sidedly: napi has no separate registry
/// for methods — `#[napi]` self-registers at macro expansion — so the gate has to sit *above* the
/// `#[napi]` attribute on the same item. If it drifted below (or onto a different item), the method
/// would be compiled out while still being registered. That adjacency is the assertion. ~keep
#[test]
fn napi_emits_a_cfg_gated_method_with_its_gate_above_the_napi_attribute() {
    let backend = NapiBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "StreamClient".to_string(),
            rust_path: "test_lib::StreamClient".to_string(),
            is_opaque: true,
            methods: vec![
                MethodDef {
                    name: "ungated_ping".to_string(),
                    receiver: Some(ReceiverKind::Ref),
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    cfg: None,
                    ..MethodDef::default()
                },
                MethodDef {
                    name: "gated_stream".to_string(),
                    receiver: Some(ReceiverKind::Ref),
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    cfg: Some("feature = \"streaming\"".to_string()),
                    ..MethodDef::default()
                },
            ],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generation should succeed");
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("lib.rs must be generated")
        .content
        .clone();

    const GATE: &str = "#[cfg(feature = \"streaming\")]";

    assert_eq!(
        content.matches(GATE).count(),
        2,
        "the gated method and its additive async variant both carry the gate, and the ungated control none, got:\n{content}"
    );
    assert!(
        content.contains("#[cfg(feature = \"streaming\")]\n    #[napi(js_name = \"gatedStreamAsync\")]"),
        "the async variant is gated too:\n{content}"
    );

    let gate_at = content.find(GATE).expect("the gated method must carry its gate");
    let method_at = content
        .find("fn gated_stream")
        .expect("the gated method must still be emitted");
    let napi_attr_at = content[gate_at..method_at]
        .find("#[napi")
        .map(|offset| gate_at + offset)
        .expect("the gate must be followed by the #[napi] attribute of the same method");
    assert!(
        gate_at < napi_attr_at && napi_attr_at < method_at,
        "order must be #[cfg] -> #[napi] -> fn so the gate governs the self-registering item:\n{content}"
    );

    assert!(
        content.contains("fn ungated_ping"),
        "the ungated control must still be emitted:\n{content}"
    );
}

/// The OCR backend's threadsafe payload carries the page image as an owned `Vec<u8>` that
/// `Buffer::from` takes by value; cloning it there copied every page image a second time on the
/// way to the JS thread. ~keep
#[test]
fn napi_ocr_bridge_moves_the_owned_image_into_its_buffer() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let (trait_def, api) = make_ocr_backend_api_with_a_bulk_skipped_field();
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("napi::bindgen_prelude::Buffer::from(image_bytes)"),
        "the owned payload image must move into the Buffer:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("Buffer::from(image_bytes.clone())"),
        "the owned payload image must not be cloned into the Buffer:\n{}",
        code.code
    );
    assert!(
        code.code.contains("let __payload = (image_bytes.to_vec(),"),
        "the borrowed `&[u8]` still needs its one copy into the owned payload:\n{}",
        code.code
    );
}

/// `OcrConfig::tessdata_bytes` is serde-skipped, runtime-injected, and 4-15 MB per language.
/// Cloning it into the host's object once per page, and encoding it as a JS number array, was
/// the dominant cost of an OCR page; the host gets the config without it instead. ~keep
#[test]
fn napi_ocr_bridge_leaves_bulk_skipped_fields_out_of_the_host_config() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let (trait_def, api) = make_ocr_backend_api_with_a_bulk_skipped_field();
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains(
            "fn __alef_js_ocr_backend_bridge_ocr_config_host_param(value: &my_lib::OcrConfig) -> my_lib::OcrConfig"
        ),
        "the bridge must emit a host-facing constructor that omits the bulk field:\n{}",
        code.code
    );
    assert!(
        code.code.contains("tessdata_bytes: Default::default(),"),
        "the omitted field must be defaulted:\n{}",
        code.code
    );
    assert!(
        !code.code.contains("value.tessdata_bytes.clone()"),
        "the bulk field must not be cloned:\n{}",
        code.code
    );
    assert!(
        code.code
            .contains("__alef_js_ocr_backend_bridge_ocr_config_host_param(&config)"),
        "the owned payload must be built through the host-facing constructor:\n{}",
        code.code
    );
    assert!(
        code.code.contains("JsOcrConfig::from(config)"),
        "the callback must convert the already host-facing payload directly:\n{}",
        code.code
    );
}

/// The host-facing config is built once, in the owned payload. The threadsafe callback used to
/// run the same host-param helper a second time before converting the payload to its JS object,
/// rebuilding every field of the OCR config again on each page. ~keep
#[test]
fn napi_ocr_bridge_builds_the_host_config_once() {
    use alef::backends::napi::trait_bridge::gen_trait_bridge;

    let (trait_def, api) = make_ocr_backend_api_with_a_bulk_skipped_field();
    let bridge_cfg = make_plugin_bridge_cfg("OcrBackend");

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert_eq!(
        code.code
            .matches("__alef_js_ocr_backend_bridge_ocr_config_host_param(&config)")
            .count(),
        1,
        "the owned payload must be the only place the host-facing config is built:\n{}",
        code.code
    );
    assert!(
        code.code.contains("JsOcrConfig::from(config)"),
        "the payload config must convert directly to the JS object:\n{}",
        code.code
    );
}
