use super::*;

/// Two streaming adapters sharing the same `owner_type`, whose owner is already
/// declared in its own type block, must not re-declare it in the streaming block.
/// The owner is referenced bare (deduped across both adapters), leaving exactly
/// one `type DefaultClient;` declaration module-wide.
#[test]
fn streaming_adapters_with_shared_owner_emit_single_owner_decl() {
    use alef::core::ir::ReceiverKind;

    let config = {
        let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo_lib"
sources = ["src/lib.rs"]

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "demo_lib::chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "ChatCompletionRequest"

[[crates.adapters]]
name = "completion_stream"
pattern = "streaming"
core_path = "demo_lib::completion_stream"
owner_type = "DefaultClient"
item_type = "CompletionChunk"
error_type = "DemoError"

[[crates.adapters.params]]
name = "req"
type = "CompletionRequest"
"#;
        let cfg: alef::core::config::new_config::NewAlefConfig = toml::from_str(toml).expect("test config must parse");
        cfg.resolve().expect("test config must resolve").remove(0)
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo_lib".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "demo_lib::DefaultClient".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "chat".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: Some("DemoError".to_string()),
                doc: String::new(),
                sanitized: false,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                trait_source: None,
                has_default_impl: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            is_opaque: true,
            is_clone: false,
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

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    let total_decls = lib.content.matches("type DefaultClient;").count();
    assert_eq!(
        total_decls, 1,
        "expected 1 `type DefaultClient;` decl (own block; streaming refs bare); got {}; lib.rs:\n{}",
        total_decls, lib.content
    );

    assert!(
        lib.content.contains("type DefaultClientChatStreamStreamHandle;"),
        "streaming extern must declare ChatStream handle; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("type DefaultClientCompletionStreamStreamHandle;"),
        "streaming extern must declare CompletionStream handle; got:\n{}",
        lib.content
    );
}

/// When no adapters are configured (or none with pattern = streaming), no
/// extra extern blocks or shims must be emitted.
/// Methods with `ReceiverKind::RefMut` on an opaque type must emit `client: &mut TypeName`
/// in both the `extern "Rust"` block declaration and the Rust free-function shim,
/// so that `client.0.method()` can borrow the inner value mutably.
#[test]
fn opaque_type_refmut_method_emits_mut_receiver_in_extern_and_shim() {
    let set_language_method = MethodDef {
        name: "set_language".to_string(),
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
            core_wrapper: alef::core::ir::CoreWrapper::None,
        }],
        return_type: TypeRef::Unit,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: Some("Error".to_string()),
        doc: String::new(),
        receiver: Some(ReceiverKind::RefMut),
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

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![TypeDef {
            name: "Parser".to_string(),
            rust_path: "demo::Parser".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![set_language_method],
            is_opaque: true,
            is_clone: false,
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("client: &mut Parser"),
        "extern block and shim must use &mut Parser for RefMut method; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("pub fn parser_set_language(client: &mut Parser"),
        "shim must declare `client: &mut Parser` for RefMut receiver; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("pub fn parser_set_language(client: &Parser"),
        "shim must not use immutable &Parser for a RefMut receiver; got:\n{}",
        lib.content
    );
}

#[test]
fn no_streaming_adapters_emits_no_extra_blocks() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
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

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        !lib.content.contains("chat_stream"),
        "lib.rs must not contain streaming symbols when no adapters configured; got:\n{}",
        lib.content
    );
}

/// `Option<Named(T)>` return types on opaque-type methods must NOT be wrapped with
/// `serde_json::to_string` — they should pass through as `Option<T>` using `.map(T)`.
/// This is the Class A fix: capsule_types / handle-returned-type passthrough.
#[test]
fn option_named_return_on_method_uses_map_not_serde_json() {
    let parent_method = make_simple_method(
        "parent",
        vec![],
        TypeRef::Optional(Box::new(TypeRef::Named("Node".to_string()))),
    );
    let child_method = make_simple_method(
        "child",
        vec![ParamDef {
            name: "index".to_string(),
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
        TypeRef::Optional(Box::new(TypeRef::Named("Node".to_string()))),
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Node", vec![parent_method, child_method])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains(".map(Node)"),
        "Option<Named> return must use .map(T) not serde_json; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("serde_json::to_string(&(client.0.parent()))"),
        "parent() must not serialize Option<Node> via serde_json; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("serde_json::to_string(&(client.0.child("),
        "child() must not serialize Option<Node> via serde_json; got:\n{}",
        lib.content
    );
    assert!(
        lib.content.contains("fn node_parent(client: &Node) -> Option<Node>"),
        "extern block must declare node_parent -> Option<Node>, not String; got:\n{}",
        lib.content
    );
}

/// Method with a `Bytes` param where `is_ref = true` must pass `&name` (not `name`)
/// so the core method receives `&[u8]` instead of `Vec<u8>`. This is Class B bug 1.
#[test]
fn bytes_ref_param_on_method_passes_borrowed_slice() {
    let parse_bytes_method = {
        let mut m = make_simple_method(
            "parse_bytes",
            vec![ParamDef {
                name: "source".to_string(),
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
            TypeRef::Optional(Box::new(TypeRef::Named("Tree".to_string()))),
        );
        m.receiver = Some(ReceiverKind::RefMut);
        m
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_opaque_type("Tree", vec![]),
            make_opaque_type("Parser", vec![parse_bytes_method]),
        ],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("client.0.parse_bytes(&source)"),
        "Bytes+is_ref param must pass &source; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("client.0.parse_bytes(source)"),
        "Bytes+is_ref param must NOT pass owned source; got:\n{}",
        lib.content
    );
}

/// Method with a `Path` param (not is_ref) must call `PathBuf::from(name)` not `&name`. This is Class B bug 2.
#[test]
fn path_param_on_method_converts_to_pathbuf() {
    let add_dir_method = make_simple_method(
        "add_extra_libs_dir",
        vec![ParamDef {
            name: "dir".to_string(),
            ty: TypeRef::Path,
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
        TypeRef::Unit,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Registry", vec![add_dir_method])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("::std::path::PathBuf::from(dir)"),
        "Path param must convert via PathBuf::from; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("add_extra_libs_dir(&dir)"),
        "Path param must NOT pass &dir (that yields &String not PathBuf); got:\n{}",
        lib.content
    );
}

/// Method with a `Path` param where `is_ref = true` must pass `&Path`, not owned `PathBuf`.
#[test]
fn path_ref_param_on_method_converts_to_path_ref() {
    let mut dir_param = make_param("dir", TypeRef::Path);
    dir_param.is_ref = true;
    let extend_method = make_simple_method("extend_from_dir", vec![dir_param], TypeRef::Unit);

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Registry", vec![extend_method])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("client.0.extend_from_dir(::std::path::Path::new(&dir))"),
        "Path ref param must convert via Path::new(&dir); got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("extend_from_dir(::std::path::PathBuf::from(dir))"),
        "Path ref param must not pass owned PathBuf; got:\n{}",
        lib.content
    );
}

/// Method return shims must wrap first-class DTO returns, including references and vectors.
#[test]
fn named_method_returns_wrap_optional_refs_and_vectors() {
    let mut get_method = make_simple_method(
        "get",
        vec![make_param("id", TypeRef::String)],
        TypeRef::Optional(Box::new(TypeRef::Named("Preset".to_string()))),
    );
    get_method.returns_ref = true;
    let summaries_method = make_simple_method(
        "summaries",
        vec![],
        TypeRef::Vec(Box::new(TypeRef::Named("PresetSummary".to_string()))),
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type("Preset", vec![make_field("id", TypeRef::String)]),
            make_type("PresetSummary", vec![make_field("id", TypeRef::String)]),
            make_opaque_type("Registry", vec![get_method, summaries_method]),
        ],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        // `id` is an owned `String` param (`make_param` sets `is_ref: false`), so the call must
        // NOT borrow it. This assertion previously demanded `&id`, encoding the unconditional
        // borrow that `TypeRef::String => format!("&{name}")` used to emit for every string
        // param regardless of `is_ref` -- an E0308 against any method taking an owned String. ~keep
        lib.content.contains("(client.0.get(id)).map(|v| Preset(v.clone()))"),
        "Optional ref DTO return must clone and wrap; got:\n{}",
        lib.content
    );
    assert!(
        lib.content
            .contains("(client.0.summaries()).into_iter().map(PresetSummary).collect()"),
        "Vec DTO return must wrap each element; got:\n{}",
        lib.content
    );
}

/// Method with a `Named` param where `is_ref = true` must pass `&name.0` not `name.0`.
/// This is Class B bug 3.
#[test]
fn named_ref_param_on_method_passes_borrow_of_inner() {
    let process_method = {
        let mut m = make_simple_method(
            "process",
            vec![
                ParamDef {
                    name: "source".to_string(),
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
                },
                ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("ProcessConfig".to_string()),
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
                },
            ],
            TypeRef::Named("ProcessResult".to_string()),
        );
        m.error_type = Some("Error".to_string());
        m
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type("ProcessConfig", vec![]),
            make_type("ProcessResult", vec![]),
            make_opaque_type("Registry", vec![process_method]),
        ],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("&config.0"),
        "Named+is_ref param must pass &config.0; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains(".process(&source, config.0)"),
        "Named+is_ref param must NOT pass owned config.0; got:\n{}",
        lib.content
    );
}

/// Method with a `Vec<String>` param where `is_ref = true` must emit
/// `&name.iter().map(|s| s.as_str()).collect::<Vec<_>>()` so the core
/// method receives `&[&str]` instead of `Vec<String>`.
/// This is Class B bug 4.
#[test]
fn vec_string_ref_param_on_method_converts_to_str_slice() {
    let ensure_languages_method = make_simple_method(
        "ensure_languages",
        vec![ParamDef {
            name: "names".to_string(),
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
            vec_inner_is_ref: true,
            map_is_btree: false,
            core_wrapper: alef::core::ir::CoreWrapper::None,
        }],
        TypeRef::Unit,
    );

    let mut m = ensure_languages_method;
    m.error_type = Some("Error".to_string());

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("Downloader", vec![m])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = gen_rust_crate::emit(&api, &make_config()).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("&names.iter().map(|s| s.as_str()).collect::<Vec<_>>()"),
        "Vec<String>+is_ref param must convert to &[&str]; got:\n{}",
        lib.content
    );
    assert!(
        !lib.content.contains("ensure_languages(names)"),
        "Vec<String>+is_ref must NOT pass owned names directly; got:\n{}",
        lib.content
    );
}

/// Test 1: Two features should stay on a single line.
#[test]
fn cargo_toml_two_features_stay_single_line() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
        version: "0.1.0".into(),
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
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.swift]
features = ["serde", "config"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo.content.contains("features = [\"config\", \"serde\"]"),
        "Two features should stay on single line; got:\n{}",
        cargo.content
    );
    assert!(
        !cargo.content.contains("features = [\n    \"config\","),
        "Two features should not be multi-line; got:\n{}",
        cargo.content
    );
}

/// Test 2: Three features should switch to multi-line format.
#[test]
fn cargo_toml_three_features_use_multi_line() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
        version: "0.1.0".into(),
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
    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.swift]
features = ["serde", "config", "download"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let files = gen_rust_crate::emit(&api, &config).unwrap();
    let cargo = files.iter().find(|f| f.path.ends_with("Cargo.toml")).unwrap();

    assert!(
        cargo
            .content
            .contains("features = [\n    \"config\",\n    \"download\",\n    \"serde\",\n]"),
        "Three features should be multi-line; got:\n{}",
        cargo.content
    );
    assert!(
        !cargo
            .content
            .contains("features = [\"config\", \"download\", \"serde\"]"),
        "Three features should not be single-line; got:\n{}",
        cargo.content
    );
    let parsed: toml::Value = toml::from_str(&cargo.content).expect("Generated Cargo.toml must be valid TOML");
    assert!(
        parsed.get("dependencies").is_some(),
        "Generated Cargo.toml must have [dependencies]; got:\n{}",
        cargo.content
    );
}
