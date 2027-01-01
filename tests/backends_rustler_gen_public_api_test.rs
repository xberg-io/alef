use alef::backends::rustler::RustlerBackend;
use alef::core::backend::Backend;
use alef::core::config::{AdapterConfig, AdapterParam, AdapterPattern, ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, DefaultValue, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef,
    MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef,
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
        core_wrapper: alef::core::ir::CoreWrapper::None,
        vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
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

/// Build a FieldDef with a typed default.
fn make_field_with_default(name: &str, ty: TypeRef, default: DefaultValue) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional: false,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: Some(default),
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

/// Build a MethodDef with no receiver (static method).
fn make_static_method(name: &str, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params: vec![],
        return_type,
        original_return_type: None,
        is_async: false,
        is_static: true,
        error_type: None,
        doc: format!("Static method {name}"),
        receiver: None,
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
    }
}

/// Build a MethodDef with a receiver (instance method).
fn make_instance_method(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: format!("Instance method {name}"),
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
    }
}

#[test]
fn test_generate_public_api_creates_all_files() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "ConversionOptions".to_string(),
            rust_path: "my_lib::ConversionOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("heading_style", TypeRef::Named("HeadingStyle".to_string()), false),
                make_field("wrap_width", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("debug", TypeRef::Primitive(PrimitiveType::Bool), false),
            ],
            methods: vec![make_static_method(
                "default",
                TypeRef::Named("ConversionOptions".to_string()),
            )],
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
            doc: "Options for conversion".to_string(),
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
            name: "convert".to_string(),
            rust_path: "my_lib::convert".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "html".to_string(),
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
                },
                ParamDef {
                    name: "options".to_string(),
                    ty: TypeRef::Named("ConversionOptions".to_string()),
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
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: Some("Error".to_string()),
            doc: "Convert markup conversion".to_string(),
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
            name: "HeadingStyle".to_string(),
            rust_path: "my_lib::HeadingStyle".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Setext".to_string(),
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
                    name: "Atx".to_string(),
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

    let config = make_config("my_lib");
    let result = backend.generate_public_api(&api, &config);

    assert!(result.is_ok(), "generate_public_api should succeed: {:?}", result);
    let files = result.unwrap();

    let paths: Vec<String> = files
        .iter()
        .map(|f| f.path.to_string_lossy().replace('\\', "/"))
        .collect();

    assert!(
        paths.iter().any(|p| p.ends_with("my_lib.ex")),
        "Should generate my_lib.ex; got: {paths:?}"
    );

    assert!(
        paths.iter().any(|p| p.ends_with("my_lib/native.ex")),
        "Should generate my_lib/native.ex; got: {paths:?}"
    );

    assert!(
        paths.iter().any(|p| p.ends_with("my_lib/conversion_options.ex")),
        "Should generate my_lib/conversion_options.ex; got: {paths:?}"
    );

    assert!(
        paths.iter().any(|p| p.ends_with("my_lib/heading_style.ex")),
        "Should generate my_lib/heading_style.ex; got: {paths:?}"
    );
}

#[test]
fn test_native_ex_has_all_nif_stubs() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "ConversionOptions".to_string(),
            rust_path: "my_lib::ConversionOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("debug", TypeRef::Primitive(PrimitiveType::Bool), false)],
            methods: vec![
                make_static_method("default", TypeRef::Named("ConversionOptions".to_string())),
                make_instance_method("any_enabled", vec![], TypeRef::Primitive(PrimitiveType::Bool)),
            ],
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
        functions: vec![FunctionDef {
            name: "convert".to_string(),
            rust_path: "my_lib::convert".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "html".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let native = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/native.ex")
        })
        .expect("native.ex should be generated");

    let content = &native.content;

    assert!(
        content.contains("defmodule MyLib.Native do"),
        "Should define MyLib.Native; content:\n{content}"
    );

    assert!(
        content.contains("use RustlerPrecompiled"),
        "Should use RustlerPrecompiled; content:\n{content}"
    );

    assert!(
        content.contains("otp_app: :my_lib"),
        "Should have otp_app: :my_lib; content:\n{content}"
    );

    assert!(
        content.contains("def convert(") && content.contains("nif_not_loaded"),
        "Should have convert stub; content:\n{content}"
    );

    assert!(
        content.contains("def conversionoptions_default"),
        "Should have conversionoptions_default/0 stub; content:\n{content}"
    );

    assert!(
        content.contains("def conversionoptions_any_enabled("),
        "Should have conversionoptions_any_enabled stub; content:\n{content}"
    );

    let base_url_line = content
        .lines()
        .find(|l| l.trim_start().starts_with("base_url:"))
        .expect("base_url line should be present");
    assert!(
        base_url_line.contains("\"http"),
        "base_url should be emitted single-line with URL inline: {base_url_line:?}"
    );
}

#[test]
fn test_struct_module_has_defstruct() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "ConversionOptions".to_string(),
            rust_path: "my_lib::ConversionOptions".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field_with_default(
                    "heading_style",
                    TypeRef::Named("HeadingStyle".to_string()),
                    DefaultValue::EnumVariant("Setext".to_string()),
                ),
                make_field_with_default(
                    "wrap_width",
                    TypeRef::Primitive(PrimitiveType::U32),
                    DefaultValue::IntLiteral(80),
                ),
                make_field_with_default(
                    "debug",
                    TypeRef::Primitive(PrimitiveType::Bool),
                    DefaultValue::BoolLiteral(false),
                ),
                make_field("title", TypeRef::String, true),
            ],
            methods: vec![],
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
            doc: "Options for conversion".to_string(),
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
            name: "HeadingStyle".to_string(),
            rust_path: "my_lib::HeadingStyle".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Setext".to_string(),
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
                    name: "Atx".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let struct_file = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/conversion_options.ex")
        })
        .expect("conversion_options.ex should be generated");

    let content = &struct_file.content;

    assert!(
        content.contains("defmodule MyLib.ConversionOptions do"),
        "Should define MyLib.ConversionOptions; content:\n{content}"
    );

    assert!(
        content.contains("defstruct "),
        "Should have defstruct; content:\n{content}"
    );

    assert!(
        content.contains("heading_style: :setext"),
        "Should have heading_style: :setext; content:\n{content}"
    );
    assert!(
        content.contains("wrap_width: 80"),
        "Should have wrap_width: 80; content:\n{content}"
    );
    assert!(
        content.contains("debug: false"),
        "Should have debug: false; content:\n{content}"
    );
    assert!(
        content.contains("title: :\"$alef_default\""),
        "a field whose core default cannot be rendered must use the private default marker; content:\n{content}"
    );
}

#[test]
fn test_main_module_has_method_wrappers() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "my_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("value", TypeRef::Primitive(PrimitiveType::U32), false)],
            methods: vec![
                make_static_method("default", TypeRef::Named("Config".to_string())),
                make_instance_method("validate", vec![], TypeRef::Primitive(PrimitiveType::Bool)),
            ],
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let main = files
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("my_lib.ex"))
        .expect("my_lib.ex should be generated");

    let content = &main.content;

    assert!(
        content.contains("defmodule MyLib do"),
        "Should define MyLib module; content:\n{content}"
    );

    assert!(
        !content.contains("def config_default"),
        "Methods should NOT be in main module; got:\n{content}"
    );
}

#[test]
fn test_opaque_types_not_get_struct_module() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Engine".to_string(),
            rust_path: "my_lib::Engine".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let engine_file = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/engine.ex")
        })
        .expect("opaque type Engine should produce an engine.ex wrapper module");
    assert!(
        engine_file.content.contains("defstruct [:ref]"),
        "opaque wrapper module must use ResourceArc-reference defstruct; content:\n{}",
        engine_file.content
    );
    assert!(
        !engine_file.content.contains("@type t :: %__MODULE__{") || engine_file.content.contains("ref: reference()"),
        "opaque wrapper module's typespec must describe a Rustler ResourceArc reference; content:\n{}",
        engine_file.content
    );
}

#[test]
fn test_simple_enum_module_has_type_and_accessors() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "HeadingStyle".to_string(),
            rust_path: "my_lib::HeadingStyle".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Setext".to_string(),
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
                    name: "Atx".to_string(),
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
            doc: "Heading style for Markdown output".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let enum_file = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/heading_style.ex")
        })
        .expect("heading_style.ex should be generated");

    let content = &enum_file.content;

    assert!(
        content.contains("defmodule MyLib.HeadingStyle do"),
        "Should define MyLib.HeadingStyle; content:\n{content}"
    );

    assert!(
        content.contains("@moduledoc \"Heading style for Markdown output\""),
        "Should have moduledoc from enum doc; content:\n{content}"
    );

    assert!(
        content.contains("@type t :: :setext | :atx"),
        "Should have @type t with atom union; content:\n{content}"
    );

    assert!(
        content.contains("def setext"),
        "Should have setext/0 accessor; content:\n{content}"
    );
    assert!(
        content.contains("def atx"),
        "Should have atx/0 accessor; content:\n{content}"
    );
}

#[test]
fn test_generate_bindings_nif_init_uses_native_module() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "convert".to_string(),
            rust_path: "my_lib::convert".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "html".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_bindings(&api, &config).unwrap();

    let lib_rs = files
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("lib.rs"))
        .expect("lib.rs should be generated");

    assert!(
        lib_rs.content.contains("Elixir.MyLib.Native"),
        "rustler::init! should reference Elixir.MyLib.Native; content:\n{}",
        &lib_rs.content[lib_rs.content.len().saturating_sub(200)..]
    );
}

/// A data-enum variant named `Function` snake-cases to `function`, an Elixir built-in type. The
/// generated `@type` declaration must use `function_variant` to avoid `Kernel.TypespecError`.
#[test]
fn test_builtin_type_function_variant_uses_safe_type_name() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "my_lib::Message".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Function".to_string(),
                    fields: vec![make_field("name", TypeRef::String, false)],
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
                    name: "Text".to_string(),
                    fields: vec![make_field("content", TypeRef::String, false)],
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let enum_file = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/message.ex")
        })
        .expect("message.ex should be generated");

    let content = &enum_file.content;

    assert!(
        !content.contains("@type function ::"),
        "Must not emit reserved `@type function ::`; content:\n{content}"
    );
    assert!(
        content.contains("@type function_variant ::"),
        "Should emit `@type function_variant ::` for the renamed type; content:\n{content}"
    );
}

/// The generated `native.ex` must include the force-build guard used in local
/// test/dev builds and explicit environment overrides.
#[test]
fn test_native_ex_emits_force_build_guard() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let native = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/native.ex")
        })
        .expect("native.ex should be generated");

    assert!(
        native
            .content
            .contains(r#"force_build: System.get_env("MY_LIB_BUILD") in ["1", "true"] or Mix.env() in [:dev]"#),
        "force_build guard should be present in native.ex; content:\n{}",
        native.content
    );
}

/// A simple-enum variant named `Doc` snake-cases to `doc`, a reserved Elixir module attribute.
/// Emitting `@doc :doc` errors; the generator must use `@doc_attr :doc` / `def doc, do: @doc_attr`.
#[test]
fn test_reserved_attr_doc_variant_uses_safe_name() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "CommentKind".to_string(),
            rust_path: "my_lib::CommentKind".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Doc".to_string(),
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
                    name: "Line".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let enum_file = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/comment_kind.ex")
        })
        .expect("comment_kind.ex should be generated");

    let content = &enum_file.content;

    assert!(
        !content.contains("@doc :doc"),
        "Must not emit reserved `@doc :doc`; content:\n{content}"
    );
    assert!(
        content.contains("@doc_attr :doc"),
        "Should emit `@doc_attr :doc` for the safe attribute name; content:\n{content}"
    );
    assert!(
        content.contains("def doc, do: @doc_attr"),
        "Should emit `def doc, do: @doc_attr`; content:\n{content}"
    );
    assert!(
        content.contains("@spec doc() :: t()"),
        "Should emit `@spec doc() :: t()`; content:\n{content}"
    );
}

/// Functions with trailing optional params must emit a single def with `opts \\ []`
/// instead of one def per arity combination.
#[test]
fn test_trailing_optional_params_emit_keyword_opts_function() {
    let backend = RustlerBackend;

    fn make_param(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
        ParamDef {
            name: name.to_string(),
            ty,
            optional,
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
        }
    }

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "create_client".to_string(),
            rust_path: "my_lib::create_client".to_string(),
            original_rust_path: String::new(),
            params: vec![
                make_param("api_key", TypeRef::String, false),
                make_param("base_url", TypeRef::Optional(Box::new(TypeRef::String)), true),
                make_param(
                    "timeout_secs",
                    TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
                    true,
                ),
            ],
            return_type: TypeRef::Named("Client".to_string()),
            original_return_type: None,
            is_async: false,
            error_type: Some("Error".to_string()),
            doc: "Create a client".to_string(),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let main = files
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("my_lib.ex"))
        .expect("my_lib.ex should be generated");

    let content = &main.content;

    let def_count = content.matches("def create_client(").count();
    assert_eq!(
        def_count, 1,
        "Should emit exactly one def create_client (keyword-opts form); got {def_count}; content:\n{content}"
    );

    assert!(
        content.contains("Keyword.get(opts, :base_url)"),
        "Should emit Keyword.get(opts, :base_url); content:\n{content}"
    );
    assert!(
        content.contains("Keyword.get(opts, :timeout_secs)"),
        "Should emit Keyword.get(opts, :timeout_secs); content:\n{content}"
    );

    assert!(
        content.contains("opts \\\\ []"),
        "Should emit opts \\\\ [] default argument; content:\n{content}"
    );

    assert!(
        content.contains("def create_client(api_key, opts"),
        "Required param api_key must be positional; content:\n{content}"
    );
}

/// `defstruct` for struct types must default String fields to `nil` (not `""`).
/// Empty-string sentinels hide absence — `nil` is the idiomatic Elixir absent value.
#[test]
fn test_defstruct_string_fields_default_to_nil() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Message".to_string(),
            rust_path: "my_lib::Message".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("role", TypeRef::String, false),
                make_field("content", TypeRef::String, false),
                make_field("name", TypeRef::String, false),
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

    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let struct_file = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/message.ex")
        })
        .expect("message.ex should be generated");

    let content = &struct_file.content;

    assert!(
        !content.contains(": \"\""),
        "defstruct String fields must not default to \"\"; content:\n{content}"
    );
    assert!(
        content.contains("role: nil"),
        "defstruct String field must default to nil; content:\n{content}"
    );
    assert!(
        content.contains("content: nil"),
        "defstruct String field must default to nil; content:\n{content}"
    );
}

/// Build a FunctionDef with no params and an explicit `doc`.
fn make_function_with_doc(name: &str, doc: &str) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("my_lib::{name}"),
        original_rust_path: String::new(),
        params: vec![],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        error_type: None,
        doc: doc.to_string(),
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

fn render_native_ex(functions: Vec<FunctionDef>) -> String {
    let backend = RustlerBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions,
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config("my_lib");
    let files = backend
        .generate_public_api(&api, &config)
        .expect("generate_public_api should succeed");
    files
        .into_iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("my_lib/native.ex")
        })
        .expect("native.ex should be generated")
        .content
}

#[test]
fn test_native_ex_emits_single_line_doc_above_nif_stub() {
    let content = render_native_ex(vec![make_function_with_doc("convert", "Convert markup conversion.")]);
    assert!(
        content.contains("  @doc \"Convert markup conversion.\"\n  def convert"),
        "Single-line @doc must attach directly to its def; content:\n{content}"
    );
}

#[test]
fn test_native_ex_emits_multiline_doc_heredoc_above_nif_stub() {
    let doc = "Convert markup conversion.\n\nSupports nested lists and tables.";
    let content = render_native_ex(vec![make_function_with_doc("convert", doc)]);
    assert!(
        content.contains(
            "  @doc \"\"\"\n  Convert markup conversion.\n\n  Supports nested lists and tables.\n  \"\"\"\n  def convert"
        ),
        "Multi-line @doc must emit an indented heredoc attached to its def; content:\n{content}"
    );
}

#[test]
fn test_native_ex_omits_doc_when_function_has_no_rustdoc() {
    let content = render_native_ex(vec![make_function_with_doc("convert", "")]);
    let before_convert = content
        .split("  def convert")
        .next()
        .expect("convert stub should be present");
    let previous_non_blank_line = before_convert
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default();

    assert!(
        !previous_non_blank_line.trim_start().starts_with("@doc"),
        "Native module must not emit @doc when the source has no rustdoc; content:\n{content}"
    );
    assert!(
        content.contains("  def convert"),
        "Stub must still be present; content:\n{content}"
    );
}

#[test]
fn test_native_ex_escapes_quotes_in_single_line_doc() {
    let content = render_native_ex(vec![make_function_with_doc("convert", "Quote: \"hi\" and slash: \\.")]);
    assert!(
        content.contains("  @doc \"Quote: \\\"hi\\\" and slash: \\\\.\"\n"),
        "Embedded \" and \\ must be escaped in single-line @doc; content:\n{content}"
    );
}

#[test]
fn test_native_ex_breaks_triple_quote_in_multiline_doc() {
    let doc = "Example:\n\"\"\"\ncode\n\"\"\"";
    let content = render_native_ex(vec![make_function_with_doc("convert", doc)]);
    assert!(
        !content.contains("\n  \"\"\"\n  code"),
        "Embedded \\\"\\\"\\\" must not survive verbatim and close the heredoc early; content:\n{content}"
    );
    assert!(
        content.contains("\"\" \""),
        "Embedded \\\"\\\"\\\" must be split into `\"\" \"`; content:\n{content}"
    );
}

#[test]
fn test_native_ex_separates_consecutive_docced_stubs_with_blank_line() {
    let content = render_native_ex(vec![
        make_function_with_doc("first", "First."),
        make_function_with_doc("second", "Second."),
    ]);
    assert!(
        content.contains("  def first, do: :erlang.nif_error(:nif_not_loaded)\n\n  @doc \"Second.\"\n  def second"),
        "Consecutive docced stubs must have a blank line separator; content:\n{content}"
    );
}

/// Regression test for M2: the wrapper Elixir module must emit the full first-paragraph
/// summary (physical lines joined with a space) rather than only the first physical line.
#[test]
fn test_wrapper_module_doc_uses_full_first_paragraph_summary() {
    let backend = RustlerBackend;
    let doc = "Convert markup conversion, returning\na ConversionResult.\n\n# Arguments\n\n* `html` - Input.";
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "convert".to_string(),
            rust_path: "my_lib::convert".to_string(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: doc.to_string(),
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
    let config = make_config("my_lib");
    let files = backend.generate_public_api(&api, &config).unwrap();
    let wrapper = files
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("my_lib.ex"))
        .expect("my_lib.ex must be generated");
    let content = &wrapper.content;
    assert!(
        content.contains("Convert markup conversion, returning a ConversionResult."),
        "wrapper @doc must join wrapped summary lines; content:\n{content}"
    );
    assert!(
        !content.contains("Convert markup conversion, returning\n"),
        "wrapper @doc must not retain the physical newline mid-paragraph; content:\n{content}"
    );
}

fn make_error_with_methods() -> ErrorDef {
    ErrorDef {
        exception_base: None,
        name: "DemoError".into(),
        rust_path: "demo::DemoError".into(),
        original_rust_path: String::new(),
        variants: vec![ErrorVariant {
            doc_hidden: false,
            name: "NotFound".into(),
            error_code: None,
            message_template: Some("not found".into()),
            fields: vec![],
            has_source: false,
            has_from: false,
            is_unit: true,
            is_tuple: false,
            doc: String::new(),
        }],
        doc: String::new(),
        methods: vec![
            MethodDef {
                name: "status_code".into(),
                params: vec![],
                return_type: TypeRef::Primitive(PrimitiveType::U16),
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
            },
            MethodDef {
                name: "is_transient".into(),
                params: vec![],
                return_type: TypeRef::Primitive(PrimitiveType::Bool),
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
            },
            MethodDef {
                name: "error_type".into(),
                params: vec![],
                return_type: TypeRef::String,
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
            },
        ],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

#[test]
fn error_methods_emit_nif_shims_in_lib_rs() {
    let backend = RustlerBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![make_error_with_methods()],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config("demo");
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("lib.rs"))
        .expect("lib.rs must be generated");
    let content = &lib_rs.content;
    assert!(
        content.contains("fn demoerror_status_code(_msg: String) -> u16"),
        "status_code NIF shim missing:\n{content}"
    );
    assert!(
        content.contains("fn demoerror_is_transient(_msg: String) -> bool"),
        "is_transient NIF shim missing:\n{content}"
    );
    assert!(
        content.contains("fn demoerror_error_type(_msg: String) -> String"),
        "error_type NIF shim missing:\n{content}"
    );
}

#[test]
fn error_methods_emit_elixir_spec_and_def_wrappers() {
    let backend = RustlerBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![make_error_with_methods()],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config("demo");
    let files = backend.generate_public_api(&api, &config).unwrap();
    let ex_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("demo.ex"))
        .expect("demo.ex must be generated");
    let content = &ex_file.content;
    assert!(
        content.contains("@spec demoerror_status_code(String.t()) :: non_neg_integer()"),
        "status_code @spec missing:\n{content}"
    );
    assert!(
        content.contains("@spec demoerror_is_transient(String.t()) :: boolean()"),
        "is_transient @spec missing:\n{content}"
    );
    assert!(
        content.contains("@spec demoerror_error_type(String.t()) :: String.t()"),
        "error_type @spec missing:\n{content}"
    );
    assert!(
        content.contains("def demoerror_status_code(msg)"),
        "status_code def missing:\n{content}"
    );
    assert!(
        content.contains("def demoerror_is_transient(msg)"),
        "is_transient def missing:\n{content}"
    );
    assert!(
        content.contains("def demoerror_error_type(msg)"),
        "error_type def missing:\n{content}"
    );
}

/// Regression test: every Rust NIF emitted for error introspection methods (`<errname>_status_code`,
/// `<errname>_is_transient`, `<errname>_error_type`) must have a matching
/// `:erlang.nif_error(:nif_not_loaded)` stub in the `<App>.Native` Elixir module. Without these
/// stubs, rustler-precompiled's `on_load` fails and the BEAM aborts module load.
#[test]
fn error_methods_emit_matching_native_ex_stubs() {
    let backend = RustlerBackend;
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![make_error_with_methods()],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config("demo");

    let bindings = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = bindings
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("lib.rs"))
        .expect("lib.rs must be generated");
    let rust_content = &lib_rs.content;
    assert!(
        rust_content.contains("fn demoerror_status_code(_msg: String) -> u16"),
        "Rust NIF status_code shim missing — test premise broken:\n{rust_content}"
    );

    let public = backend.generate_public_api(&api, &config).unwrap();
    let native_ex = public
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("native.ex"))
        .expect("native.ex must be generated");
    let native_content = &native_ex.content;
    assert!(
        native_content.contains("def demoerror_status_code(_msg), do: :erlang.nif_error(:nif_not_loaded)"),
        "native.ex stub demoerror_status_code missing:\n{native_content}"
    );
    assert!(
        native_content.contains("def demoerror_is_transient(_msg), do: :erlang.nif_error(:nif_not_loaded)"),
        "native.ex stub demoerror_is_transient missing:\n{native_content}"
    );
    assert!(
        native_content.contains("def demoerror_error_type(_msg), do: :erlang.nif_error(:nif_not_loaded)"),
        "native.ex stub demoerror_error_type missing:\n{native_content}"
    );
}

/// Regression test: opaque types with static constructor methods (like `new`) that return `Self`
/// must wrap the NIF return value in the struct so instance methods receive `%SampleModule{ref:
/// ...}` instead of a raw reference.
///
/// Issue: #119 — Elixir e2e RouteBuilder.new(method, path) returned a raw NIF Reference, not
/// wrapped in %RouteBuilder{ref: ref}; subsequent calls failed with BadMapError extracting obj.ref.
#[test]
fn opaque_static_constructor_wraps_return_in_struct() {
    let backend = RustlerBackend;

    let opaque_type = TypeDef {
        name: "RouteBuilder".to_string(),
        rust_path: "sample::RouteBuilder".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![
            make_static_method("new", TypeRef::Named("RouteBuilder".to_string())),
            MethodDef {
                name: "handler_name".into(),
                params: vec![ParamDef {
                    name: "name".to_string(),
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
                return_type: TypeRef::Named("RouteBuilder".to_string()),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: "Set handler name".into(),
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
            },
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
        doc: "Builder for routes".into(),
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
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![opaque_type],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config("demo");
    let files = backend.generate_public_api(&api, &config).unwrap();

    let ex_file = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("route_builder.ex")
        })
        .expect("route_builder.ex must be generated");
    let content = &ex_file.content;

    assert!(
        content.contains("def new do") || content.contains("def new("),
        "new method not found in:\n{content}"
    );

    assert!(
        content.contains("ref = Native.routebuilder_new(") && content.contains("%__MODULE__{ref: ref}"),
        "static constructor `new` must wrap NIF result in struct; got:\n{content}"
    );

    assert!(
        content.contains("def handler_name(obj, name) do")
            && content
                .contains("Native.routebuilder_handler_name((if is_reference(obj), do: obj, else: obj.ref), name)"),
        "instance method handler_name must unpack obj.ref; got:\n{content}"
    );
}

/// A rustler method is flattened into a standalone `#[rustler::nif] pub fn`, so it re-emits its
/// gate rather than being filtered — the same treatment the free-function loop already gives
/// `FunctionDef::cfg` via `prepend_cfg`, sound because the scaffolded Elixir crate declares every
/// referenced cfg feature as a default-on passthrough.
///
/// The registration half is the second assertion: Rustler discovers NIFs from the attribute, and
/// `rustler::init!` is rendered with the module name alone and never enumerates NIF names, so
/// there is no list that could keep naming a gated-out method -- asserting its absence is what
/// makes the one-sided gate provably safe rather than merely untested. ~keep
#[test]
fn rustler_gates_a_cfg_gated_nif_method_and_keeps_no_nif_name_list_to_disagree_with() {
    let backend = RustlerBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "StreamClient".to_string(),
            rust_path: "my_lib::StreamClient".to_string(),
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

    let files = backend.generate_bindings(&api, &make_config("my_lib")).unwrap();
    let content = files
        .iter()
        .find(|f| f.path.to_string_lossy().replace('\\', "/").ends_with("lib.rs"))
        .expect("lib.rs should be generated")
        .content
        .clone();

    const GATE: &str = "#[cfg(feature = \"streaming\")]";

    assert_eq!(
        content.matches(GATE).count(),
        1,
        "only the gated method should carry the gate, and the ungated control none, got:\n{content}"
    );

    let gate_at = content.find(GATE).expect("the gated method must carry its gate");
    let method_at = content
        .find("gated_stream")
        .expect("the gated method must still be emitted");
    assert!(
        gate_at < method_at && content[gate_at..method_at].contains("rustler::nif"),
        "the gate must sit above the #[rustler::nif] attribute of the gated method:\n{content}"
    );

    assert!(
        content.contains("ungated_ping"),
        "the ungated control must still be emitted:\n{content}"
    );

    // The registration side: `rustler::init!` names the module only. If this ever grows an explicit
    // NIF array, a gated method would have to be dropped from it in lockstep. ~keep
    let init_at = content.find("rustler::init!").expect("rustler::init! must be emitted");
    let init_stmt_end = content[init_at..]
        .find(';')
        .map(|offset| init_at + offset)
        .expect("rustler::init! must terminate");
    assert!(
        !content[init_at..init_stmt_end].contains("gated_stream")
            && !content[init_at..init_stmt_end].contains("ungated_ping"),
        "rustler::init! must not enumerate NIF names -- if it does, gating a method also has to \
         remove it from that list:\n{}",
        &content[init_at..init_stmt_end]
    );
}

#[path = "backends_rustler_gen_public_api/trait_bridge.rs"]
mod trait_bridge;

/// Every async NIF used to spawn a 32 MiB OS thread and build a fresh Tokio runtime for the
/// call. One process-wide runtime (with the 16 MiB worker stack) replaces all of them. ~keep
#[test]
fn async_nifs_share_one_process_wide_runtime() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "extract_async".to_string(),
            rust_path: "my_lib::extract_async".to_string(),
            params: vec![ParamDef {
                name: "input".to_string(),
                ty: TypeRef::String,
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            is_async: true,
            error_type: None,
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

    let files = RustlerBackend
        .generate_bindings(&api, &make_config("shared_runtime"))
        .unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib_rs
            .content
            .contains("fn alef_nif_runtime() -> std::result::Result<&'static tokio::runtime::Runtime, String>"),
        "an async NIF must use the shared runtime helper"
    );
    assert_eq!(
        lib_rs
            .content
            .matches("tokio::runtime::Builder::new_multi_thread()")
            .count(),
        1,
        "exactly one runtime may be built, inside the shared helper:\n{}",
        lib_rs.content
    );
    assert!(
        !lib_rs.content.contains("std::thread::Builder::new()"),
        "an async NIF must not spawn an OS thread per call"
    );
}

/// A streaming adapter emits standalone `*_start`/`*_next` NIFs that drive the shared runtime,
/// but the streaming method is synchronous in the IR, so the `has_async_work` scan alone misses
/// it. The helper must be emitted for the adapter's own runtime calls. ~keep
#[test]
fn streaming_adapter_emits_the_shared_nif_runtime() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Client".to_string(),
            rust_path: "my_lib::Client".to_string(),
            is_opaque: true,
            methods: vec![MethodDef {
                name: "search_stream".to_string(),
                receiver: Some(ReceiverKind::Ref),
                return_type: TypeRef::String,
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };

    let mut config = make_config("adapter_runtime");
    config.adapters = vec![AdapterConfig {
        name: "search_stream".to_string(),
        pattern: AdapterPattern::Streaming,
        core_path: "search_stream".to_string(),
        params: vec![AdapterParam {
            name: "query".to_string(),
            ty: "String".to_string(),
            optional: false,
        }],
        returns: None,
        error_type: Some("Error".to_string()),
        owner_type: Some("Client".to_string()),
        item_type: Some("Chunk".to_string()),
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: Some("SearchRequest".to_string()),
        skip_languages: vec![],
    }];

    let files = RustlerBackend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib_rs
            .content
            .contains("fn alef_nif_runtime() -> std::result::Result<&'static tokio::runtime::Runtime, String>"),
        "a streaming adapter must emit the shared runtime helper even with no async IR method:\n{}",
        lib_rs.content
    );
    assert_eq!(
        lib_rs
            .content
            .matches("tokio::runtime::Builder::new_multi_thread()")
            .count(),
        1,
        "the streaming adapter must not build a runtime per handle:\n{}",
        lib_rs.content
    );
    assert!(
        lib_rs.content.contains("alef_nif_runtime()"),
        "the streaming NIFs must drive the shared runtime:\n{}",
        lib_rs.content
    );
}

/// A `Vec<u8>` DTO field or NIF return used to leave Rust as an Elixir list of integers: `Vec<u8>`
/// encodes through the generic sequence Encoder. It must cross as an Erlang binary instead, with
/// optional and `Vec<Vec<u8>>` payloads converted consistently in both directions (issue #1043).
#[test]
fn bytes_fields_and_returns_cross_as_erlang_binaries() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "ExtractedImage".to_string(),
            rust_path: "my_lib::ExtractedImage".to_string(),
            fields: vec![
                make_field("data", TypeRef::Bytes, false),
                make_field("thumbnail", TypeRef::Optional(Box::new(TypeRef::Bytes)), false),
                make_field("pages", TypeRef::Vec(Box::new(TypeRef::Bytes)), false),
            ],
            has_serde: true,
            ..TypeDef::default()
        }],
        functions: vec![
            FunctionDef {
                name: "extract".to_string(),
                rust_path: "my_lib::extract".to_string(),
                params: vec![],
                return_type: TypeRef::Bytes,
                ..FunctionDef::default()
            },
            FunctionDef {
                name: "describe".to_string(),
                rust_path: "my_lib::describe".to_string(),
                params: vec![],
                return_type: TypeRef::Named("ExtractedImage".to_string()),
                ..FunctionDef::default()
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

    let files = RustlerBackend
        .generate_bindings(&api, &make_config("binary_bytes"))
        .unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let content = &lib_rs.content;

    assert!(
        content.contains("pub struct AlefBytes(pub Vec<u8>);"),
        "the generated crate must define the binary-wrapper type:\n{content}"
    );
    assert!(
        content.contains("rustler::Binary::from_owned(rustler::OwnedBinary::from_slice(&self.0), env)"),
        "AlefBytes must encode as an Erlang binary through OwnedBinary:\n{content}"
    );
    assert!(
        content.contains("pub data: AlefBytes,"),
        "a Bytes DTO field must be typed AlefBytes, not a Vec that encodes as a list:\n{content}"
    );
    assert!(
        content.contains("pub thumbnail: Option<AlefBytes>,"),
        "an optional Bytes field must stay optional around AlefBytes:\n{content}"
    );
    assert!(
        content.contains("pub pages: Vec<AlefBytes>,"),
        "a Vec<Bytes> field must be a list of binaries:\n{content}"
    );
    assert!(
        content.contains("data: val.data.to_vec().into()"),
        "core-to-binding conversion must wrap the byte payload:\n{content}"
    );
    assert!(
        content.contains("-> AlefBytes {") || content.contains("-> Result<AlefBytes"),
        "a Bytes NIF return must be declared as AlefBytes:\n{content}"
    );
}

/// Non-byte numeric vectors keep the generic `Vec<u8>` mapping; only `TypeRef::Bytes` is a
/// payload that must cross as a binary.
#[test]
fn numeric_vec_u8_fields_stay_lists() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Numbers".to_string(),
            rust_path: "my_lib::Numbers".to_string(),
            fields: vec![make_field(
                "values",
                TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::U8))),
                false,
            )],
            has_serde: true,
            ..TypeDef::default()
        }],
        functions: vec![FunctionDef {
            name: "numbers".to_string(),
            rust_path: "my_lib::numbers".to_string(),
            params: vec![],
            return_type: TypeRef::Named("Numbers".to_string()),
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

    let files = RustlerBackend
        .generate_bindings(&api, &make_config("numeric_bytes"))
        .unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    assert!(
        lib_rs.content.contains("pub values: Vec<u8>,"),
        "a genuine Vec<u8> of numbers must not become a binary list:\n{}",
        lib_rs.content
    );
}

/// The shared runtime removed the `thread::spawn(...).join()` layer that used to wrap the async
/// result body, so `inner_result` is the NIF's `Result<T, AlefNifError>` itself. Applying `?` to
/// it unwraps to `T` and forces the closure to return `Result<T, _>`, which is E0277 on every
/// fallible async NIF. This is the shape the pin's Elixir NIF compiled against. ~keep
#[test]
fn shared_runtime_async_result_body_returns_the_nif_result_directly() {
    let source = include_str!("../src/backends/rustler/templates/async_result_body.rs.jinja");
    assert!(
        source.contains("Ok(inner_result) => inner_result,"),
        "the catch_unwind arm must return the inner Result, got:\n{source}"
    );
    assert!(
        !source.contains("inner_result?"),
        "`?` would unwrap the Result a second time, got:\n{source}"
    );
    assert!(
        source.contains("alef_nif_runtime()"),
        "the body must use the shared runtime, got:\n{source}"
    );
}
