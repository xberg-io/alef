use super::*;

#[test]
fn test_type_with_methods_and_fields() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Store".to_string(),
            rust_path: "test_lib::Store".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("name", TypeRef::String, false),
                make_field("count", TypeRef::Primitive(PrimitiveType::U32), false),
            ],
            methods: vec![
                MethodDef {
                    name: "get_name".to_string(),
                    params: vec![],
                    return_type: TypeRef::String,
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: None,
                    doc: "Get store name".to_string(),
                    receiver: Some(ReceiverKind::Ref),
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
                },
                MethodDef {
                    name: "increment".to_string(),
                    params: vec![ParamDef {
                        name: "amount".to_string(),
                        ty: TypeRef::Primitive(PrimitiveType::U32),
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
                    return_type: TypeRef::Primitive(PrimitiveType::U32),
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: None,
                    doc: "Increment counter".to_string(),
                    receiver: Some(ReceiverKind::RefMut),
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
                },
            ],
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
            doc: "A data store".to_string(),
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

    let config = make_config_with_stubs_and_docs();
    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(content.contains("class Store"), "Should contain Store class");

    assert!(content.contains("# A data store"), "Should include class documentation");

    assert!(
        content.contains("attr_reader name: String"),
        "Should have attr_reader for name"
    );
    assert!(
        content.contains("attr_reader count: Integer"),
        "Should have attr_reader for count"
    );

    assert!(
        content.contains("def initialize: (name: String, count: Integer) -> void"),
        "Should have initialize with typed parameters"
    );

    assert!(
        content.contains("def get_name: () -> String"),
        "Should have get_name instance method"
    );
    assert!(
        content.contains("def increment: (Integer amount) -> Integer"),
        "Should have increment instance method"
    );
}

#[test]
fn test_multiline_doc_comment_is_valid_rbs() {
    let backend = MagnusBackend;

    let multiline_doc = "First line of the doc.\n\nSecond paragraph here.\nThird line.".to_string();

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Client".to_string(),
            rust_path: "test_lib::Client".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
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
            doc: multiline_doc,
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Mode".to_string(),
            rust_path: "test_lib::Mode".to_string(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Fast".to_string(),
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
            }],
            methods: vec![],
            doc: "Multi-line enum doc.\nSecond line.".to_string(),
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

    let config = make_config_with_stubs_and_docs();
    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok(), "Stub generation should succeed");

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    let bare_prose_fragments = ["Second paragraph here.", "Third line.", "Second line."];
    for fragment in bare_prose_fragments {
        for line in content.lines() {
            let trimmed = line.trim();
            assert!(trimmed != fragment, "Bare prose leaked into RBS output: {line:?}");
        }
    }

    assert!(
        content.contains("    # First line of the doc."),
        "First doc line should be prefixed"
    );
    assert!(
        content.contains("    # Second paragraph here."),
        "Second doc line should be prefixed"
    );
    assert!(
        content.contains("    # Third line."),
        "Third doc line should be prefixed"
    );
    assert!(
        content.contains("    # Multi-line enum doc."),
        "Enum first doc line should be prefixed"
    );
    assert!(
        content.contains("    # Second line."),
        "Enum second doc line should be prefixed"
    );
}

#[test]
fn test_module_naming_from_crate_name() {
    let backend = MagnusBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my_awesome_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "my_awesome_lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "my_awesome_lib"

[crates.ruby.stubs]
output = "packages/ruby/sig/"
"#,
    );

    let result = backend.generate_type_stubs(&api, &config);

    assert!(result.is_ok());

    let files = result.unwrap();
    let rbs_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("types.rbs"))
        .unwrap();
    let content = &rbs_file.content;

    assert!(
        content.contains("module MyAwesomeLib"),
        "snake_case crate name should produce PascalCase module"
    );
}

#[test]
fn test_rbs_uses_original_public_name_for_suffixed_async_helper() {
    let backend = MagnusBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "extract_async".to_string(),
            rust_path: "test_lib::extract_async".to_string(),
            original_rust_path: "test_lib::extract".to_string(),
            params: vec![ParamDef {
                name: "input".to_string(),
                ty: TypeRef::String,
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            is_async: true,
            ..FunctionDef::default()
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let content = backend.generate_type_stubs(&api, &make_config_with_stubs()).unwrap()[0]
        .content
        .clone();

    assert!(
        content.contains("def self.extract: (String input) -> String"),
        "RBS must expose the original public function name:\n{content}"
    );
    assert!(
        !content.contains("def self.extract_async:"),
        "RBS must not expose the generated helper name:\n{content}"
    );
}

/// Regression: `[crates.ruby].exclude_functions` must hide a function from `sig/types.rbs`,
/// not just from `lib.rs`.
///
/// `generate_bindings` and the module-init emitter both drop excluded functions, but
/// `generate_type_stubs` read `api.functions` unfiltered — so an excluded function was
/// absent from the built extension yet still declared in the RBS stub, leaving Steep
/// type-checking callers against a method that does not exist at runtime. xberg hit this
/// with `embed_sparse_async`, which was correctly absent from every `.rb` file and present
/// in `sig/types.rbs`.
#[test]
fn excluded_functions_are_absent_from_the_rbs_stub() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ruby"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.ruby]
gem_name = "test_lib"
exclude_functions = ["embed_sparse_async"]

[crates.ruby.stubs]
output = "packages/ruby/sig/"
"#,
    );

    let make_fn = |name: &str| FunctionDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        return_type: TypeRef::String,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "test-lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![make_fn("embed_sparse_async"), make_fn("other_func")],
        ..Default::default()
    };

    let files = MagnusBackend.generate_type_stubs(&api, &config).unwrap();
    let stub = files
        .iter()
        .find(|file| file.path.ends_with("types.rbs"))
        .expect("types.rbs must be emitted");

    assert!(
        !stub.content.contains("embed_sparse_async"),
        "an excluded function must not be declared in the RBS stub:\n{}",
        stub.content
    );
    assert!(
        stub.content.contains("other_func"),
        "a function not excluded must still be declared in the RBS stub:\n{}",
        stub.content
    );
}
