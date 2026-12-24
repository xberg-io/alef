use super::*;

/// Lock in the contract for `Map<String, NamedStruct>` fields in the WASM backend.
///
/// The WASM backend sets `map_uses_jsvalue = true`, which causes the entire `HashMap<K, V>` to be
/// serialised as a `JsValue`: wasm-bindgen cannot pass a Rust `HashMap` across the JS/Wasm
/// boundary directly.
///
/// Core→binding uses `js_sys::JSON::parse` (via a `serde_json::to_string` round-trip) to produce
/// a plain JS object; `serde_wasm_bindgen::to_value` is intentionally NOT used here because it
/// produces ES6 Maps for `serialize_map` calls, whereas callers expect plain JS objects.
/// Binding→core uses `serde_wasm_bindgen::from_value`.
///
/// This test locks in that emission so a future refactor cannot silently switch to a
/// `.into_iter().map(|(k, v)| (k, v.into())).collect()` pattern, which would fail to compile (the
/// binding-wrapper type does not implement `Into<CoreType>` for map values typed as `JsValue`).
#[test]
fn test_map_named_value_uses_serde_wasm_bindgen_not_into() {
    let backend = WasmBackend;

    let child = TypeDef {
        name: "ChildStruct".to_string(),
        rust_path: "test_lib::ChildStruct".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("label", TypeRef::String, false)],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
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
        doc: "A named child type used as map values.".to_string(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let parent = TypeDef {
        name: "ParentStruct".to_string(),
        rust_path: "test_lib::ParentStruct".to_string(),
        original_rust_path: String::new(),
        fields: vec![
            make_field(
                "children",
                TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Named("ChildStruct".to_string())),
                ),
                false,
            ),
            make_field(
                "opt_children",
                TypeRef::Optional(Box::new(TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Named("ChildStruct".to_string())),
                ))),
                true,
            ),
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
        has_serde: true,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: "A struct with Map<String, NamedStruct> fields.".to_string(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let process_fn = FunctionDef {
        name: "process_parent".to_string(),
        rust_path: "test_lib::process_parent".to_string(),
        original_rust_path: String::new(),
        params: vec![ParamDef {
            name: "parent".to_string(),
            ty: TypeRef::Named("ParentStruct".to_string()),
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
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![child, parent],
        functions: vec![process_fn],
        enums: vec![],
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
        .expect("generate_bindings should succeed for Map<String, Named> types");

    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("generate_bindings must include lib.rs");

    let content = &lib_file.content;

    assert!(
        content.contains("js_sys::JSON::parse"),
        "Map<String, Named> core→binding conversion must use js_sys::JSON::parse;\n\
         actual content around 'children':\n{}",
        extract_field_snippet(content, "children")
    );
    assert!(
        content.contains("serde_json::to_string"),
        "Map<String, Named> core→binding conversion must serialize via serde_json::to_string;\n\
         actual content around 'children':\n{}",
        extract_field_snippet(content, "children")
    );

    assert!(
        content.contains("serde_wasm_bindgen::from_value"),
        "Map<String, Named> binding→core conversion must use serde_wasm_bindgen::from_value;\n\
         actual content around 'children':\n{}",
        extract_field_snippet(content, "children")
    );

    let wasm_struct_start = content.find("pub struct WasmParentStruct").unwrap_or(0);
    let wasm_struct_end = content[wasm_struct_start..]
        .find('}')
        .map(|i| wasm_struct_start + i + 1)
        .unwrap_or(content.len());
    let struct_body = &content[wasm_struct_start..wasm_struct_end];
    assert!(
        !struct_body.contains("HashMap"),
        "WasmParentStruct must use JsValue for Map fields, not HashMap;\nstruct body:\n{struct_body}"
    );

    assert!(
        !content.contains("into_iter().collect()"),
        "Map<String, Named> conversion must not use into_iter().collect() — \
         Named values inside a Map must be converted via serde_wasm_bindgen as whole JsValue, \
         not per-element .into();\nactual content snippet:\n{}",
        extract_field_snippet(content, "children")
    );
}

#[test]
fn test_wasm_bridge_constructor_reads_js_name_property() {
    use alef::backends::wasm::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_wasm(
        "TextBackend",
        vec![make_method_wasm("process", TypeRef::String, true, false)],
    );
    let bridge_cfg = make_plugin_bridge_cfg_wasm("TextBackend");
    let api = make_api_wasm();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("Reflect::get"),
        "constructor must use Reflect::get to read JS name property"
    );
    assert!(
        code.code.contains("\"name\""),
        "constructor must read the 'name' property from JS object"
    );

    assert!(
        code.code.contains("cached_name,"),
        "constructor must use cached_name in shorthand field init (not hardcoded string)"
    );

    assert!(
        !code.code.contains("cached_name: \"wasm_bridge\".to_string(),"),
        "constructor must NOT hardcode cached_name as \"wasm_bridge\""
    );
}

#[test]
fn test_wasm_bridge_bytes_param_generates_uint8array() {
    use alef::backends::wasm::trait_bridge::gen_trait_bridge;

    let method = MethodDef {
        name: "process".to_string(),
        params: vec![ParamDef {
            name: "data".to_string(),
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
            core_wrapper: alef::core::ir::CoreWrapper::None,
        }],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: Some("Box<dyn std::error::Error + Send + Sync>".to_string()),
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
    };

    let trait_def = make_trait_def_wasm("Processor", vec![method]);
    let bridge_cfg = make_plugin_bridge_cfg_wasm("Processor");
    let api = make_api_wasm();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("Uint8Array::from"),
        "Bytes param must be converted to Uint8Array"
    );

    assert!(
        !code.code.contains("format!(\"{{:?}}\""),
        "Bytes param must NOT use Rust Debug format ({{:?}})"
    );
}

#[test]
fn test_wasm_bridge_async_method_awaits_promise() {
    use alef::backends::wasm::trait_bridge::gen_trait_bridge;

    let trait_def = make_trait_def_wasm("Processor", vec![make_async_method_wasm("run", TypeRef::String)]);
    let bridge_cfg = make_plugin_bridge_cfg_wasm("Processor");
    let api = make_api_wasm();

    let code = gen_trait_bridge(&trait_def, &bridge_cfg, "my_lib", "Error", "Error::from({msg})", &api)
        .expect("trait bridge generation should succeed");

    assert!(
        code.code.contains("JsFuture::from"),
        "async method must await Promise using JsFuture::from"
    );

    assert!(
        code.code.contains(".await"),
        "async method must have .await keyword for the Promise"
    );

    assert!(
        code.code.contains("js_sys::Promise"),
        "async method must convert result to js_sys::Promise"
    );
}

/// When a struct already exposes an explicit static `default` method in its
/// IR (e.g. one carried over from the source crate), the synthetic factory
/// must NOT be emitted — duplicate `pub fn default` would fail to compile.
#[test]
fn test_default_factory_skipped_when_explicit_default_method_present() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Options".to_string(),
            rust_path: "test_lib::Options".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("enabled", TypeRef::Primitive(PrimitiveType::Bool), false)],
            methods: vec![MethodDef {
                name: "default".to_string(),
                params: vec![],
                return_type: TypeRef::Named("Options".to_string()),
                original_return_type: None,
                is_async: false,
                is_static: true,
                error_type: None,
                doc: String::new(),
                receiver: None,
                cfg: None,
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                trait_source: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_default: true,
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
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");
    let lib_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("generate_bindings must include lib.rs");
    let content = &lib_file.content;

    assert!(
        !content.contains("<WasmOptions as ::core::default::Default>::default()"),
        "Synthetic default() factory must be skipped when an explicit default method exists;\n\
         actual content:\n{}",
        content
    );
}

/// Optional enum fields must generate `Option<String>` getters (not `Option<WasmEnum>`)
/// so JS receives the serde wire string (e.g. "stop", "tool_calls") rather than a numeric discriminant.
#[test]
fn test_optional_enum_getter_returns_option_string() {
    let backend = WasmBackend;

    let finish_reason_enum = make_enum_def("FinishReason", &["Stop", "ToolCalls", "Length"], Some("snake_case"));

    let choice_type = make_type_def(
        "StreamChoice",
        vec![make_field(
            "finish_reason",
            TypeRef::Named("FinishReason".to_string()),
            true,
        )],
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![choice_type],
        functions: vec![],
        enums: vec![finish_reason_enum],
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
        content.contains("pub fn finish_reason(&self) -> Option<String>"),
        "optional enum getter must return Option<String>;\nactual content:\n{}",
        content
    );
    assert!(
        content.contains("self.finish_reason.map(|v| v.to_api_str().to_owned())"),
        "optional enum getter must use to_api_str().to_owned();\nactual content:\n{}",
        content
    );
    assert!(
        content.contains("fn set_finish_reason(&mut self, value: Option<WasmFinishReason>)"),
        "setter must still accept Option<WasmFinishReason>;\nactual content:\n{}",
        content
    );
    assert!(
        content.contains("Self::Stop => \"stop\""),
        "enum must emit to_api_str with snake_case strings;\nactual content:\n{}",
        content
    );
    assert!(
        content.contains("Self::ToolCalls => \"tool_calls\""),
        "ToolCalls variant must map to \"tool_calls\";\nactual content:\n{}",
        content
    );
}

/// Optional Vec-of-struct fields must generate `Option<js_sys::Array>` getters so JS
/// can access prototype methods on each element (e.g. `choice.toolCalls[0].function.name`).
#[test]
fn test_optional_vec_of_struct_getter_returns_js_array() {
    let backend = WasmBackend;

    let tool_call_type = make_type_def("ToolCall", vec![make_field("id", TypeRef::String, false)]);

    let delta_type = make_type_def(
        "StreamDelta",
        vec![make_field(
            "tool_calls",
            TypeRef::Vec(Box::new(TypeRef::Named("ToolCall".to_string()))),
            true,
        )],
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![tool_call_type, delta_type],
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
    let files = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings should succeed");
    let content = &files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap().content;

    assert!(
        content.contains("pub fn tool_calls(&self) -> Option<js_sys::Array>"),
        "optional Vec-of-struct getter must return Option<js_sys::Array>;\nactual content:\n{}",
        content
    );
    assert!(
        content.contains("js_sys::Array::new()"),
        "getter body must create js_sys::Array;\nactual content:\n{}",
        content
    );
    assert!(
        content.contains("arr.push(&JsValue::from(item.clone()))"),
        "getter body must push items via JsValue::from;\nactual content:\n{}",
        content
    );
    assert!(
        content.contains("fn set_tool_calls(&mut self, value: Option<Vec<WasmToolCall>>)"),
        "setter must still accept Option<Vec<WasmToolCall>>;\nactual content:\n{}",
        content
    );
}
