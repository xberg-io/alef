use super::*;

#[test]
fn cargo_toml_does_not_include_anyhow_with_trait_bridges() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "extract_text",
            vec![make_param("data", TypeRef::Bytes)],
            TypeRef::String,
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("OcrBackend");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        !cargo.contains("anyhow"),
        "Cargo.toml must not list anyhow even with trait bridges (lib.rs never uses it); got:\n{cargo}"
    );
    assert!(
        cargo.contains("tokio"),
        "Cargo.toml must list tokio for trait bridges: {cargo}"
    );
    assert!(
        cargo.contains("async-trait"),
        "Cargo.toml must list async-trait for trait bridges: {cargo}"
    );
}

#[test]
fn cargo_toml_does_not_include_serde_json() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let cargo = find_file(&files, "packages/dart/rust/Cargo.toml").expect("Cargo.toml not found");

    assert!(
        !cargo.contains("serde_json"),
        "Cargo.toml must not list serde_json (unused dep); got:\n{cargo}"
    );
}

/// When a function name appears in `[crates.dart].stub_methods`, the generated
/// bridge fn body must be replaced with `unimplemented!()` rather than attempting
/// argument conversion. The function signature (params + return type) must still
/// be emitted so the FRB codegen can see the function.
#[test]
fn lib_rs_stub_methods_emits_unimplemented_body() {
    let toml = r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.dart]
stub_methods = ["process_bytes_batch"]
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = cfg.resolve().expect("test config must resolve").remove(0);

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![
            FunctionDef {
                name: "process_bytes_batch".into(),
                rust_path: "demo::process_bytes_batch".into(),
                original_rust_path: String::new(),
                params: vec![make_param("items", TypeRef::Vec(Box::new(TypeRef::Bytes)))],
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
            },
            FunctionDef {
                name: "greet".into(),
                rust_path: "demo::greet".into(),
                original_rust_path: String::new(),
                params: vec![make_param("name", TypeRef::String)],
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
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("pub fn process_bytes_batch"),
        "stub fn must still be emitted: {lib}"
    );
    assert!(
        lib.contains("unimplemented!"),
        "stub fn body must contain unimplemented!(): {lib}"
    );
    assert!(
        !lib.contains("demo::process_bytes_batch("),
        "stub fn must NOT call the core fn: {lib}"
    );

    assert!(lib.contains("pub fn greet"), "non-stub fn must still be emitted: {lib}");
    assert!(lib.contains("demo::greet("), "non-stub fn must call core fn: {lib}");
}

/// Opaque method param: `Named` with `is_ref = true` must borrow the converted value
/// so the core method signature `fn process(&self, config: &ProcessConfig)` is satisfied.
#[test]
fn opaque_method_named_param_with_is_ref_passes_by_reference() {
    let mut config_param = make_param("config", TypeRef::Named("ProcessConfig".to_string()));
    config_param.is_ref = true;

    let mut process = make_method(
        "process",
        vec![config_param],
        TypeRef::Named("ProcessResult".to_string()),
        false,
    );
    process.error_type = Some("Error".to_string());

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![
            make_type("ProcessConfig", vec![make_field("language", TypeRef::String, false)]),
            make_type("ProcessResult", vec![make_field("output", TypeRef::String, false)]),
            make_opaque_type("LanguageRegistry", vec![process]),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("transmute::<&ProcessConfig, &demo::ProcessConfig>(&config)"),
        "is_ref Named param must be passed by reference (transmute &ref) to the core call: {lib}"
    );
    assert!(
        !lib.contains("transmute::<ProcessConfig, demo::ProcessConfig>(config)"),
        "is_ref Named param must NOT be passed by owned transmute: {lib}"
    );
}

/// A struct field that is `sanitized: true` with `ty: TypeRef::String` and `core_wrapper:
/// CoreWrapper::Cow` (i.e. a `Cow<'static, str>` field sanitized because the type resolver
/// resolved `str` → `Named("str")` before sanitize_unknown_types replaced it with `String`) must
/// emit `v.<field>.into()` in the `From<Mirror> for Core` impl — NOT `Default::default()`.
///
/// Regression test for: `ProcessConfig::language` silently dropped converting mirror to core.
#[test]
fn sanitized_string_cow_field_roundtrips_in_from_mirror_to_core_impl() {
    let mut language_field = make_field("language", TypeRef::String, false);
    language_field.sanitized = true;
    language_field.core_wrapper = CoreWrapper::Cow;

    let config_type = TypeDef {
        name: "ProcessConfig".to_string(),
        rust_path: "demo_crate::ProcessConfig".to_string(),
        original_rust_path: String::new(),
        fields: vec![language_field],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        doc: String::new(),
        cfg: None,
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
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let process_fn = FunctionDef {
        name: "process".to_string(),
        params: vec![make_param("config", TypeRef::Named("ProcessConfig".to_string()))],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        error_type: None,
        doc: String::new(),
        sanitized: false,
        return_sanitized: false,
        rust_path: "demo_crate::process".to_string(),
        original_rust_path: String::new(),
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![config_type],
        functions: vec![process_fn],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("language: v.language.into()"),
        "sanitized String+Cow field must emit v.language.into() in From<Mirror> for Core, got:\n{lib}"
    );
    assert!(
        !lib.contains("language: Default::default()"),
        "sanitized String+Cow field must NOT emit Default::default() for language:\n{lib}"
    );
}

/// Opaque method param: `Vec<String>` with `is_ref = true` must be bridged to `&[&str]`
/// (collect to `Vec<&str>` then auto-coerce at the call site).
#[test]
fn opaque_method_vec_string_param_with_is_ref_bridges_to_str_slice() {
    let mut names_param = make_param("names", TypeRef::Vec(Box::new(TypeRef::String)));
    names_param.is_ref = true;
    names_param.vec_inner_is_ref = true;

    let ensure = make_method("ensure_languages", vec![names_param], TypeRef::Unit, false);
    let mut ensure_with_error = ensure;
    ensure_with_error.error_type = Some("Error".to_string());

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![make_opaque_type("DownloadManager", vec![ensure_with_error])],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("names.iter().map(|s| s.as_str()).collect::<Vec<_>>()"),
        "is_ref Vec<String> param must be bridged to &[&str] via iter().map(as_str).collect: {lib}"
    );
    assert!(
        !lib.contains("ensure_languages(names)"),
        "is_ref Vec<String> param must not be passed as raw Vec<String>: {lib}"
    );
}

/// A field that is sanitized down to `TypeRef::String` because its real core type is
/// not in the API surface (e.g. `Option<BoundingBox>` mirrored as `Option<String>`,
/// `core_wrapper = None`) must use `Default::default()` in the From<Mirror> for Core
/// impl. Only the `core_wrapper == Cow` case is safely round-trippable via `.into()`,
/// because that's the genuine `Cow<'static, str>`-extracted-as-String case.
#[test]
fn sanitized_string_non_cow_field_falls_back_to_default_in_from_mirror_to_core_impl() {
    let mut bounding_box_field = make_field("bounding_box", TypeRef::String, true);
    bounding_box_field.sanitized = true;
    bounding_box_field.core_wrapper = CoreWrapper::None;

    let annotation_type = TypeDef {
        name: "PdfAnnotation".to_string(),
        rust_path: "demo_crate::PdfAnnotation".to_string(),
        original_rust_path: String::new(),
        fields: vec![bounding_box_field],
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        doc: String::new(),
        cfg: None,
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
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let process_fn = FunctionDef {
        name: "process".to_string(),
        params: vec![make_param("annotation", TypeRef::Named("PdfAnnotation".to_string()))],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: false,
        error_type: None,
        doc: String::new(),
        sanitized: false,
        return_sanitized: false,
        rust_path: "demo_crate::process".to_string(),
        original_rust_path: String::new(),
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![annotation_type],
        functions: vec![process_fn],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("bounding_box: Default::default()"),
        "sanitized String field with core_wrapper=None must emit Default::default(): {lib}"
    );
    assert!(
        !lib.contains("bounding_box: v.bounding_box.map(Into::into)"),
        "sanitized String field with core_wrapper=None must NOT emit .map(Into::into): {lib}"
    );
    assert!(
        !lib.contains("bounding_box: v.bounding_box.into()"),
        "sanitized String field with core_wrapper=None must NOT emit .into(): {lib}"
    );
}

#[test]
fn mirror_struct_field_with_rustdoc_emits_triple_slash_above_field() {
    let mut ty = make_type(
        "Article",
        vec![make_field_with_doc(
            "title",
            TypeRef::String,
            false,
            "Headline of the article.",
        )],
    );
    ty.doc = String::new();

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![ty],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("    /// Headline of the article.\n    pub title:"),
        "field rustdoc must sit directly above its `pub title:` line: {lib}"
    );
}

#[test]
fn mirror_struct_with_rustdoc_emits_triple_slash_above_attribute() {
    let mut ty = make_type("Article", vec![make_field("title", TypeRef::String, false)]);
    ty.doc = "Top-level news article.\nUsed by the article extractor.".to_string();

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![ty],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("/// Top-level news article.\n/// Used by the article extractor.\n#[frb(mirror(Article))]"),
        "type-level rustdoc must precede #[frb(mirror(...))] attribute, one line per source line: {lib}"
    );
}

#[test]
fn mirror_struct_without_rustdoc_omits_doc_comments() {
    let ty = make_type("Plain", vec![make_field("value", TypeRef::String, false)]);

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![ty],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    let mirror_start = lib.find("#[frb(mirror(Plain))]").expect("mirror attr missing");
    let mirror_end = lib[mirror_start..].find('}').unwrap() + mirror_start;
    let mirror_block = &lib[mirror_start..mirror_end];
    assert!(
        !mirror_block.contains("///"),
        "Plain mirror block must contain no `///` lines when no rustdoc is present: {mirror_block}"
    );
}

#[test]
fn mirror_enum_unit_variants_emit_rustdoc_per_variant() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "AssetCategory".into(),
            rust_path: "demo::AssetCategory".into(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Document".into(),
                    fields: vec![],
                    doc: "PDF, Word, and similar document files.".to_string(),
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
                    name: "Image".into(),
                    fields: vec![],
                    doc: "Raster or vector image files.".to_string(),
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
            doc: "Classification of downloaded assets.".to_string(),
            cfg: None,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("/// Classification of downloaded assets.\n#[frb(mirror(AssetCategory), unignore)]"),
        "enum-level rustdoc must precede #[frb(mirror(AssetCategory))]: {lib}"
    );
    assert!(
        lib.contains("    /// PDF, Word, and similar document files.\n    Document,"),
        "unit-variant rustdoc must sit directly above the variant: {lib}"
    );
    assert!(
        lib.contains("    /// Raster or vector image files.\n    Image,"),
        "unit-variant rustdoc must sit directly above the variant: {lib}"
    );
}

#[test]
fn mirror_enum_data_variant_field_emits_rustdoc() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "AuthConfig".into(),
            rust_path: "demo::AuthConfig".into(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Bearer".into(),
                fields: vec![make_field_with_doc(
                    "token",
                    TypeRef::String,
                    false,
                    "OAuth bearer token.",
                )],
                doc: "Bearer-token authentication.".to_string(),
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
            doc: String::new(),
            cfg: None,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("    /// Bearer-token authentication.\n    Bearer {"),
        "data-variant rustdoc must sit directly above the variant header: {lib}"
    );
    assert!(
        lib.contains("        /// OAuth bearer token.\n        token:"),
        "data-variant field rustdoc must sit directly above the field: {lib}"
    );
}

#[test]
fn mirror_multi_line_rustdoc_emits_one_triple_slash_per_line() {
    let mut ty = make_type("MultiDoc", vec![make_field("v", TypeRef::String, false)]);
    ty.doc = "First line.\n\nSecond line after a blank.".to_string();

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![ty],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("/// First line.\n///\n/// Second line after a blank.\n#[frb(mirror(MultiDoc))]"),
        "blank lines in rustdoc must round-trip as `///` (no trailing space): {lib}"
    );
}

/// An opaque wrapper whose core re-export is gated out on the Android x86_64
/// emulator (via `not(all(target_os = "android", target_arch = "x86_64"))`)
/// must still emit the wrapper on that triple: the core crate provides a
/// crate-root stub there, and FRB's `frb_generated.rs` references the wrapper
/// (`crate::LlmBackend`) unconditionally. Inheriting the exclusion verbatim
/// made the wrapper vanish on Android x86_64 → `E0433`/`E0412`.
#[test]
fn opaque_wrapper_cfg_widens_to_include_android_x86_64() {
    let new_method = make_method("new", vec![], TypeRef::Unit, false);
    let mut llm = make_opaque_type("LlmBackend", vec![new_method]);
    llm.cfg = Some(
        r#"all(feature = "ner-llm", not(target_arch = "wasm32"), not(all(target_os = "android", target_arch = "x86_64")))"#
            .to_string(),
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![llm],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        !lib.contains(r#"not(all(target_os = "android", target_arch = "x86_64"))"#),
        "opaque wrapper cfg must drop the android-x86_64 exclusion so the wrapper \
         exists on that triple (core provides a stub there), got:\n{lib}"
    );
    assert!(
        lib.contains(r#"#[cfg(all(feature = "ner-llm", not(target_arch = "wasm32")))]"#),
        "widened wrapper cfg must keep the feature and wasm32 gates, got:\n{lib}"
    );
    assert!(
        lib.contains("#[frb(opaque)]"),
        "wrapper struct must still be emitted: {lib}"
    );
}
