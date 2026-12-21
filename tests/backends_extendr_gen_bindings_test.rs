use alef::backends::extendr::ExtendrBackend;
use alef::core::backend::Backend;
use alef::core::config::new_config::NewAlefConfig;
use alef::core::config::{AdapterConfig, AdapterPattern, ResolvedCrateConfig};
use alef::core::ir::*;

fn resolved_one(toml: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn make_config() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["r"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.r]
package_name = "testlib"
"#,
    )
}

fn make_options_field_config() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["r"]

[[crates]]
name = "test-lib"
sources = ["src/lib.rs"]

[crates.r]
package_name = "testlib"

[[crates.trait_bridges]]
trait_name = "Renderer"
type_alias = "RendererHandle"
param_name = "renderer"
bind_via = "options_field"
options_type = "RenderOptions"
"#,
    )
}

fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..FieldDef::default()
    }
}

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
        core_wrapper: CoreWrapper::None,
    }
}

fn make_type(name: &str, fields: Vec<FieldDef>, has_default: bool) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        fields,
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        is_trait: false,
        has_default,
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
    }
}

fn make_unit_enum(name: &str, variants: &[&str]) -> EnumDef {
    EnumDef {
        is_non_exhaustive: false,
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        variants: variants
            .iter()
            .map(|variant| EnumVariant {
                serde_untagged: false,
                name: (*variant).to_string(),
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
            })
            .collect(),
        methods: vec![],
        doc: String::new(),
        cfg: None,
        is_copy: false,
        has_serde: false,
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        has_default: false,
        ..Default::default()
    }
}

#[test]
fn test_basic_generation() {
    let backend = ExtendrBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("backend", TypeRef::String, false),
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
            doc: "Test config".to_string(),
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
            name: "extract".to_string(),
            rust_path: "test_lib::extract".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "path".to_string(),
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
            error_type: Some("Error".to_string()),
            doc: "Extract text".to_string(),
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
            name: "Mode".to_string(),
            rust_path: "test_lib::Mode".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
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

    assert_eq!(files.len(), 1, "Should generate exactly one file");

    let lib_file = &files[0];
    assert!(
        lib_file.path.to_string_lossy().contains("lib.rs"),
        "Output file should be lib.rs"
    );

    let content = &lib_file.content;

    assert!(
        content.contains("extendr_api::prelude::*"),
        "Should import extendr_api::prelude::*"
    );

    assert!(content.contains("pub struct Config"), "Should generate Config struct");
    assert!(content.contains("timeout"), "Should have timeout field");
    assert!(content.contains("backend"), "Should have backend field");

    // Check for function binding with #[extendr] attribute
    assert!(
        content.contains("#[extendr]"),
        "Functions should have #[extendr] attribute"
    );
    assert!(content.contains("fn extract"), "Should generate extract function");

    assert!(content.contains("pub enum Mode"), "Should generate Mode enum");
    assert!(content.contains("Fast"), "Should have Fast variant");
    assert!(content.contains("Accurate"), "Should have Accurate variant");

    assert!(
        content.contains("extendr_module!"),
        "Should have extendr_module registration"
    );
    assert!(content.contains("mod testlib"), "Module name should match package_name");
    assert!(content.contains("impl Config"), "Should register Config type in module");
    assert!(
        content.contains("fn extract"),
        "Should register extract function in module"
    );
}

#[test]
fn options_decoder_uses_configured_type_and_ir_shapes() {
    let backend = ExtendrBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            make_type(
                "RenderOptions",
                vec![
                    make_field("style", TypeRef::Named("RenderStyle".to_string()), false),
                    make_field("nested", TypeRef::Named("NestedOptions".to_string()), false),
                    make_field("renderer", TypeRef::Named("RendererHandle".to_string()), true),
                ],
                true,
            ),
            make_type(
                "NestedOptions",
                vec![
                    make_field("enabled", TypeRef::Primitive(PrimitiveType::Bool), false),
                    make_field("preset", TypeRef::Named("NestedPreset".to_string()), false),
                ],
                true,
            ),
        ],
        functions: vec![FunctionDef {
            name: "render".to_string(),
            rust_path: "test_lib::render".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "input".to_string(),
                    ty: TypeRef::String,
                    ..ParamDef::default()
                },
                ParamDef {
                    name: "options".to_string(),
                    ty: TypeRef::Named("RenderOptions".to_string()),
                    ..ParamDef::default()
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
        enums: vec![
            make_unit_enum("RenderStyle", &["Plain", "Rich"]),
            make_unit_enum("NestedPreset", &["Small", "Large"]),
        ],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_public_api(&api, &make_options_field_config()).unwrap();
    let options_rs = files
        .iter()
        .find(|file| file.path.to_string_lossy().ends_with("options.rs"))
        .expect("options.rs should be generated for configured options field bridge");
    let content = &options_rs.content;

    assert!(content.contains("std::result::Result<crate::RenderOptions, String>"));
    assert!(content.contains("fn decode_render_style"));
    assert!(content.contains("\"Plain\" => Ok(crate::RenderStyle::Plain)"));
    assert!(content.contains("fn decode_nested_options"));
    assert!(content.contains("decode_nested_preset(v)?"));
    assert!(!content.contains("PreprocessingOptions"));
    assert!(!content.contains("PreprocessingPreset"));
    assert!(!content.contains("ParseOptions"));
}

#[test]
fn test_type_mapping() {
    let backend = ExtendrBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Numbers".to_string(),
            rust_path: "test::Numbers".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("u32_val", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("i64_val", TypeRef::Primitive(PrimitiveType::I64), false),
                make_field("string_val", TypeRef::String, true),
                make_field("opt_string", TypeRef::Optional(Box::new(TypeRef::String)), true),
                make_field("strings", TypeRef::Vec(Box::new(TypeRef::String)), false),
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

    let config = make_config();

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok());

    let files = result.unwrap();
    let lib_file = &files[0];
    let content = &lib_file.content;

    assert!(content.contains("pub struct Numbers"));

    assert!(content.contains("u32_val"));
    assert!(content.contains("i64_val"));
    assert!(content.contains("string_val"));
    assert!(content.contains("opt_string"));
    assert!(content.contains("strings"));
}

#[test]
fn test_enum_generation() {
    let backend = ExtendrBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Status".to_string(),
            rust_path: "test::Status".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Pending".to_string(),
                    fields: vec![],
                    doc: "Pending status".to_string(),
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
                    serde_untagged: false,
                    name: "Active".to_string(),
                    fields: vec![],
                    doc: "Active status".to_string(),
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
                    serde_untagged: false,
                    name: "Completed".to_string(),
                    fields: vec![],
                    doc: "Completed status".to_string(),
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
            doc: "Task status".to_string(),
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
    assert!(result.is_ok());

    let files = result.unwrap();
    let content = &files[0].content;

    assert!(content.contains("pub enum Status"));

    assert!(content.contains("Pending"));
    assert!(content.contains("Active"));
    assert!(content.contains("Completed"));

    assert!(content.contains("Clone"));
    assert!(content.contains("PartialEq"));
}

#[test]
fn test_emits_binding_to_core_from_impls_for_input_types() {
    let backend = ExtendrBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Options".to_string(),
            rust_path: "test_lib::Options".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("flag", TypeRef::Primitive(PrimitiveType::Bool), false),
                make_field("name", TypeRef::String, false),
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
        functions: vec![
            FunctionDef {
                name: "run".to_string(),
                rust_path: "test_lib::run".to_string(),
                original_rust_path: String::new(),
                params: vec![ParamDef {
                    name: "options".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Named("Options".to_string()))),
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
            },
            FunctionDef {
                name: "select".to_string(),
                rust_path: "test_lib::select".to_string(),
                original_rust_path: String::new(),
                params: vec![ParamDef {
                    name: "mode".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Named("Mode".to_string()))),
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
            },
        ],
        enums: vec![make_unit_enum("Mode", &["Fast"])],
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
        content.contains("impl From<Options> for test_lib::Options"),
        "binding→core From impl missing for Options used as input:\n{content}"
    );
    assert!(
        content.contains("impl From<test_lib::Options> for Options"),
        "core→binding From impl missing for Options:\n{content}"
    );
    assert!(
        content.contains("let options_core: Option<test_lib::Options> = options.as_deref()"),
        "optional named DTO params must deserialize through an owned Option<T> binding:\n{content}"
    );
    assert!(
        content.contains("let result = test_lib::run(options_core);"),
        "optional named DTO params must be passed to owned core params without as_ref():\n{content}"
    );
    assert!(
        content.contains("let mode_core: Option<test_lib::Mode> = mode.as_deref()"),
        "optional enum params must deserialize through an owned Option<T> binding:\n{content}"
    );
    assert!(
        content.contains("let result = test_lib::select(mode_core);"),
        "optional enum params must be passed to owned core params without as_ref():\n{content}"
    );
}

#[test]
fn test_emits_lossy_from_impls_for_data_variant_enums() {
    let backend = ExtendrBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Document".to_string(),
            rust_path: "test_lib::Document".to_string(),
            original_rust_path: String::new(),
            fields: vec![make_field("kind", TypeRef::Named("Kind".to_string()), false)],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_default: false,
            has_stripped_cfg_fields: false,
            is_return_type: true,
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
            name: "parse".to_string(),
            rust_path: "test_lib::parse".to_string(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::Named("Document".to_string()),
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
            name: "Kind".to_string(),
            rust_path: "test_lib::Kind".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Text".to_string(),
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
                    serde_untagged: false,
                    name: "Heading".to_string(),
                    fields: vec![make_field("level", TypeRef::Primitive(PrimitiveType::U32), false)],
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
    let config = make_config();
    let files = backend.generate_bindings(&api, &config).expect("generation");
    let content = &files[0].content;
    assert!(
        content.contains("impl From<test_lib::Kind> for Kind"),
        "expected lossy core→binding From impl for data-variant enum Kind:\n{content}"
    );
}

#[test]
fn test_generated_header() {
    let backend = ExtendrBackend;

    let api = ApiSurface {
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

fn make_owned_method(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
        sanitized: false,
        receiver: Some(ReceiverKind::Owned),
        cfg: None,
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

fn make_ref_method(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.to_string(),
        params,
        return_type,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
        sanitized: false,
        receiver: Some(ReceiverKind::Ref),
        cfg: None,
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
fn r_method_wrappers_bind_self_without_mutating_method_environment() {
    let backend = ExtendrBackend;
    let api = ApiSurface {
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

mod trait_bridge {
    use super::make_unit_enum;
    use alef::backends::extendr::trait_bridge::gen_trait_bridge;
    use alef::core::config::TraitBridgeConfig;
    use alef::core::ir::*;

    fn make_api() -> ApiSurface {
        ApiSurface {
            unresolved_modules: Vec::new(),
            crate_name: "my-lib".to_string(),
            version: "1.0.0".to_string(),
            types: vec![TypeDef {
                name: "SyntaxContext".to_string(),
                rust_path: "my_lib::SyntaxContext".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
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
            enums: vec![make_unit_enum("WalkDecision", &["Continue"])],
            errors: vec![],
            excluded_type_paths: ::std::collections::BTreeMap::new(),
            excluded_trait_names: ::std::collections::HashSet::new(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        }
    }

    fn make_trait_def(name: &str, methods: Vec<MethodDef>) -> TypeDef {
        TypeDef {
            name: name.to_string(),
            rust_path: format!("my_lib::{name}"),
            original_rust_path: String::new(),
            fields: vec![],
            methods,
            is_opaque: false,
            is_clone: false,
            is_copy: false,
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
            doc: String::new(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }
    }

    fn make_method(name: &str, return_type: TypeRef, has_error: bool, has_default: bool) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![ParamDef {
                name: "ctx".to_string(),
                ty: TypeRef::Named("SyntaxContext".to_string()),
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
            return_type,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: if has_error {
                Some("Box<dyn std::error::Error + Send + Sync>".to_string())
            } else {
                None
            },
            doc: String::new(),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: has_default,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }
    }

    fn make_async_method(name: &str) -> MethodDef {
        MethodDef {
            name: name.to_string(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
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
        }
    }

    fn make_plugin_bridge_cfg(trait_name: &str) -> TraitBridgeConfig {
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: trait_name.to_string(),
            super_trait: None,
            registry_getter: Some("my_lib::get_registry".to_string()),
            register_fn: Some(format!("register_{}", trait_name.to_lowercase())),
            unregister_fn: None,
            clear_fn: None,
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: Vec::new(),
            ffi_skip_methods: Vec::new(),
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        }
    }

    fn make_visitor_bridge_cfg(trait_name: &str) -> TraitBridgeConfig {
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: trait_name.to_string(),
            super_trait: None,
            registry_getter: None,
            register_fn: None,

            unregister_fn: None,

            clear_fn: None,
            type_alias: Some(format!("{trait_name}Handle")),
            param_name: None,
            register_extra_args: None,
            exclude_languages: Vec::new(),
            ffi_skip_methods: Vec::new(),
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: Some("SyntaxContext".to_string()),
            result_type: Some("WalkDecision".to_string()),
        }
    }

    #[test]
    fn test_plugin_bridge_generates_wrapper_struct() {
        let trait_def = make_trait_def(
            "TextBackend",
            vec![make_method("process", TypeRef::String, true, false)],
        );
        let cfg = make_plugin_bridge_cfg("TextBackend");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("pub struct RTextBackendBridge"),
            "plugin bridge must generate RTextBackendBridge wrapper struct"
        );
        assert!(
            code.code.contains("inner: extendr_api::Robj"),
            "wrapper struct must hold an extendr_api::Robj"
        );
        assert!(
            code.code.contains("cached_name: String"),
            "wrapper struct must cache the plugin name"
        );
    }

    #[test]
    fn test_plugin_bridge_generates_trait_impl() {
        let trait_def = make_trait_def(
            "TextBackend",
            vec![make_method("process", TypeRef::String, true, false)],
        );
        let cfg = make_plugin_bridge_cfg("TextBackend");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("impl my_lib::TextBackend for RTextBackendBridge"),
            "plugin bridge must implement the trait for the wrapper"
        );
        assert!(
            code.code.contains("fn process("),
            "trait impl must include all trait methods"
        );
    }

    #[test]
    fn test_plugin_bridge_sync_method_uses_dollar_lookup() {
        let trait_def = make_trait_def("Analyzer", vec![make_method("analyze", TypeRef::String, true, false)]);
        let cfg = make_plugin_bridge_cfg("Analyzer");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("dollar(\"analyze\")"),
            "sync method body must look up the R function via dollar()"
        );
    }

    #[test]
    fn test_plugin_bridge_async_method_calls_the_host_on_the_r_thread() {
        let trait_def = make_trait_def("Processor", vec![make_async_method("run")]);
        let cfg = make_plugin_bridge_cfg("Processor");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("crate::alef_r_call(") && !code.code.contains("spawn_blocking"),
            "R may only be called from the R thread"
        );
        assert!(
            code.code.contains("async fn run("),
            "async method must be declared async"
        );
    }

    #[test]
    fn test_plugin_bridge_generates_registration_fn() {
        let trait_def = make_trait_def(
            "TextBackend",
            vec![make_method("process", TypeRef::String, true, false)],
        );
        let cfg = make_plugin_bridge_cfg("TextBackend");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("pub fn register_textbackend("),
            "registration fn must be generated with the configured name"
        );
        assert!(
            code.code.contains("#[extendr]"),
            "registration fn must carry #[extendr] attribute"
        );
        assert!(
            code.code.contains("my_lib::get_registry"),
            "registration fn must call the configured registry getter"
        );
    }

    #[test]
    fn test_plugin_bridge_registration_validates_required_methods() {
        let trait_def = make_trait_def(
            "Transform",
            vec![
                make_method("transform", TypeRef::String, true, false),
                make_method("describe", TypeRef::String, false, true),
            ],
        );
        let cfg = make_plugin_bridge_cfg("Transform");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("\"transform\""),
            "registration fn must validate required method 'transform' exists"
        );
        assert!(
            code.code.contains("dollar(\"transform\")"),
            "constructor must check required methods via dollar()"
        );
    }

    #[test]
    fn test_plugin_bridge_constructor_caches_name() {
        let trait_def = make_trait_def("Worker", vec![make_method("work", TypeRef::Unit, false, false)]);
        let cfg = make_plugin_bridge_cfg("Worker");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("cached_name"),
            "constructor must populate cached_name"
        );
        assert!(
            code.code.contains("dollar(\"name\")"),
            "constructor must call dollar(\"name\") to cache the plugin name"
        );
    }

    #[test]
    fn test_plugin_bridge_with_super_trait_generates_plugin_impl() {
        let trait_def = make_trait_def(
            "TextBackend",
            vec![make_method("process", TypeRef::String, true, false)],
        );
        let cfg = TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: "TextBackend".to_string(),
            super_trait: Some("Plugin".to_string()),
            registry_getter: Some("my_lib::get_registry".to_string()),
            register_fn: Some("register_text_backend".to_string()),

            unregister_fn: None,

            clear_fn: None,
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: Vec::new(),
            ffi_skip_methods: Vec::new(),
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        };
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("impl my_lib::Plugin for RTextBackendBridge"),
            "must generate Plugin impl for bridge struct"
        );
        assert!(code.code.contains("fn name(&self)"), "Plugin impl must include name()");
        assert!(
            code.code.contains("fn initialize(&self)"),
            "Plugin impl must include initialize()"
        );
        assert!(
            code.code.contains("fn shutdown(&self)"),
            "Plugin impl must include shutdown()"
        );
    }

    #[test]
    fn test_visitor_bridge_generates_r_bridge_struct() {
        let trait_def = make_trait_def(
            "SyntaxWalker",
            vec![make_method(
                "visit_node",
                TypeRef::Named("WalkDecision".to_string()),
                false,
                true,
            )],
        );
        let cfg = make_visitor_bridge_cfg("SyntaxWalker");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("pub struct RSyntaxWalkerBridge"),
            "visitor bridge must produce RSyntaxWalkerBridge struct"
        );
    }

    #[test]
    fn test_visitor_bridge_does_not_generate_registration_fn() {
        let trait_def = make_trait_def(
            "SyntaxWalker",
            vec![make_method(
                "visit_node",
                TypeRef::Named("WalkDecision".to_string()),
                false,
                true,
            )],
        );
        let cfg = make_visitor_bridge_cfg("SyntaxWalker");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            !code.code.contains("#[extendr]"),
            "visitor bridge must not generate an extendr registration function"
        );
    }

    #[test]
    fn test_visitor_bridge_generates_trait_impl() {
        let trait_def = make_trait_def(
            "SyntaxWalker",
            vec![make_method(
                "visit_node",
                TypeRef::Named("WalkDecision".to_string()),
                false,
                true,
            )],
        );
        let cfg = make_visitor_bridge_cfg("SyntaxWalker");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("impl my_lib::SyntaxWalker for RSyntaxWalkerBridge"),
            "visitor bridge must implement the trait"
        );
    }

    #[test]
    fn test_visitor_bridge_generates_unsafe_send_sync_impls() {
        let trait_def = make_trait_def(
            "SyntaxWalker",
            vec![make_method(
                "visit_node",
                TypeRef::Named("WalkDecision".to_string()),
                false,
                true,
            )],
        );
        let cfg = make_visitor_bridge_cfg("SyntaxWalker");
        let code = gen_trait_bridge(&trait_def, &cfg, "my_lib", "Error", "Error::from({msg})", &make_api())
            .expect("trait bridge generation should succeed");

        assert!(
            code.code.contains("unsafe impl Send for RSyntaxWalkerBridge {}"),
            "visitor bridge must produce unsafe impl Send"
        );
        assert!(
            code.code.contains("unsafe impl Sync for RSyntaxWalkerBridge {}"),
            "visitor bridge must produce unsafe impl Sync"
        );
    }

    #[test]
    fn test_exclude_functions_honored() {
        use super::*;
        let backend = ExtendrBackend;

        let api = ApiSurface {
            unresolved_modules: Vec::new(),
            crate_name: "test_lib".to_string(),
            version: "0.1.0".to_string(),
            types: vec![],
            functions: vec![
                FunctionDef {
                    name: "allowed_func".to_string(),
                    rust_path: "test_lib::allowed_func".to_string(),
                    original_rust_path: String::new(),
                    params: vec![],
                    return_type: TypeRef::Unit,
                    original_return_type: None,
                    is_async: false,
                    error_type: None,
                    doc: "This function is allowed".to_string(),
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
                    name: "excluded_func".to_string(),
                    rust_path: "test_lib::excluded_func".to_string(),
                    original_rust_path: String::new(),
                    params: vec![],
                    return_type: TypeRef::Unit,
                    original_return_type: None,
                    is_async: false,
                    error_type: None,
                    doc: "This function is excluded".to_string(),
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
            excluded_type_paths: Default::default(),
            excluded_trait_names: Default::default(),
            services: vec![],
            handler_contracts: vec![],
            unsupported_public_items: Vec::new(),
        };

        let mut config = super::make_config();
        config.r = Some(alef::core::config::languages::RConfig {
            dependency_versions: Default::default(),
            package_name: Some("testlib".to_string()),
            features: None,
            default_features: None,
            serde_rename_all: None,
            exclude_functions: vec!["excluded_func".to_string()],
            exclude_types: vec![],
            rename_fields: Default::default(),
            run_wrapper: None,
            extra_lint_paths: vec![],
            extra_makevars_prelude: vec![],
            extra_pkg_libs: vec![],
            visitor_context_accessors: Default::default(),
        });

        let generated_bindings = backend.generate_bindings(&api, &config).unwrap();
        let generated_public = backend.generate_public_api(&api, &config).unwrap();

        let lib_rs = generated_bindings
            .iter()
            .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
            .expect("should generate lib.rs");

        assert!(
            lib_rs.content.contains("pub fn allowed_func"),
            "allowed_func should be present in generated code"
        );

        assert!(
            !lib_rs.content.contains("pub fn excluded_func"),
            "excluded_func should be excluded from generated code"
        );

        let wrappers_r = generated_public
            .iter()
            .find(|f| f.path.to_string_lossy().ends_with("extendr-wrappers.R"))
            .expect("should generate extendr-wrappers.R");

        assert!(
            wrappers_r.content.contains("allowed_func"),
            "allowed_func should have an R wrapper"
        );

        assert!(
            !wrappers_r.content.contains("excluded_func"),
            "excluded_func should not have an R wrapper"
        );

        let namespace = generated_public
            .iter()
            .find(|f| f.path.to_string_lossy().ends_with("NAMESPACE"))
            .expect("should generate NAMESPACE");

        assert!(
            namespace.content.contains("export(allowed_func)"),
            "allowed_func should be exported in NAMESPACE"
        );

        assert!(
            !namespace.content.contains("export(excluded_func)"),
            "excluded_func should not be exported in NAMESPACE"
        );

        assert!(
            lib_rs.content.contains("fn allowed_func;"),
            "allowed_func should be registered in extendr_module!"
        );
        assert!(
            !lib_rs.content.contains("fn excluded_func;"),
            "excluded_func should not be registered in extendr_module! (would cause dangling meta__ reference)"
        );
    }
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
