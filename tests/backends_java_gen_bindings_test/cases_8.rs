use super::*;

#[test]
fn trait_bridge_sync_infallible_primitive_uses_direct_value_convention() {
    let make_method = |name: &str, params: Vec<ParamDef>, ret: TypeRef| MethodDef {
        name: name.to_string(),
        params,
        return_type: ret,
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
    };
    let text_param = ParamDef {
        name: "text".to_string(),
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
        core_wrapper: alef::core::ir::CoreWrapper::None,
    };
    let tokenizer = TypeDef {
        name: "Renderer".to_string(),
        rust_path: "test_lib::Renderer".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![
            make_method(
                "count_tokens",
                vec![text_param],
                TypeRef::Primitive(PrimitiveType::Usize),
            ),
            make_method("reset", vec![], TypeRef::Unit),
            make_method("cache_dir", vec![], TypeRef::Path),
            make_method("raw_state", vec![], TypeRef::Bytes),
        ],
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
    };
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![tokenizer],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = JavaBackend
        .generate_bindings(&api, &make_test_config_with_trait_bridge("com.example"))
        .unwrap();
    let bridge = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("RendererBridge.java"))
        .expect("RendererBridge.java")
        .content
        .as_str();

    assert!(
        bridge.contains("MethodType.methodType(long.class, MemorySegment.class, MemorySegment.class)"),
        "direct-value stub must bind (userData, text) -> long: {bridge}"
    );
    assert!(
        bridge.contains("FunctionDescriptor.of(ValueLayout.JAVA_LONG, ValueLayout.ADDRESS, ValueLayout.ADDRESS)"),
        "direct-value descriptor must be JAVA_LONG(ADDRESS, ADDRESS): {bridge}"
    );
    assert!(
        bridge.contains("private long handleCountTokens(MemorySegment userData, MemorySegment text_in)"),
        "direct-value handler must return long with no out params: {bridge}"
    );
    assert!(
        bridge.contains("host 'count_tokens' threw") && bridge.contains("return 0L;"),
        "direct-value handler must log the host exception and return the default: {bridge}"
    );
    assert!(
        bridge.contains("FunctionDescriptor.ofVoid(ValueLayout.ADDRESS)"),
        "infallible unit stub must use ofVoid with only userData: {bridge}"
    );
    assert!(
        bridge.contains("private void handleReset(MemorySegment userData)"),
        "infallible unit handler must be void with no out params: {bridge}"
    );
    assert!(
        !bridge.contains("private int handleCountTokens"),
        "count_tokens must not use the int-status JSON convention: {bridge}"
    );
    assert!(
        bridge.contains("private int handleCacheDir(MemorySegment userData, MemorySegment outResult)"),
        "infallible Path handler must carry outResult only: {bridge}"
    );
    assert!(
        !bridge.contains("handleCacheDir(MemorySegment userData, MemorySegment outResult, MemorySegment outError)"),
        "infallible Path slot has no outError on the C ABI: {bridge}"
    );
    assert!(
        bridge.contains("host 'cache_dir' threw"),
        "infallible Path catch must log instead of writeError: {bridge}"
    );
    assert!(
        bridge.contains("private int handleRawState(MemorySegment userData)"),
        "infallible Bytes handler must carry no out-pointers: {bridge}"
    );
}

/// Regression for the fallback wire-name bug: with no `#[serde(rename_all)]`/`rename`, serde emits
/// the variant name verbatim, not lowercased; an explicit `serde(rename)` must beat `rename_all`.
///
/// The Java constant identifier left of the parenthesis is SCREAMING_SNAKE (`LIST_ITEM`), Java's
/// own convention; the wire literal inside it is serde's and is what this test is really about.
/// Asserting the whole `CONSTANT("wire")` pair keeps the two visibly independent -- the casing of
/// one must never be allowed to drag the other with it, which is exactly the confusion that let
/// the generator emit a Rust-cased constant for as long as it did. ~keep
#[test]
fn plain_enum_json_name_matches_serde_wire_format() {
    let cases: &[(Option<&str>, Option<&str>, &str)] = &[
        (None, None, "LIST_ITEM(\"ListItem\")"),
        (Some("snake_case"), None, "LIST_ITEM(\"list_item\")"),
        (Some("camelCase"), None, "LIST_ITEM(\"listItem\")"),
        (Some("SCREAMING_SNAKE_CASE"), None, "LIST_ITEM(\"LIST_ITEM\")"),
        (Some("snake_case"), Some("li"), "LIST_ITEM(\"li\")"),
    ];

    for (rename_all, serde_rename, expected) in cases {
        let content = generate_plain_enum_content(*rename_all, *serde_rename);
        assert!(
            content.contains(expected),
            "rename_all={rename_all:?} serde_rename={serde_rename:?}: expected {expected:?} in generated enum, got:\n{content}"
        );
    }
}
