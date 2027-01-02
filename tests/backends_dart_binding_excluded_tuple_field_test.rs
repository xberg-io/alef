use alef::backends::dart::DartBackend;
use alef::core::backend::Backend;
use alef::core::config::{ResolvedCrateConfig, new_config::NewAlefConfig};
use alef::core::ir::{ApiSurface, CoreWrapper, ErrorDef, ErrorVariant, FieldDef, MethodDef, TypeRef};

fn make_binding_excluded_field(name: &str, ty: TypeRef) -> FieldDef {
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
        binding_excluded: true,
        binding_exclusion_reason: Some("type does not support bindings".to_string()),
        original_type: None,
        ..Default::default()
    }
}

fn make_api_with_binding_excluded_error() -> ApiSurface {
    ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "DemoError".to_string(),
            rust_path: "demo::DemoError".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "UnitVariant".to_string(),
                    error_code: None,
                    message_template: Some("unit variant".to_string()),
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: "Unit variant for testing.".to_string(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "TupleWithExcludedField".to_string(),
                    error_code: None,
                    message_template: Some("tuple with excluded field".to_string()),
                    fields: vec![make_binding_excluded_field(
                        "",
                        TypeRef::Named("serde_json::Error".to_string()),
                    )],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: false,
                    is_tuple: true,
                    doc: "Tuple variant with a binding-excluded field.".to_string(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "StructWithExcludedField".to_string(),
                    error_code: None,
                    message_template: Some("struct with excluded field".to_string()),
                    fields: vec![make_binding_excluded_field(
                        "error",
                        TypeRef::Named("serde_json::Error".to_string()),
                    )],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: false,
                    is_tuple: false,
                    doc: "Struct variant with binding-excluded fields.".to_string(),
                },
            ],
            doc: "Error enum with binding-excluded fields.".to_string(),
            methods: vec![MethodDef {
                name: "message".to_string(),
                params: vec![],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: "Get the error message.".to_string(),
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
            }],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    }
}

fn make_basic_config() -> ResolvedCrateConfig {
    let toml = r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]
version_from = "/nonexistent/Cargo.toml"
"#;
    let cfg: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

#[test]
fn snapshot_binding_excluded_tuple_field_generates_unreachable() {
    let api = make_api_with_binding_excluded_error();
    let config = make_basic_config();
    let files = DartBackend.generate_bindings(&api, &config).unwrap();

    let rust_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("lib.rs"))
        .expect("should have generated a lib.rs file");

    let content = &rust_file.content;

    assert!(
        content.contains("unreachable!(\"variant with binding-excluded fields cannot be constructed on dart side\")"),
        "Expected unreachable!() for tuple variant with binding-excluded field, but got:\n{}",
        content
    );

    let lines: Vec<&str> = content.lines().collect();
    let mut in_tuple_variant_arm = false;
    for (i, line) in lines.iter().enumerate() {
        if line.contains("TupleWithExcludedField") && line.contains("=>") {
            in_tuple_variant_arm = true;
        }
        if in_tuple_variant_arm && line.contains("Default::default()") {
            panic!(
                "Found Default::default() in TupleWithExcludedField arm at line {}: {}",
                i + 1,
                line
            );
        }
        if in_tuple_variant_arm && line.trim().ends_with(",") {
            in_tuple_variant_arm = false;
        }
    }

    in_tuple_variant_arm = false;
    for (i, line) in lines.iter().enumerate() {
        if line.contains("StructWithExcludedField") && line.contains("=>") {
            in_tuple_variant_arm = true;
        }
        if in_tuple_variant_arm && line.contains("Default::default()") {
            panic!(
                "Found Default::default() in StructWithExcludedField arm at line {}: {}",
                i + 1,
                line
            );
        }
        if in_tuple_variant_arm && line.trim().ends_with(",") {
            in_tuple_variant_arm = false;
        }
    }
}
