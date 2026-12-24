use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, DefaultValue, EnumDef, EnumVariant, FieldDef, PrimitiveType, TypeDef, TypeRef,
};

/// Build a minimal ResolvedCrateConfig for elixir tests.
fn make_config(app_name: &str) -> ResolvedCrateConfig {
    let crate_name = app_name.replace('_', "-");
    let toml = format!(
        r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "{crate_name}"
sources = ["src/lib.rs"]

[crates.elixir]
app_name = "{app_name}"
"#
    );
    let cfg: NewAlefConfig = toml::from_str(&toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

/// Build a minimal FieldDef.
fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: CoreWrapper::None,
        vec_inner_core_wrapper: CoreWrapper::None,
        newtype_wrapper: None,
        is_set: false,
        serde_rename: None,
        serde_flatten: false,
        serde_with: None,
        serde_skip_serializing_if: false,
        serde_skip: false,
        sensitive: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        ..Default::default()
    }
}

#[test]
fn test_struct_module_emits_type_t_typespec_with_correct_field_types() {
    let struct_def = TypeDef {
        name: "CodeChunk".to_string(),
        rust_path: "my_crate::CodeChunk".to_string(),
        original_rust_path: String::new(),
        fields: vec![
            make_field("content", TypeRef::String, true),
            make_field("start_byte", TypeRef::Primitive(PrimitiveType::U64), false),
            make_field("end_byte", TypeRef::Primitive(PrimitiveType::U64), false),
            make_field("is_valid", TypeRef::Primitive(PrimitiveType::Bool), false),
            make_field(
                "metadata",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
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
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: "A code chunk".to_string(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let config = make_config("test_app");
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-app".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![],
        types: vec![struct_def.clone()],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");

    let struct_module = generated
        .iter()
        .find(|f| {
            let path_str = f.path.to_string_lossy();
            path_str.contains("code_chunk") && path_str.ends_with(".ex")
        })
        .expect("should generate CodeChunk module");

    let content = &struct_module.content;

    assert!(
        content.contains("@type t ::"),
        "struct module must emit @type t typespec; got:\n{content}"
    );

    assert!(
        content.contains("defstruct"),
        "struct module must still have defstruct; got:\n{content}"
    );

    let type_pos = content.find("@type t ::").expect("@type t must be present");
    let defstruct_pos = content.find("defstruct").expect("defstruct must be present");
    assert!(type_pos < defstruct_pos, "@type t must appear before defstruct");

    assert!(
        content.contains("content: String.t() | nil"),
        "optional String field should be `String.t() | nil`; got:\n{content}"
    );
    assert!(
        content.contains("start_byte: non_neg_integer()"),
        "u64 field should be `non_neg_integer()`; got:\n{content}"
    );
    assert!(
        content.contains("is_valid: boolean()"),
        "bool field should be `boolean()`; got:\n{content}"
    );
    assert!(
        content.contains("metadata: map() | nil"),
        "optional map field should be `map() | nil`; got:\n{content}"
    );

    assert!(
        content.contains("%__MODULE__{"),
        "typespec must use %__MODULE__{{ ... }}; got:\n{content}"
    );
}

#[test]
fn test_struct_module_defstruct_defaults_align_with_typespec() {
    let struct_def = TypeDef {
        name: "DefaultAlignmentTest".to_string(),
        rust_path: "my_crate::DefaultAlignmentTest".to_string(),
        original_rust_path: String::new(),
        fields: vec![
            make_field("nullable_string", TypeRef::String, true),
            make_field("required_string", TypeRef::String, false),
            make_field("nullable_number", TypeRef::Primitive(PrimitiveType::U32), true),
            make_field("required_number", TypeRef::Primitive(PrimitiveType::U32), false),
            make_field("nullable_bool", TypeRef::Primitive(PrimitiveType::Bool), true),
            make_field("required_bool", TypeRef::Primitive(PrimitiveType::Bool), false),
            make_field("nullable_list", TypeRef::Vec(Box::new(TypeRef::String)), true),
            make_field("required_list", TypeRef::Vec(Box::new(TypeRef::String)), false),
            make_field(
                "nullable_map",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                true,
            ),
            make_field(
                "required_map",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                false,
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
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        doc: "Test struct for default alignment".to_string(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let config = make_config("test_app");
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-app".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![],
        types: vec![struct_def.clone()],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");

    let struct_module = generated
        .iter()
        .find(|f| {
            let path_str = f.path.to_string_lossy();
            path_str.contains("default_alignment_test") && path_str.ends_with(".ex")
        })
        .expect("should generate DefaultAlignmentTest module");

    let content = &struct_module.content;

    assert!(
        content.contains("nullable_string: nil"),
        "nullable string field should default to nil; got:\n{content}"
    );
    assert!(
        content.contains("nullable_number: nil"),
        "nullable number field should default to nil; got:\n{content}"
    );
    assert!(
        content.contains("nullable_bool: nil"),
        "nullable bool field should default to nil; got:\n{content}"
    );
    assert!(
        content.contains("nullable_list: nil"),
        "nullable list field should default to nil; got:\n{content}"
    );
    assert!(
        content.contains("nullable_map: nil"),
        "nullable map field should default to nil; got:\n{content}"
    );

    assert!(
        content.contains("required_string: nil"),
        "required string field should default to nil; got:\n{content}"
    );
    assert!(
        content.contains("required_number: 0"),
        "required number field should default to 0; got:\n{content}"
    );
    assert!(
        content.contains("required_bool: false"),
        "required bool field should default to false; got:\n{content}"
    );
    assert!(
        content.contains("required_list: []"),
        "required list field should default to []; got:\n{content}"
    );
    assert!(
        content.contains("required_map: %{}"),
        "required map field should default to empty map; got:\n{content}"
    );
}

#[test]
fn test_struct_module_with_named_type_field() {
    let struct_def = TypeDef {
        name: "Container".to_string(),
        rust_path: "my_crate::Container".to_string(),
        original_rust_path: String::new(),
        fields: vec![
            make_field("inner", TypeRef::Named("InnerType".to_string()), false),
            make_field("optional_inner", TypeRef::Named("InnerType".to_string()), true),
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

    let config = make_config("test_app");
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-app".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![],
        types: vec![struct_def.clone()],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");

    let struct_module = generated
        .iter()
        .find(|f| {
            let path_str = f.path.to_string_lossy();
            path_str.contains("container") && path_str.ends_with(".ex")
        })
        .expect("should generate Container module");

    let content = &struct_module.content;

    assert!(
        content.contains("inner: map()"),
        "named type field should be `map()`; got:\n{content}"
    );
    assert!(
        content.contains("optional_inner: map() | nil"),
        "optional named type field should be `map() | nil`; got:\n{content}"
    );
}

#[test]
fn test_struct_module_with_known_named_type_fields() {
    let url_config = TypeDef {
        name: "UrlExtractionConfig".to_string(),
        rust_path: "my_crate::UrlExtractionConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("crawl", TypeRef::Named("CrawlConfig".to_string()), false)],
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
    let crawl_config = TypeDef {
        name: "CrawlConfig".to_string(),
        rust_path: "my_crate::CrawlConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![
            make_field("content", TypeRef::Named("ContentConfig".to_string()), false),
            make_field("browser", TypeRef::Named("BrowserConfig".to_string()), false),
            make_field(
                "proxy",
                TypeRef::Optional(Box::new(TypeRef::Named("ProxyConfig".to_string()))),
                false,
            ),
            make_field(
                "ssrf_policy",
                TypeRef::Optional(Box::new(TypeRef::Named("SsrfPolicy".to_string()))),
                false,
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
    let content_config = TypeDef {
        name: "ContentConfig".to_string(),
        rust_path: "my_crate::ContentConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("markdown", TypeRef::Primitive(PrimitiveType::Bool), false)],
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
    let browser_config = TypeDef {
        name: "BrowserConfig".to_string(),
        rust_path: "my_crate::BrowserConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("enabled", TypeRef::Primitive(PrimitiveType::Bool), false)],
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
    let proxy_config = TypeDef {
        name: "ProxyConfig".to_string(),
        rust_path: "my_crate::ProxyConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("url", TypeRef::String, true)],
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
    let ssrf_policy = TypeDef {
        name: "SsrfPolicy".to_string(),
        rust_path: "my_crate::SsrfPolicy".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field(
            "allow_loopback",
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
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

    let config = make_config("xberg");
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "xberg".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![],
        types: vec![
            url_config,
            crawl_config,
            content_config,
            browser_config,
            proxy_config,
            ssrf_policy,
        ],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");
    let url_module = generated
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("url_extraction_config.ex"))
        .expect("should generate UrlExtractionConfig module");
    let crawl_module = generated
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("crawl_config.ex"))
        .expect("should generate CrawlConfig module");

    assert!(
        url_module.content.contains("crawl: Xberg.CrawlConfig.t()"),
        "known nested DTO should use its public module type; got:\n{}",
        url_module.content
    );
    assert!(
        crawl_module.content.contains("content: Xberg.ContentConfig.t()"),
        "known nested DTO should use its public module type; got:\n{}",
        crawl_module.content
    );
    assert!(
        crawl_module.content.contains("browser: Xberg.BrowserConfig.t()"),
        "known nested DTO should use its public module type; got:\n{}",
        crawl_module.content
    );
    assert!(
        crawl_module.content.contains("proxy: Xberg.ProxyConfig.t() | nil"),
        "optional known nested DTO should be nilable; got:\n{}",
        crawl_module.content
    );
    assert!(
        crawl_module.content.contains("ssrf_policy: Xberg.SsrfPolicy.t() | nil"),
        "optional known nested DTO should be nilable; got:\n{}",
        crawl_module.content
    );
}

/// #990: a data-carrying enum whose data variants are single-field tuples crosses the NIF as
/// the flat `NifStruct` shape. Its derived decoder requires `__struct__` to name the module and
/// every declared field to be present, so a unit variant decodes only from
/// `%{__struct__: Module, type: "Bearer", api_key: nil}`, never the bare `:bearer` atom the
/// `defstruct` used to carry, which made `%TestApp.CustomProviderConfig{}` fail to decode.
#[test]
fn test_struct_module_defaults_data_carrying_enum_field_to_decodable_flat_struct() {
    let auth_header = EnumDef {
        name: "AuthHeaderFormat".to_string(),
        rust_path: "my_crate::AuthHeaderFormat".to_string(),
        variants: vec![
            EnumVariant {
                name: "Bearer".to_string(),
                is_default: true,
                ..Default::default()
            },
            EnumVariant {
                name: "ApiKey".to_string(),
                fields: vec![make_field("_0", TypeRef::String, false)],
                is_tuple: true,
                ..Default::default()
            },
            EnumVariant {
                name: "None".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let config_type = TypeDef {
        name: "CustomProviderConfig".to_string(),
        rust_path: "my_crate::CustomProviderConfig".to_string(),
        fields: vec![
            make_field("name", TypeRef::String, false),
            make_field("auth_header", TypeRef::Named("AuthHeaderFormat".to_string()), false),
            make_field(
                "optional_auth_header",
                TypeRef::Named("AuthHeaderFormat".to_string()),
                true,
            ),
        ],
        ..Default::default()
    };

    let config = make_config("test_app");
    let api = ApiSurface {
        crate_name: "test-app".to_string(),
        version: "1.0.0".to_string(),
        types: vec![config_type],
        enums: vec![auth_header],
        ..Default::default()
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");

    let struct_module = generated
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("custom_provider_config.ex"))
        .expect("should generate CustomProviderConfig module");
    let content = &struct_module.content;

    assert!(
        content.contains("auth_header: %{__struct__: TestApp.AuthHeaderFormat, type: \"Bearer\", api_key: nil}"),
        "the defstruct default must be the map the flat NifStruct decoder accepts, not the \
         first-variant atom; got:\n{content}"
    );
    assert!(
        !content.contains("auth_header: :bearer"),
        "the bare atom never crosses a flat NifStruct boundary; got:\n{content}"
    );
    assert!(
        content.contains("auth_header: TestApp.AuthHeaderFormat.t()"),
        "the field typespec must agree with the map default; got:\n{content}"
    );
    assert!(
        content.contains("optional_auth_header: nil"),
        "an optional enum field keeps its nil default; got:\n{content}"
    );

    let enum_module = generated
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("auth_header_format.ex"))
        .expect("should generate AuthHeaderFormat module");
    assert!(
        enum_module
            .content
            .contains("defimpl Jason.Encoder, for: TestApp.AuthHeaderFormat"),
        "the flat enum needs a Jason encoder so a default-built DTO can be Jason-encoded; got:\n{}",
        enum_module.content
    );
    assert!(
        enum_module.content.contains("Jason.Encoder.encode(\"Bearer\", opts)"),
        "the default unit variant must encode to its serde wire string; got:\n{}",
        enum_module.content
    );
}

/// The lookup key for an explicit `DefaultValue::EnumVariant` must be `pascal_to_snake`, the same
/// rule metadata and the runtime atom use. `heck` splits `IPv4` into `i_pv4`, so the lookup missed
/// and a flat enum's explicit default became `nil`.
#[test]
fn test_struct_module_explicit_flat_enum_default_uses_canonical_snake_case() {
    let ip_version = EnumDef {
        name: "IpVersion".to_string(),
        rust_path: "my_crate::IpVersion".to_string(),
        variants: vec![
            EnumVariant {
                name: "IPv4".to_string(),
                is_default: true,
                ..Default::default()
            },
            EnumVariant {
                name: "Custom".to_string(),
                fields: vec![make_field("_0", TypeRef::String, false)],
                is_tuple: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let mut version = make_field("version", TypeRef::Named("IpVersion".to_string()), false);
    version.typed_default = Some(DefaultValue::EnumVariant("IPv4".to_string()));
    let mut alternates = make_field(
        "alternates",
        TypeRef::Vec(Box::new(TypeRef::Named("IpVersion".to_string()))),
        false,
    );
    alternates.typed_default = Some(DefaultValue::ListLiteral(vec![DefaultValue::EnumVariant(
        "IPv4".to_string(),
    )]));
    let config_type = TypeDef {
        name: "ResolverConfig".to_string(),
        rust_path: "my_crate::ResolverConfig".to_string(),
        fields: vec![version, alternates],
        ..Default::default()
    };

    let config = make_config("test_app");
    let api = ApiSurface {
        crate_name: "test-app".to_string(),
        version: "1.0.0".to_string(),
        types: vec![config_type],
        enums: vec![ip_version],
        ..Default::default()
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");

    let struct_module = generated
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("resolver_config.ex"))
        .expect("should generate ResolverConfig module");
    let content = &struct_module.content;

    assert!(
        content.contains("version: %{__struct__: TestApp.IpVersion, type: \"IPv4\", custom: nil}"),
        "the explicit enum default must resolve through pascal_to_snake (`ipv4`, not `i_pv4`); \
         got:\n{content}"
    );
    assert!(
        content.contains("alternates: [%{__struct__: TestApp.IpVersion, type: \"IPv4\", custom: nil}]"),
        "a flat enum element needs the same decodable map default as a scalar field; got:\n{content}"
    );
}

/// The fix must not turn unit-only enums (the `NifUnitEnum` shape, which really does decode to
/// a bare atom) into maps: their existing atom defaults stay.
#[test]
fn test_struct_module_keeps_atom_default_for_unit_only_enum() {
    let color = EnumDef {
        name: "Color".to_string(),
        rust_path: "my_crate::Color".to_string(),
        variants: vec![
            EnumVariant {
                name: "Red".to_string(),
                is_default: true,
                ..Default::default()
            },
            EnumVariant {
                name: "Blue".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let config_type = TypeDef {
        name: "Palette".to_string(),
        rust_path: "my_crate::Palette".to_string(),
        fields: vec![make_field("color", TypeRef::Named("Color".to_string()), false)],
        ..Default::default()
    };

    let config = make_config("test_app");
    let api = ApiSurface {
        crate_name: "test-app".to_string(),
        version: "1.0.0".to_string(),
        types: vec![config_type],
        enums: vec![color],
        ..Default::default()
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");

    let struct_module = generated
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("palette.ex"))
        .expect("should generate Palette module");
    let content = &struct_module.content;

    assert!(
        content.contains("color: :red"),
        "a NifUnitEnum decodes to a bare atom, so its default stays an atom; got:\n{content}"
    );
}

#[test]
fn test_struct_module_with_vec_fields() {
    let struct_def = TypeDef {
        name: "Collector".to_string(),
        rust_path: "my_crate::Collector".to_string(),
        original_rust_path: String::new(),
        fields: vec![
            make_field("strings", TypeRef::Vec(Box::new(TypeRef::String)), false),
            make_field(
                "numbers",
                TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::I32))),
                false,
            ),
            make_field(
                "optional_items",
                TypeRef::Vec(Box::new(TypeRef::Named("Item".to_string()))),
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

    let config = make_config("test_app");
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test-app".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![],
        types: vec![struct_def.clone()],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = RustlerBackend;
    let generated = backend
        .generate_public_api(&api, &config)
        .expect("generation must succeed");

    let struct_module = generated
        .iter()
        .find(|f| {
            let path_str = f.path.to_string_lossy();
            path_str.contains("collector") && path_str.ends_with(".ex")
        })
        .expect("should generate Collector module");

    let content = &struct_module.content;

    assert!(
        content.contains("strings: [String.t()]"),
        "vec of string should be `[String.t()]`; got:\n{content}"
    );
    assert!(
        content.contains("numbers: [integer()]"),
        "vec of i32 should be `[integer()]`; got:\n{content}"
    );
    assert!(
        content.contains("optional_items: [map()] | nil"),
        "optional vec of named should be `[map()] | nil`; got:\n{content}"
    );
}
