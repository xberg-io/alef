use super::*;

/// Regression: `Option<TaggedDataEnum>` and bare `TaggedDataEnum` scalar fields must use
/// `Option<JsValue>` / `JsValue` storage (not `Option<WasmFoo>` / `WasmFoo`) so that plain JS
/// object literals can be assigned without constructing explicit wasm-bindgen class instances.
///
/// Before this fix the error was: `Error: expected instance of WasmResponseFormat`.
#[test]
fn test_option_and_bare_tagged_data_enum_fields_use_js_value() {
    let backend = WasmBackend;

    let format_enum = EnumDef {
        is_non_exhaustive: false,
        name: "ResponseFormat".to_string(),
        rust_path: "test_lib::ResponseFormat".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Text".to_string(),
                sensitive: false,
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "_0".to_string(),
                    ty: TypeRef::Named("TextFormat".to_string()),
                    optional: false,
                    default: None,
                    doc: String::new(),
                    sanitized: false,
                    is_boxed: false,
                    type_rust_path: None,
                    cfg: None,
                    typed_default: None,
                    core_wrapper: alef::core::ir::CoreWrapper::None,
                    vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
                    newtype_wrapper: None,
                    is_set: false,
                    serde_rename: Some("text".to_string()),
                    serde_flatten: false,
                    serde_with: None,
                    serde_skip_serializing_if: false,
                    serde_skip: false,
                    sensitive: false,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    original_type: None,
                    ..Default::default()
                }],
                is_tuple: true,
                doc: String::new(),
                is_default: false,
                serde_rename: Some("text".to_string()),
                binding_excluded: false,
                binding_exclusion_reason: None,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
            EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "JsonObject".to_string(),
                fields: vec![],
                doc: String::new(),
                is_default: false,
                serde_rename: Some("json_object".to_string()),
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
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        has_default: false,
        serde_tag: Some("type".to_string()),
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        ..Default::default()
    };

    let request_type = make_type_def(
        "ChatRequest",
        vec![
            make_field("response_format", TypeRef::Named("ResponseFormat".to_string()), true),
            make_field("format", TypeRef::Named("ResponseFormat".to_string()), false),
        ],
    );

    let chat_fn = FunctionDef {
        name: "chat".to_string(),
        rust_path: "test_lib::chat".to_string(),
        original_rust_path: String::new(),
        params: vec![ParamDef {
            name: "request".to_string(),
            ty: TypeRef::Named("ChatRequest".to_string()),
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
        return_type: TypeRef::String,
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
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        // `TextFormat` must be ON the surface: `is_fully_flattened_internal_enum` resolves each
        // newtype payload against `types`, and an unresolvable one cannot be flattened (the
        // `.d.ts` would reference a type it never declares). Omitting it made this fixture
        // silently exercise the unresolvable path while its assertions described the resolved
        // one. ~keep
        types: vec![
            request_type,
            make_type_def("TextFormat", vec![make_field("value", TypeRef::String, false)]),
        ],
        functions: vec![chat_fn],
        enums: vec![format_enum],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config();
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");
    let content = &files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap().content;

    assert!(
        content.contains("response_format: Option<JsValue>"),
        "Option<TaggedDataEnum> struct field must be stored as Option<JsValue>;\nactual:\n{content}"
    );
    assert!(
        !content.contains("response_format: Option<WasmResponseFormat>"),
        "Option<TaggedDataEnum> must NOT be Option<WasmResponseFormat>;\nactual:\n{content}"
    );

    // The FIELD stays `Option<JsValue>` (asserted above) -- that is the bridging contract this
    // test exists to protect. The ACCESSORS are narrower: since 0.86.0 an internally tagged enum
    // whose every data variant flattens is a `is_fully_flattened_internal_enum`, and gets an
    // opaque `Wasm{Enum}Value` handle carrying `typescript_type = "Wasm{Enum}"` so the `.d.ts`
    // can express the discriminated union. That is a TypeScript-level narrowing only -- the
    // value crossing the boundary is the same plain object `JsValue` always carried. ~keep
    assert!(
        content.contains("pub fn response_format(&self) -> Option<WasmResponseFormatValue>"),
        "flattened-internal enum getter must return the typed handle;\nactual:\n{content}"
    );

    assert!(
        content.contains("fn set_response_format(&mut self, value: Option<WasmResponseFormatValue>)"),
        "flattened-internal enum setter must accept the typed handle;\nactual:\n{content}"
    );

    // ~keep Both directions are routed through the camelCase wire mirror -- that is what these two
    // assertions exist to pin -- and the call is wrapped in the camelCase recasing
    // pipeline (`codegen::json_wire_types`), so pinning one literal expression would re-break every
    // time that pipeline gains a step. Assert the two facts that actually matter instead: the
    // boundary crossing uses `serde_wasm_bindgen`, and the value is routed through the wire mirror
    // rather than the raw core enum. A declaration/runtime split here is silent -- `from_value`
    // falls through to `unwrap_or_default()` on a key mismatch -- which is why the runtime side is
    // asserted at all.
    assert!(
        content.contains("serde_wasm_bindgen::from_value::<serde_json::Value>(v.clone())")
            && content.contains("__AlefWireInWasmResponseFormat"),
        "Option<TaggedDataEnum> binding→core From impl must cross the boundary with \
         serde_wasm_bindgen and deserialize through the camelCase wire mirror;\nactual:\n{content}"
    );

    // ~keep The OUT direction deliberately does NOT use `serde_wasm_bindgen::to_value`, though the
    // IN direction above still uses `from_value`. `to_value` renders every serde map as a JS `Map`,
    // on which property access returns `undefined`, and a recased enum's pipeline hands it a
    // `serde_json::Value::Object` — xberg's wasm e2e read `metadata.format.sheetCount` as `NaN` and
    // `metadata.format.title` as `''` because of it. `JSON.parse` of the serialized text always
    // yields plain objects, which is what the `.d.ts` `ts_union` declares. Pin the two facts that
    // matter — routed through the camelCase wire mirror, and crossing as a plain object — not the
    // literal bridge expression, which is what left this assertion demanding the very call the fix
    // removed.
    assert!(
        content.contains("js_sys::JSON::parse(&serde_json::to_string(&__alef_wire_retag_")
            && content.contains("__AlefWireOutWasmResponseFormat"),
        "Option<TaggedDataEnum> core→binding From impl must serialize through the camelCase wire \
         mirror and cross the boundary as a plain object, not a JS Map;\nactual:\n{content}"
    );

    assert!(
        content.contains("format: JsValue"),
        "bare TaggedDataEnum struct field must be stored as JsValue;\nactual:\n{content}"
    );
    assert!(
        !content.contains("format: WasmResponseFormat"),
        "bare TaggedDataEnum must NOT be WasmResponseFormat;\nactual:\n{content}"
    );

    // Same TypeScript-level narrowing as the `Option` case above: the stored field is still
    // `JsValue`, the accessors carry the typed handle. ~keep
    assert!(
        content.contains("pub fn format(&self) -> WasmResponseFormatValue"),
        "flattened-internal enum getter must return the typed handle;\nactual:\n{content}"
    );

    assert!(
        content.contains("fn set_format(&mut self, value: WasmResponseFormatValue)"),
        "flattened-internal enum setter must accept the typed handle;\nactual:\n{content}"
    );

    // ~keep Same reasoning as the `Option` pair above: IN crosses with `serde_wasm_bindgen`, OUT
    // deliberately does not, and both route through the camelCase recasing pipeline.
    assert!(
        content.contains("serde_wasm_bindgen::from_value::<serde_json::Value>(val.format.clone())")
            && content.contains("__AlefWireInWasmResponseFormat"),
        "bare TaggedDataEnum binding→core From impl must cross the boundary with serde_wasm_bindgen \
         and deserialize through the camelCase wire mirror;\nactual:\n{content}"
    );

    assert!(
        content.contains("format: js_sys::JSON::parse(&serde_json::to_string(&__alef_wire_retag_")
            && content.contains("__AlefWireOutWasmResponseFormat"),
        "bare TaggedDataEnum core→binding From impl must serialize through the camelCase wire \
         mirror and cross the boundary as a plain object, not a JS Map;\nactual:\n{content}"
    );

    assert!(
        content.contains("response_format: Option<JsValue>"),
        "Option<TaggedDataEnum> constructor param must be Option<JsValue>;\nactual:\n{content}"
    );
    assert!(
        !content.contains("response_format: Option<WasmResponseFormat>"),
        "Option<TaggedDataEnum> constructor param must NOT be Option<WasmResponseFormat>;\nactual:\n{content}"
    );

    assert!(
        content.contains("pub fn new(format: JsValue, responseFormat: Option<JsValue>)"),
        "bare TaggedDataEnum constructor param must be JsValue, optional must be Option<JsValue>;\nactual:\n{content}"
    );
}

#[test]
fn test_required_tagged_data_enum_field_decode_does_not_require_default() {
    let backend = WasmBackend;
    let authentication = EnumDef {
        is_non_exhaustive: false,
        name: "Authentication".to_string(),
        rust_path: "test_lib::Authentication".to_string(),
        original_rust_path: String::new(),
        variants: vec![EnumVariant {
            is_non_exhaustive: false,
            serde_untagged: false,
            name: "Bearer".to_string(),
            sensitive: false,
            fields: vec![make_field("token", TypeRef::String, false)],
            is_tuple: false,
            doc: String::new(),
            is_default: false,
            serde_rename: Some("bearer".to_string()),
            binding_excluded: false,
            binding_exclusion_reason: None,
            originally_had_data_fields: true,
            cfg: None,
            version: Default::default(),
        }],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        has_default: false,
        serde_tag: Some("type".to_string()),
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        ..Default::default()
    };
    assert!(!authentication.has_default, "fixture must reproduce a non-Default enum");

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![make_type_def(
            "Report",
            vec![make_field(
                "authentication",
                TypeRef::Named("Authentication".to_string()),
                false,
            )],
        )],
        functions: vec![FunctionDef {
            name: "submit_report".to_string(),
            rust_path: "test_lib::submit_report".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "report".to_string(),
                ty: TypeRef::Named("Report".to_string()),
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
        enums: vec![authentication],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generate_bindings should succeed");
    let content = &files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap().content;
    let required_decode = "authentication: serde_wasm_bindgen::from_value(val.authentication.clone())\
        .unwrap_or_else(|error| wasm_bindgen::throw_val(wasm_bindgen::JsValue::from_str(&error.to_string())))";

    assert!(
        content.contains(required_decode),
        "required tagged enum must throw on invalid input: {content}"
    );
    assert!(
        !content
            .contains("authentication: serde_wasm_bindgen::from_value(val.authentication.clone()).unwrap_or_default()"),
        "required tagged enum must not impose Default: {content}"
    );
}

#[test]
fn test_constructor_params_camel_case() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "MyConfig".to_string(),
            rust_path: "test_lib::MyConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("field_one", TypeRef::Primitive(PrimitiveType::Bool), false),
                make_field("field_two", TypeRef::String, false),
                make_field("field_three", TypeRef::Primitive(PrimitiveType::U32), true),
            ],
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
            doc: "Test config with snake_case fields".to_string(),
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

    let config = make_config();

    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");
    let files = result.unwrap();

    let content = &files[0].content;

    assert!(
        content.contains("pub fn new(fieldOne: bool, fieldTwo: String, fieldThree: Option<u32>)"),
        "Constructor parameters must be camelCase for JS consumers; actual content:\n{content}"
    );

    assert!(
        content.contains("WasmAlefMyConfigData { field_one: fieldOne, field_two: fieldTwo, field_three: fieldThree }"),
        "Struct literal must use explicit field syntax with renamed params; actual content:\n{content}"
    );
}

#[test]
fn test_wasm_js_name_on_non_opaque_struct() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("enabled", TypeRef::Primitive(PrimitiveType::Bool), false),
            ],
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
            doc: "Test configuration".to_string(),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("#[wasm_bindgen]\npub struct WasmConfig"),
        "Non-opaque struct should be exported as the prefixed Rust name (no js_name override); actual content:\n{content}"
    );
    assert!(
        !content.contains("js_name = \"Config\""),
        "Non-opaque struct must NOT strip the wasm prefix via js_name; actual content:\n{content}"
    );
}

#[test]
fn test_wasm_js_name_on_opaque_struct() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Parser".to_string(),
            rust_path: "test_lib::Parser".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "parse".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                is_static: false,
                is_async: false,
                error_type: None,
                doc: "Parse source code".to_string(),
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
            is_opaque: true,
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
            doc: "Parser handle".to_string(),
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

    let config = make_config();
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("#[wasm_bindgen]\npub struct WasmParser"),
        "Opaque struct should be exported as the prefixed Rust name (no js_name override); actual content:\n{content}"
    );
    assert!(
        !content.contains("js_name = \"Parser\""),
        "Opaque struct must NOT strip the wasm prefix via js_name; actual content:\n{content}"
    );
}

#[test]
fn test_wasm_js_name_on_unit_enum() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Mode".to_string(),
            rust_path: "test_lib::Mode".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Fast".to_string(),
                    fields: vec![],
                    doc: "Fast mode".to_string(),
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
                    name: "Accurate".to_string(),
                    fields: vec![],
                    doc: "Accurate mode".to_string(),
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
            doc: "Processing mode".to_string(),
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
    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok(), "Generation should succeed");
    let files = result.unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("#[wasm_bindgen]\n#[derive(Clone, Copy, PartialEq, Eq)]\npub enum WasmMode"),
        "Unit enum should be exported as the prefixed Rust name (no js_name override); actual content:\n{content}"
    );
    assert!(
        !content.contains("js_name = \"Mode\""),
        "Unit enum must NOT strip the wasm prefix via js_name; actual content:\n{content}"
    );
}
