use super::super::FfiBackend;
use super::common::*;
use crate::core::backend::Backend;
use crate::core::ir::*;

#[test]
fn test_generates_lib_rs() {
    let mut api = sample_api();
    // The type's own `from_json` provides the symbol the serde constructor would.
    api.types[0].methods.push(MethodDef {
        name: "from_json".into(),
        is_static: true,
        params: vec![ParamDef {
            name: "json".into(),
            ty: TypeRef::String,
            ..ParamDef::default()
        }],
        return_type: TypeRef::Named("Config".into()),
        ..MethodDef::default()
    });
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    assert!(files.iter().any(|f| f.path.ends_with("lib.rs")));

    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    assert!(lib.content.contains("extern \"C\""));
    assert!(lib.content.contains("my_lib_last_error_code"));
    assert_eq!(lib.content.matches("fn my_lib_config_from_json(").count(), 1);
    assert!(lib.content.contains("my_lib_config_free"));
    assert!(lib.content.contains("my_lib_config_timeout"));
    assert!(lib.content.contains("my_lib_config_name"));
    assert!(lib.content.contains("my_lib_free_string"));
    assert!(lib.content.contains("my_lib_version"));
    assert!(lib.content.contains("my_lib_extract"));
    assert!(lib.content.contains("my_lib_output_format_from_i32"));
    assert!(lib.content.contains("my_lib_output_format_from_str"));
    assert_exported_functions_are_panic_guarded(&lib.content);
}

/// Build an `ApiSurface` whose only function returns the unit-variant enum
/// `Color` (`has_serde: true`) by pointer. Used to exercise emission of
/// `_to_string` accessors alongside `_free` / `_to_json`.
fn enum_return_api() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "current_color".to_string(),
            rust_path: "my_lib::current_color".to_string(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::Named("Color".to_string()),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: "Currently selected color.".to_string(),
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
            serde_deny_unknown_fields: false,
            serde_variant_field_aliases: Default::default(),
            serde_variant_write_only_fields: Default::default(),
            is_non_exhaustive: false,
            name: "Color".to_string(),
            rust_path: "my_lib::Color".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Red".to_string(),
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
                    name: "Green".to_string(),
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
            doc: "Colors.".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: true,
            has_default: false,
            serde_content: None,
            serde_tag: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            is_clone: false,
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

#[test]
fn test_emits_enum_to_string_for_scalar_handle_return_enum() {
    let api = enum_return_api();
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("my_lib_color_free"),
        "expected my_lib_color_free in emitted lib.rs"
    );
    assert!(
        lib.content.contains("my_lib_color_to_json"),
        "expected my_lib_color_to_json in emitted lib.rs"
    );

    assert!(
        lib.content
            .contains("pub unsafe extern \"C\" fn my_lib_color_to_string("),
        "expected pub unsafe extern \"C\" fn my_lib_color_to_string in emitted lib.rs"
    );
    assert!(
        lib.content.contains("fn my_lib_color_to_string(handle: AlefHandle)"),
        "to_string should accept the same scalar AlefHandle my_lib_current_color returns, not a Color pointer"
    );
    assert!(
        lib.content.contains("-> *mut c_char"),
        "to_string should return *mut c_char"
    );
    assert!(
        lib.content.contains("serde_json::to_value(val)"),
        "to_string should use serde_json::to_value"
    );
    assert!(
        lib.content.contains(".as_str()"),
        "to_string should call .as_str() to strip JSON quotes"
    );
    assert_exported_functions_are_panic_guarded(&lib.content);
}

#[test]
fn test_omits_enum_to_string_when_enum_not_returned() {
    let api = sample_api();
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        !lib.content.contains("my_lib_output_format_to_string"),
        "expected NO my_lib_output_format_to_string when enum is not returned by pointer"
    );
    assert!(
        !lib.content.contains("my_lib_output_format_free"),
        "expected NO my_lib_output_format_free when enum is not returned by pointer"
    );
}

#[test]
fn test_generates_cbindgen_toml() {
    let api = sample_api();
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let cbindgen = files.iter().find(|f| f.path.ends_with("cbindgen.toml")).unwrap();
    assert!(cbindgen.content.contains("MY_LIB_H"));
    assert!(cbindgen.content.contains("language = \"C\""));
    assert!(cbindgen.content.contains("style = \"both\""));
    assert!(
        cbindgen.content.contains("include = [\"AlefFfiErrorCode\"]"),
        "the public error enum must remain reachable to cbindgen"
    );
}

#[test]
fn test_cbindgen_toml_omits_excluded_forward_declarations() {
    let mut api = sample_api();

    let mut hidden_config = api.types[0].clone();
    hidden_config.name = "HiddenConfig".to_string();
    hidden_config.rust_path = "my_lib::HiddenConfig".to_string();
    hidden_config.doc = "Hidden config.".to_string();
    api.types.push(hidden_config);

    let mut binding_excluded_config = api.types[0].clone();
    binding_excluded_config.name = "BindingExcludedConfig".to_string();
    binding_excluded_config.rust_path = "my_lib::BindingExcludedConfig".to_string();
    binding_excluded_config.binding_excluded = true;
    binding_excluded_config.binding_exclusion_reason = Some("alef skip".to_string());
    api.types.push(binding_excluded_config);

    let mut hidden_enum = api.enums[0].clone();
    hidden_enum.name = "HiddenEnum".to_string();
    hidden_enum.rust_path = "my_lib::HiddenEnum".to_string();
    hidden_enum.doc = "Hidden enum.".to_string();
    api.enums.push(hidden_enum);

    let mut binding_excluded_enum = api.enums[0].clone();
    binding_excluded_enum.name = "BindingExcludedEnum".to_string();
    binding_excluded_enum.rust_path = "my_lib::BindingExcludedEnum".to_string();
    binding_excluded_enum.binding_excluded = true;
    binding_excluded_enum.binding_exclusion_reason = Some("alef skip".to_string());
    api.enums.push(binding_excluded_enum);

    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
exclude_types = ["HiddenConfig", "HiddenEnum"]
"#,
    );
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let cbindgen = files.iter().find(|f| f.path.ends_with("cbindgen.toml")).unwrap();

    assert!(cbindgen.content.contains("typedef struct MY_LIBConfig MY_LIBConfig;"));
    assert!(
        cbindgen
            .content
            .contains("typedef struct MY_LIBOutputFormat MY_LIBOutputFormat;")
    );
    assert!(!cbindgen.content.contains("MY_LIBHiddenConfig"));
    assert!(!cbindgen.content.contains("MY_LIBHiddenEnum"));
    assert!(!cbindgen.content.contains("MY_LIBBindingExcludedConfig"));
    assert!(!cbindgen.content.contains("MY_LIBBindingExcludedEnum"));
}

#[test]
fn test_cbindgen_toml_forward_declares_service_owner() {
    let mut api = sample_api();
    let mut owner_type = api.types[0].clone();
    owner_type.name = "App".to_string();
    owner_type.rust_path = "my_lib::App".to_string();
    owner_type.binding_excluded = true;
    owner_type.is_opaque = true;
    owner_type.fields = vec![];
    api.types.push(owner_type);
    api.services.push(ServiceDef {
        name: "App".to_string(),
        rust_path: "my_lib::App".to_string(),
        constructor: MethodDef {
            name: "new".to_string(),
            ..Default::default()
        },
        configurators: vec![],
        registrations: vec![],
        entrypoints: vec![],
        doc: "Application builder.".to_string(),
        cfg: None,
    });

    let config = sample_config();
    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let cbindgen = files.iter().find(|f| f.path.ends_with("cbindgen.toml")).unwrap();

    assert!(
        cbindgen.content.contains("typedef struct MY_LIBApp MY_LIBApp;"),
        "cbindgen.toml must forward-declare the service owner referenced as the opaque `inner` pointer, got:\n{}",
        cbindgen.content
    );
}

#[test]
fn test_cbindgen_toml_keeps_live_type_with_excluded_path_duplicate() {
    let mut api = sample_api();
    api.excluded_type_paths
        .insert("Config".to_string(), "my_lib::cfg_gated_stub::Config".to_string());

    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let cbindgen = files.iter().find(|f| f.path.ends_with("cbindgen.toml")).unwrap();

    assert!(
        cbindgen.content.contains("typedef struct MY_LIBConfig MY_LIBConfig;"),
        "live binding DTO must still be forward-declared when a skipped cfg duplicate exists, got:\n{}",
        cbindgen.content
    );
    assert!(
        !cbindgen.content.contains(r#"exclude = ["Config"]"#),
        "live binding DTO must not be added to cbindgen export excludes, got:\n{}",
        cbindgen.content
    );
}

#[test]
fn test_cbindgen_toml_honors_ffi_exclude_types() {
    let mut api = sample_api();
    api.types.push(TypeDef {
        name: "HiddenOptions".to_string(),
        rust_path: "my_lib::internal::HiddenOptions".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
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
        doc: "Rust-only helper options.".to_string(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    });
    api.enums.push(EnumDef {
        serde_deny_unknown_fields: false,
        serde_variant_field_aliases: Default::default(),
        serde_variant_write_only_fields: Default::default(),
        is_non_exhaustive: false,
        name: "HiddenStatus".to_string(),
        rust_path: "my_lib::internal::HiddenStatus".to_string(),
        original_rust_path: String::new(),
        variants: vec![],
        methods: vec![],
        doc: "Rust-only helper status.".to_string(),
        has_serde: true,
        cfg: None,
        is_copy: false,
        has_default: false,
        serde_content: None,
        serde_tag: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        is_clone: false,
    });
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "my_lib"
exclude_types = ["HiddenOptions", "my_lib::internal::HiddenStatus"]
"#,
    );
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let cbindgen = files.iter().find(|f| f.path.ends_with("cbindgen.toml")).unwrap();

    assert!(
        cbindgen
            .content
            .contains(r#"exclude = ["HiddenOptions", "HiddenStatus"]"#),
        "expected cbindgen export excludes for bare type names, got:\n{}",
        cbindgen.content
    );
    assert!(
        !cbindgen
            .content
            .contains("typedef struct MY_LIBHiddenOptions MY_LIBHiddenOptions;"),
        "excluded struct must not be forward-declared, got:\n{}",
        cbindgen.content
    );
    assert!(
        !cbindgen
            .content
            .contains("typedef struct MY_LIBHiddenStatus MY_LIBHiddenStatus;"),
        "excluded enum must not be forward-declared, got:\n{}",
        cbindgen.content
    );
}

#[test]
fn split_byte_factory_transfers_native_payload_before_serializing_metadata() {
    let mut api = sample_api();
    let typ = &mut api.types[0];
    typ.has_serde = true;
    typ.fields.push(FieldDef {
        name: "payload".into(),
        ty: TypeRef::Bytes,
        optional: true,
        ..Default::default()
    });
    let bytes = ParamDef {
        name: "bytes".into(),
        ty: TypeRef::Bytes,
        ..Default::default()
    };
    typ.methods.extend([
        MethodDef {
            name: "from_bytes".into(),
            is_static: true,
            params: vec![bytes.clone()],
            return_type: TypeRef::Named(typ.name.clone()),
            ..Default::default()
        },
        MethodDef {
            name: "from_json_with_bytes".into(),
            is_static: true,
            params: vec![
                bytes,
                ParamDef {
                    name: "metadata_json".into(),
                    ty: TypeRef::String,
                    ..Default::default()
                },
            ],
            return_type: TypeRef::Named(typ.name.clone()),
            error_type: Some("Error".into()),
            ..Default::default()
        },
    ]);

    let config = sample_config();
    let generate = |api: &ApiSurface| {
        FfiBackend
            .generate_bindings(api, &config)
            .unwrap()
            .into_iter()
            .find(|file| file.path.ends_with("lib.rs"))
            .unwrap()
            .content
    };
    let source = generate(&api);
    let split = source
        .split("fn my_lib_config_alef_take_factory_bytes(")
        .nth(1)
        .unwrap();
    let split = split.split("#[unsafe(no_mangle)]").next().unwrap();
    assert!(split.find("*handle = 0").unwrap() < split.find("value.payload.take()").unwrap());
    assert!(split.find("value.payload.take()").unwrap() < split.find("serde_json::to_vec(&value)").unwrap());
    assert!(split.contains("Box::into_raw(bytes)"));
    assert!(source.contains("fn my_lib_config_from_bytes("));
    assert!(source.contains("fn my_lib_config_to_json("));
    assert!(source.contains("fn my_lib_free_bytes("));

    api.functions.push(FunctionDef {
        name: "config_alef_take_factory_bytes".into(),
        ..Default::default()
    });
    let source = generate(&api);
    assert_eq!(source.matches("fn my_lib_config_alef_take_factory_bytes(").count(), 1);
    assert!(!source.contains("value.payload.take()"));

    api.functions.last_mut().unwrap().name = "free_bytes".into();
    let source = generate(&api);
    assert_eq!(source.matches("fn my_lib_free_bytes(").count(), 1);
    assert!(!source.contains("fn my_lib_config_alef_take_factory_bytes("));

    api.functions.pop();
    let payload = api.types[0].fields.iter_mut().find(|field| field.name == "payload");
    payload.expect("payload field").core_wrapper = CoreWrapper::Bytes;
    let source = generate(&api);
    assert!(source.contains("fn my_lib_config_alef_take_factory_bytes("));
    assert!(source.contains("value.payload.take().map(Vec::<u8>::from)"));
}
