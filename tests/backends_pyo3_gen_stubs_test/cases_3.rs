use super::*;

/// `.pyi` stub emits UPPER_SNAKE_CASE attribute names (not PascalCase) for pyclass enum variants.
#[test]
fn test_pyi_stub_emits_upper_snake_case_enum_variants() {
    let backend = Pyo3Backend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![make_batch_status_enum_def()],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config).unwrap();
    let content = result.into_iter().next().unwrap().content;

    assert!(
        content.contains("VALIDATING: BatchStatus = ..."),
        "stub must declare VALIDATING in SHOUTY_SNAKE_CASE, got:\n{}",
        content
    );
    assert!(
        content.contains("IN_PROGRESS: BatchStatus = ..."),
        "stub must declare IN_PROGRESS in SHOUTY_SNAKE_CASE, got:\n{}",
        content
    );
    assert!(
        content.contains("COMPLETE: BatchStatus = ..."),
        "stub must declare COMPLETE in SHOUTY_SNAKE_CASE, got:\n{}",
        content
    );

    assert!(
        !content.contains("Validating: BatchStatus"),
        "stub must NOT emit PascalCase variant Validating, got:\n{}",
        content
    );
    assert!(
        !content.contains("InProgress: BatchStatus"),
        "stub must NOT emit PascalCase variant InProgress, got:\n{}",
        content
    );
}

/// `.pyi` stub must escape variant names whose snake_case form collides with a Python reserved
/// keyword. `Del` snake-cases to `del`, a statement keyword, producing unparseable stubs; the
/// escape strategy appends `_` (`del_`), matching `alef::core::keywords::python_ident`.
#[test]
fn test_pyi_stub_escapes_python_keyword_variant_names() {
    let backend = Pyo3Backend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "NodeType".to_string(),
            rust_path: "test_lib::NodeType".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Del".to_string(),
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
                },
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Ins".to_string(),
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
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Title".to_string(),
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
            doc: String::new(),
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
    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config).unwrap();
    let content = result.into_iter().next().unwrap().content;

    assert!(
        content.contains("DEL: NodeType = ..."),
        "stub must emit Del → DEL in SHOUTY_SNAKE_CASE, got:\n{}",
        content
    );
    assert!(
        !content.contains("del: NodeType = ..."),
        "stub must NOT emit lowercase `del` as an attribute name, got:\n{}",
        content
    );
    assert!(
        content.contains("INS: NodeType = ..."),
        "stub must emit Ins → INS in SHOUTY_SNAKE_CASE, got:\n{}",
        content
    );
    assert!(
        content.contains("TITLE: NodeType = ..."),
        "stub must emit Title → TITLE in SHOUTY_SNAKE_CASE, got:\n{}",
        content
    );
    assert!(
        !content.contains("title: NodeType = ..."),
        "stub must NOT emit the unescaped str method `title` as an attribute name, got:\n{}",
        content
    );
}

/// Opaque types with a `[workspace.client_constructors.TypeName]` entry must emit a `def
/// __init__(self, ...) -> None: ...` stub so type checkers accept `TypeName(params...)` call sites.
/// Without it a type checker infers a no-arg `__init__` and rejects every construction call site.
#[test]
fn test_opaque_type_with_constructor_emits_init_stub() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "test_lib::DefaultClient".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "chat".to_string(),
                params: vec![],
                return_type: TypeRef::Unit,
                original_return_type: None,
                is_async: true,
                is_static: false,
                error_type: None,
                doc: String::new(),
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
            doc: "Opaque client handle".to_string(),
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

    let cfg: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["python"]

[workspace.client_constructors.DefaultClient]
body = "{source_path}::new(api_key, base_url, bytes)"

[[workspace.client_constructors.DefaultClient.params]]
name = "api_key"
type = "&str"

[[workspace.client_constructors.DefaultClient.params]]
name = "base_url"
type = "String"

[[workspace.client_constructors.DefaultClient.params]]
name = "bytes"
type = "Vec<u8>"

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "_test_lib"

[crates.python.stubs]
output = "packages/python/src/"
"#,
    )
    .unwrap();
    let config = cfg.resolve().unwrap().remove(0);

    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok(), "stub generation must succeed");

    let content = result.unwrap().into_iter().next().unwrap().content;

    assert!(
        content.contains("bytes: builtins.bytes"),
        "opaque constructor parameters must keep shadowed builtin annotations resolvable. Got:\n{content}"
    );

    assert!(
        content.contains("async def chat(self)"),
        "instance methods must still be emitted after __init__. Got:\n{content}"
    );
}

/// An opaque type without a client_constructor entry has no `#[new]`, so its stub must refuse
/// construction: omitting `__init__` lets a type checker accept a zero-argument call (#1294).
#[test]
fn test_opaque_type_without_constructor_declares_a_never_init() {
    let backend = Pyo3Backend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "OpaqueHandle".to_string(),
            rust_path: "test_lib::OpaqueHandle".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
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

    let config = make_config_with_stubs();
    let result = backend.generate_type_stubs(&api, &config);
    assert!(result.is_ok());
    let content = result.unwrap().into_iter().next().unwrap().content;

    assert!(
        content.contains("def __init__(self, uninstantiable: Never, /) -> None: ..."),
        "opaque type without constructor must not be constructible. Got:\n{content}"
    );
}

#[test]
fn test_data_enum_typed_dict_literals_use_serde_wire_names() {
    let backend = Pyo3Backend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Action".to_string(),
            rust_path: "test_lib::Action".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "OpenURL".to_string(),
                    fields: vec![make_field("url", TypeRef::String, false)],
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
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "ReadText".to_string(),
                    fields: vec![make_field("value", TypeRef::String, false)],
                    doc: String::new(),
                    is_default: false,
                    serde_rename: Some("read-text".to_string()),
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
            serde_tag: Some("kind".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: Some("kebab-case".to_string()),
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

    let content = backend
        .generate_type_stubs(&api, &make_config_with_stubs())
        .unwrap()
        .into_iter()
        .next()
        .unwrap()
        .content;

    assert!(
        content.contains("kind: Literal[\"open-url\"]"),
        "rename_all must define TypedDict tag literals:\n{content}"
    );
    assert!(
        content.contains("kind: Literal[\"read-text\"]"),
        "serde(rename) must override rename_all:\n{content}"
    );
}

#[test]
fn test_pyi_plugin_bridge_emits_typed_protocol_and_typed_register() {
    let backend = Pyo3Backend;
    let mut config = make_config_with_stubs();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "Greeter".to_string(),
        register_fn: Some("register_greeter".to_string()),
        registry_getter: Some("test_lib::registry::get".to_string()),
        super_trait: Some("Plugin".to_string()),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        ..Default::default()
    }]);

    let greeter = TypeDef {
        name: "Greeter".to_string(),
        rust_path: "test_lib::Greeter".to_string(),
        is_trait: true,
        is_opaque: true,
        methods: vec![MethodDef {
            name: "process".to_string(),
            params: vec![ParamDef {
                name: "opts".to_string(),
                ty: TypeRef::Named("Opts".to_string()),
                is_ref: true,
                ..Default::default()
            }],
            return_type: TypeRef::Named("Doc".to_string()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            error_type: Some("Error".to_string()),
            ..Default::default()
        }],
        ..Default::default()
    };
    let opts = TypeDef {
        name: "Opts".to_string(),
        rust_path: "test_lib::Opts".to_string(),
        has_serde: true,
        fields: vec![make_field("label", TypeRef::String, false)],
        ..Default::default()
    };
    let doc = TypeDef {
        name: "Doc".to_string(),
        rust_path: "test_lib::Doc".to_string(),
        has_serde: true,
        is_return_type: true,
        fields: vec![make_field("text", TypeRef::String, false)],
        ..Default::default()
    };

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![greeter, opts, doc],
        ..Default::default()
    };

    let content = backend.generate_type_stubs(&api, &config).unwrap()[0].content.clone();

    assert!(
        content.contains("class Greeter(Protocol):"),
        "plugin bridge must emit a host-implementable Protocol:\n{content}"
    );
    assert!(
        content.contains("def process(self, opts: Opts) -> Doc: ..."),
        "Protocol method must type the struct param as `Opts` and return as `Doc`:\n{content}"
    );

    assert!(
        content.contains("def register_greeter(backend: Greeter) -> None: ..."),
        "register fn must type its backend param against the Protocol:\n{content}"
    );
}

#[test]
fn test_pyi_plugin_protocol_omits_defaulted_methods_and_documents_them() {
    let backend = Pyo3Backend;
    let mut config = make_config_with_stubs_and_docs();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "Greeter".to_string(),
        register_fn: Some("register_greeter".to_string()),
        registry_getter: Some("test_lib::registry::get".to_string()),
        super_trait: Some("Plugin".to_string()),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        ..Default::default()
    }]);

    let greeter = TypeDef {
        name: "Greeter".to_string(),
        rust_path: "test_lib::Greeter".to_string(),
        is_trait: true,
        is_opaque: true,
        methods: vec![
            MethodDef {
                name: "process".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                ..Default::default()
            },
            MethodDef {
                name: "supports_table_detection".to_string(),
                params: vec![],
                return_type: TypeRef::Primitive(PrimitiveType::Bool),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                has_default_impl: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![greeter],
        ..Default::default()
    };

    let content = backend.generate_type_stubs(&api, &config).unwrap()[0].content.clone();

    assert!(
        content.contains("class Greeter(Protocol):"),
        "plugin bridge must emit a Protocol:\n{content}"
    );
    assert!(
        content.contains("def process(self)"),
        "required method must stay in the Protocol:\n{content}"
    );
    assert!(
        !content.contains("def supports_table_detection"),
        "Rust-defaulted method must not be a required Protocol member:\n{content}"
    );
    assert!(
        content.contains("`supports_table_detection`") && content.contains("Optional methods"),
        "defaulted method must be documented as optional:\n{content}"
    );
    assert!(
        content.contains("`initialize()`"),
        "lifecycle hooks must be documented as optional:\n{content}"
    );
}

#[test]
fn test_pyi_plugin_protocol_omits_docstrings_by_default() {
    let backend = Pyo3Backend;
    let mut config = make_config_with_stubs();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "Greeter".to_string(),
        register_fn: Some("register_greeter".to_string()),
        registry_getter: Some("test_lib::registry::get".to_string()),
        super_trait: Some("Plugin".to_string()),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        ..Default::default()
    }]);

    let greeter = TypeDef {
        name: "Greeter".to_string(),
        rust_path: "test_lib::Greeter".to_string(),
        is_trait: true,
        is_opaque: true,
        methods: vec![MethodDef {
            name: "supports_table_detection".to_string(),
            params: vec![],
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            has_default_impl: true,
            ..Default::default()
        }],
        ..Default::default()
    };

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![greeter],
        ..Default::default()
    };

    let content = backend.generate_type_stubs(&api, &config).unwrap()[0].content.clone();

    assert!(
        content.contains("class Greeter(Protocol):"),
        "plugin bridge must still emit a Protocol:\n{content}"
    );
    assert!(
        !content.contains("Optional methods"),
        "no optional-methods docstring when emit_docstrings is off:\n{content}"
    );
    assert!(
        !content.contains("\"\"\""),
        "no docstring of any kind in the stub when emit_docstrings is off:\n{content}"
    );
}

#[test]
fn test_pyi_plugin_protocol_types_config_params_as_options_dataclass() {
    let backend = Pyo3Backend;
    let mut config = make_config_with_stubs();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "Greeter".to_string(),
        register_fn: Some("register_greeter".to_string()),
        registry_getter: Some("test_lib::registry::get".to_string()),
        super_trait: Some("Plugin".to_string()),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        ..Default::default()
    }]);

    let greeter = TypeDef {
        name: "Greeter".to_string(),
        rust_path: "test_lib::Greeter".to_string(),
        is_trait: true,
        is_opaque: true,
        methods: vec![MethodDef {
            name: "process".to_string(),
            params: vec![ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("GreetConfig".to_string()),
                is_ref: true,
                ..Default::default()
            }],
            return_type: TypeRef::String,
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        }],
        ..Default::default()
    };
    let greet_config = TypeDef {
        name: "GreetConfig".to_string(),
        rust_path: "test_lib::GreetConfig".to_string(),
        has_serde: true,
        has_default: true,
        fields: vec![make_field("label", TypeRef::String, false)],
        ..Default::default()
    };

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![greeter, greet_config],
        ..Default::default()
    };

    let content = backend.generate_type_stubs(&api, &config).unwrap()[0].content.clone();
    assert!(
        content.contains("def process(self, config: options.GreetConfig)"),
        "plugin Protocol must type options-dataclass config params as options.X:\n{content}"
    );
}

#[test]
fn test_pyi_plugin_protocol_widens_sequence_returns_but_not_params() {
    let backend = Pyo3Backend;
    let mut config = make_config_with_stubs();
    config.replace_trait_bridges(vec![alef::core::config::TraitBridgeConfig {
        trait_name: "Embedder".to_string(),
        register_fn: Some("register_embedder".to_string()),
        registry_getter: Some("test_lib::registry::get".to_string()),
        super_trait: Some("Plugin".to_string()),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        ..Default::default()
    }]);

    let embedder = TypeDef {
        name: "Embedder".to_string(),
        rust_path: "test_lib::Embedder".to_string(),
        is_trait: true,
        is_opaque: true,
        methods: vec![
            MethodDef {
                name: "embed".to_string(),
                params: vec![ParamDef {
                    name: "texts".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::String)),
                    ..Default::default()
                }],
                return_type: TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F32))))),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                ..Default::default()
            },
            MethodDef {
                name: "scores".to_string(),
                params: vec![],
                return_type: TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::F32))),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                ..Default::default()
            },
            MethodDef {
                name: "supported_mime_types".to_string(),
                params: vec![],
                return_type: TypeRef::Vec(Box::new(TypeRef::String)),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                ..Default::default()
            },
            MethodDef {
                name: "dimensions".to_string(),
                params: vec![],
                return_type: TypeRef::Primitive(PrimitiveType::Usize),
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![embedder],
        ..Default::default()
    };

    let content = backend.generate_type_stubs(&api, &config).unwrap()[0].content.clone();

    // The bridge extracts this value via PyO3, which accepts any `PySequence` — annotating it
    // `list[list[float]]` would reject NumPy-array backends the boundary handles fine.
    assert!(
        content.contains("def embed(self, texts: list[str]) -> Iterable[Iterable[float]]: ..."),
        "nested numeric return must widen to Iterable while the param stays list:\n{content}"
    );
    assert!(
        content.contains("def scores(self) -> Iterable[float]: ..."),
        "flat numeric return must widen to Iterable:\n{content}"
    );
    assert!(
        content.contains("from typing import") && content.contains("Iterable"),
        "widened return must pull in the Iterable import:\n{content}"
    );
    // `str` satisfies `Iterable[str]` but PyO3 rejects it, so widening would delete a real check.
    assert!(
        content.contains("def supported_mime_types(self) -> list[str]: ..."),
        "string sequence return must NOT widen:\n{content}"
    );
    // Scalars are unaffected — widening applies only to numeric sequences.
    assert!(
        content.contains("def dimensions(self) -> int: ..."),
        "non-sequence returns must keep their precise type:\n{content}"
    );
}
