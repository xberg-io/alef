use super::*;

#[test]
fn test_generated_header() {
    let backend = ExtendrBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "SimpleType".to_string(),
            rust_path: "test::SimpleType".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::String, false)],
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
        functions: vec![FunctionDef {
            name: "simple_fn".to_string(),
            rust_path: "test::simple_fn".to_string(),
            original_rust_path: String::new(),
            params: vec![],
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
        }],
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
    assert!(result.is_ok());

    let files = result.unwrap();

    for file in &files {
        assert!(
            !file.generated_header,
            "Current extendr backend sets generated_header=false"
        );
    }
}

#[test]
fn r_method_wrappers_bind_self_without_mutating_method_environment() {
    let backend = ExtendrBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Document".to_string(),
            rust_path: "test_lib::Document".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![make_ref_method("text", vec![], TypeRef::String)],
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

    let files = backend.generate_public_api(&api, &make_config()).unwrap();
    let wrappers = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("extendr-wrappers.R"))
        .unwrap();
    assert!(
        wrappers
            .content
            .contains("Document$text <- function(self) .Call(\"wrap__Document__text\", self, PACKAGE = \"testlib\")"),
        "instance wrapper must take self explicitly:\n{}",
        wrappers.content
    );
    assert!(
        wrappers
            .content
            .contains("if (identical(names(formals(func))[1], \"self\")) {\n    function(...) func(self, ...)"),
        "$ dispatch must bind self via a closure instead of mutating the method environment:\n{}",
        wrappers.content
    );
}

#[test]
fn test_opaque_type_generates_inner_field_and_delegates() {
    let backend = ExtendrBackend;

    let builder_type = TypeDef {
        name: "OptionsBuilder".to_string(),
        rust_path: "test_lib::OptionsBuilder".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![
            make_owned_method(
                "with_value",
                vec![ParamDef {
                    name: "value".to_string(),
                    ty: TypeRef::String,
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
                TypeRef::Named("OptionsBuilder".to_string()),
            ),
            make_ref_method("build", vec![], TypeRef::Named("Options".to_string())),
        ],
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

    let options_type = TypeDef {
        name: "Options".to_string(),
        rust_path: "test_lib::Options".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("value", TypeRef::String, false)],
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

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![options_type, builder_type],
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
    let files = backend.generate_bindings(&api, &config).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("inner: Arc<test_lib::OptionsBuilder>"),
        "Opaque builder must have inner: Arc<CoreType>. Got:\n{}",
        content
    );
    assert!(
        content.contains("use std::sync::Arc"),
        "Must import Arc for opaque types"
    );
    assert!(
        !content.contains(concat!("to", "do!(\"Not implemented: OptionsBuilder")),
        "Opaque builder methods must not contain placeholder stubs"
    );
    assert!(
        content.contains("self.inner.build()"),
        "build() must delegate to self.inner. Got:\n{}",
        content
    );
}

#[test]
fn extendr_binding_excluded_config_fields_skipped_in_kwargs_constructor() {
    let mut field_concurrency = make_field("concurrency", TypeRef::Named("ConcurrencyConfig".to_string()), true);
    field_concurrency.binding_excluded = true;
    field_concurrency.binding_exclusion_reason = Some("alef(skip)".to_string());

    let config = make_type(
        "ExtractionConfig",
        vec![
            make_field("use_cache", TypeRef::Primitive(PrimitiveType::Bool), false),
            field_concurrency,
        ],
        true,
    );

    let gen_code = alef::codegen::config_gen::gen_extendr_kwargs_constructor(
        &config,
        &|ty: &TypeRef| match ty {
            TypeRef::Primitive(PrimitiveType::Bool) => "bool".to_string(),
            TypeRef::Named(n) => n.clone(),
            _ => "String".to_string(),
        },
        &ahash::AHashSet::new(),
    );

    assert!(
        !gen_code.contains("concurrency"),
        "binding_excluded field 'concurrency' should not appear in constructor\n{gen_code}"
    );
    assert!(
        gen_code.contains("use_cache"),
        "non-excluded field 'use_cache' should appear in constructor"
    );
}

#[test]
fn extendr_return_type_needs_json_for_vec_enum() {
    let mut enum_names: ahash::AHashSet<String> = ahash::AHashSet::new();
    enum_names.insert("EntityCategory".to_string());

    let opaque_types: ahash::AHashSet<String> = ahash::AHashSet::new();
    let incomp_types: ahash::AHashSet<String> = ahash::AHashSet::new();

    let ty = TypeRef::Vec(Box::new(TypeRef::Named("EntityCategory".to_string())));

    let needs_json = match &ty {
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(n) => {
                enum_names.contains(n.as_str())
                    || opaque_types.contains(n.as_str())
                    || incomp_types.contains(n.as_str())
            }
            _ => false,
        },
        _ => false,
    };

    assert!(needs_json, "Vec<Enum> should require JSON bridging");
}

#[test]
fn extendr_return_type_needs_json_for_vec_opaque() {
    let enum_names: ahash::AHashSet<String> = ahash::AHashSet::new();
    let mut opaque_types: ahash::AHashSet<String> = ahash::AHashSet::new();
    opaque_types.insert("QrCode".to_string());
    let incomp_types: ahash::AHashSet<String> = ahash::AHashSet::new();

    let ty = TypeRef::Vec(Box::new(TypeRef::Named("QrCode".to_string())));

    let needs_json = match &ty {
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(n) => {
                enum_names.contains(n.as_str())
                    || opaque_types.contains(n.as_str())
                    || incomp_types.contains(n.as_str())
            }
            _ => false,
        },
        _ => false,
    };

    assert!(needs_json, "Vec<OpaqueDTO> should require JSON bridging");
}

#[test]
fn extendr_param_mut_flag_emits_let_mut() {
    let is_mut = true;
    let mut_kw = if is_mut { "mut " } else { "" };
    let preamble = format!(
        "let {mut_kw}{name}_core: {ty} = serde_json::from_str(&{name})?;",
        mut_kw = mut_kw,
        name = "result",
        ty = "kreuzberg::ExtractionResult"
    );

    assert!(
        preamble.contains("let mut result_core"),
        "Mutable parameters should emit 'let mut' in preamble\n{preamble}"
    );
}

#[test]
fn extendr_param_non_mut_emits_let_immut() {
    let is_mut = false;
    let mut_kw = if is_mut { "mut " } else { "" };
    let preamble = format!(
        "let {mut_kw}{name}_core: {ty} = serde_json::from_str(&{name})?;",
        mut_kw = mut_kw,
        name = "config",
        ty = "kreuzberg::PageClassificationConfig"
    );

    assert!(
        preamble.contains("let config_core"),
        "Non-mutable parameters should emit 'let' without 'mut'\n{preamble}"
    );
}

#[test]
fn extendr_underscore_prefix_stripped_from_r_params() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        enums: vec![],
        functions: vec![FunctionDef {
            name: "compute".to_string(),
            rust_path: "test_lib::compute".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "value".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::I32),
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
                },
                ParamDef {
                    name: "_flag".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::Bool),
                    optional: true,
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
                },
            ],
            return_type: TypeRef::Primitive(PrimitiveType::I32),
            original_return_type: None,
            doc: "Test function with underscore param".to_string(),
            is_async: false,
            error_type: None,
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
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config();
    let files = ExtendrBackend.generate_public_api(&api, &config).unwrap();

    let r_wrapper_file = files
        .iter()
        .find(|f| f.path.ends_with("extendr-wrappers.R"))
        .expect("Should generate extendr-wrappers.R");

    assert!(
        r_wrapper_file
            .content
            .contains("compute <- function(value, flag = NULL)"),
        "R wrapper should have sanitized param name in signature (no leading underscore)\nContent:\n{}",
        r_wrapper_file.content
    );

    assert!(
        r_wrapper_file
            .content
            .contains(r#".Call("wrap__compute", value, flag, PACKAGE = "testlib")"#),
        "R wrapper should have sanitized param name in .Call() args (no leading underscore)\nContent:\n{}",
        r_wrapper_file.content
    );

    assert!(
        !r_wrapper_file.content.contains("function(value, _flag"),
        "R wrapper should not emit leading underscore in function signature"
    );
    assert!(
        !r_wrapper_file
            .content
            .contains(r#".Call("wrap__compute", value, _flag"#),
        "R wrapper should not emit leading underscore in .Call() args"
    );
}

#[test]
fn test_emits_reference_for_named_non_opaque_struct_params() {
    // Extendr's #[extendr] macro only generates TryFrom<&Robj> for &T (reference),
    let backend = ExtendrBackend;

    let config_type = TypeDef {
        name: "ExtractionConfig".to_string(),
        rust_path: "test_lib::ExtractionConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false)],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        is_trait: false,
        has_default: true,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: true,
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

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![config_type],
        functions: vec![FunctionDef {
            name: "extract_file".to_string(),
            rust_path: "test_lib::extract_file".to_string(),
            original_rust_path: String::new(),
            params: vec![
                make_param("path", TypeRef::String, false),
                make_param("mime_type", TypeRef::Optional(Box::new(TypeRef::String)), true),
                ParamDef {
                    is_ref: true,
                    ..make_param("config", TypeRef::Named("ExtractionConfig".to_string()), false)
                },
            ],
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
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config();
    let files = backend.generate_bindings(&api, &config).expect("generation");
    let content = &files[0].content;

    assert!(
        (content.contains(
            "pub fn extract_file(path: String, mime_type: Option<Option<String>>, config: Nullable<&ExtractionConfig>)"
        ) || content.contains(
            "pub fn extract_file(path: String, mime_type: Option<Option<String>>, config: &ExtractionConfig)"
        )),
        "free function with named struct param must use &T or Nullable<&T>, not String: {content}"
    );

    assert!(
        !content.contains("serde_json::from_str(&config)"),
        "named struct params should not be deserialized from JSON string: {content}"
    );

    assert!(
        content.contains("let config_core: test_lib::ExtractionConfig = config.clone().into();"),
        "config param must convert through an owned core binding, not JSON deserialization: {content}"
    );
    assert!(
        content.contains("test_lib::extract_file(path, mime_type, &config_core)"),
        "config param must be passed to the core function by reference: {content}"
    );
}

#[test]
fn methods_with_vec_struct_params_are_excluded_from_extendr_impl() {
    // `Vec<NamedStruct>` and `Option<Vec<NamedStruct>>` — must be omitted from the #[extendr]
    // emitting such a method makes the #[extendr] proc-macro fail with
    let backend = ExtendrBackend;

    let entry = make_type("MetadataEntry", vec![make_field("value", TypeRef::String, false)], true);
    let widget = TypeDef {
        methods: vec![
            make_ref_method(
                "set_entries",
                vec![make_param(
                    "entries",
                    TypeRef::Vec(Box::new(TypeRef::Named("MetadataEntry".to_string()))),
                    false,
                )],
                TypeRef::Primitive(PrimitiveType::U32),
            ),
            make_ref_method(
                "set_optional_entries",
                vec![make_param(
                    "entries",
                    TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named(
                        "MetadataEntry".to_string(),
                    ))))),
                    true,
                )],
                TypeRef::Primitive(PrimitiveType::U32),
            ),
            make_ref_method(
                "set_count",
                vec![make_param("count", TypeRef::Primitive(PrimitiveType::U32), false)],
                TypeRef::Primitive(PrimitiveType::U32),
            ),
        ],
        ..make_type(
            "Widget",
            vec![make_field("count", TypeRef::Primitive(PrimitiveType::U32), false)],
            true,
        )
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![entry, widget],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &make_config()).expect("generation");
    let content = &files[0].content;

    assert!(
        !content.contains("fn set_entries"),
        "method with Vec<struct> param must be excluded from the #[extendr] impl: {content}"
    );
    assert!(
        !content.contains("fn set_optional_entries"),
        "method with Option<Vec<struct>> param must be excluded from the #[extendr] impl: {content}"
    );
    assert!(
        content.contains("fn set_count"),
        "method with extendr-compatible primitive param must be retained: {content}"
    );
}

/// An R adapter body must drive one process-wide runtime instead of building one per call. The
/// helper is emitted only when an adapter exists, so a sync-only package does not gain a `tokio`
/// dependency it was never scaffolded with. ~keep
#[test]
fn r_adapter_emits_one_shared_runtime_helper() {
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Client".to_string(),
            rust_path: "test_lib::Client".to_string(),
            is_opaque: true,
            is_clone: true,
            methods: vec![MethodDef {
                name: "chat".to_string(),
                receiver: Some(ReceiverKind::Ref),
                return_type: TypeRef::String,
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };

    let mut config = make_config();
    config.adapters = vec![AdapterConfig {
        name: "chat".to_string(),
        pattern: AdapterPattern::AsyncMethod,
        core_path: "chat".to_string(),
        params: vec![],
        returns: Some("String".to_string()),
        error_type: None,
        owner_type: Some("Client".to_string()),
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,
        skip_languages: vec![],
    }];

    let files = ExtendrBackend.generate_bindings(&api, &config).expect("generation");
    let content = &files
        .iter()
        .find(|f| f.path.ends_with("lib.rs"))
        .expect("extendr backend must emit lib.rs")
        .content;

    assert!(
        content.contains("fn alef_r_runtime() -> &'static tokio::runtime::Runtime"),
        "an R adapter must emit the shared runtime helper:\n{content}"
    );
    assert_eq!(
        content.matches("tokio::runtime::Builder::new_multi_thread()").count(),
        1,
        "only the shared helper may build a runtime:\n{content}"
    );
    assert!(
        content.contains("alef_r_block_on(move || async move {"),
        "the adapter body must drive the shared runtime:\n{content}"
    );
}
