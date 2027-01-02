use alef::backends::kotlin::KotlinBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, ParamDef,
    PrimitiveType, TypeDef, TypeRef,
};

// ---------------------------------------------------------------------------

fn resolved_one(toml: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml).unwrap();
    cfg.resolve().unwrap().remove(0)
}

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

fn make_param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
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
    }
}

fn make_type(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        fields,
        methods: vec![],
        is_opaque: false,
        is_clone: true,

        is_copy: false,
        doc: String::new(),
        cfg: None,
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
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    }
}

fn make_function(name: &str, params: Vec<ParamDef>, return_type: TypeRef, is_async: bool) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        params,
        return_type,
        original_return_type: None,
        is_async,
        doc: String::new(),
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
    }
}

fn make_fallible_function(name: &str, params: Vec<ParamDef>, return_type: TypeRef) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        params,
        return_type,
        original_return_type: None,
        is_async: false,
        doc: String::new(),
        error_type: Some("DemoError".to_string()),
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

/// Build a native-target config with a known FFI prefix.
fn make_native_config(crate_name: &str) -> ResolvedCrateConfig {
    resolved_one(&format!(
        r#"
[workspace]
languages = ["kotlin", "ffi"]

[[crates]]
name = "{crate_name}"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"
header_name = "demo.h"
lib_name = "demo_ffi"

[crates.kotlin]
package = "dev.sample_crate.demo"
target = "native"
"#
    ))
}

/// Native target emits three files: .kt, .def, and build.gradle.kts.
#[test]
fn native_emits_three_files() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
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
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    assert_eq!(files.len(), 3, "expected 3 files (kt, def, gradle): {files:?}");
}

/// Struct fields map to Kotlin data class with camelCase property names.
#[test]
fn native_struct_emits_data_class() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
        version: "0.1.0".into(),
        types: vec![make_type(
            "ParseOptions",
            vec![
                make_field("max_width", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("output_path", TypeRef::Path, false),
            ],
        )],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let kt = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "kt"))
        .unwrap();
    let content = &kt.content;

    assert!(
        content.contains("package dev.sample_crate.demo"),
        "missing package: {content}"
    );
    assert!(
        content.contains("import kotlinx.cinterop.*"),
        "missing cinterop import: {content}"
    );
    assert!(
        content.contains("data class ParseOptions("),
        "missing data class: {content}"
    );
    assert!(
        content.contains("val maxWidth: Int"),
        "missing maxWidth field: {content}"
    );
    assert!(
        content.contains("val outputPath: String"),
        "Path field should be String in native: {content}"
    );
}

/// Regression for #986: a field-level `#[cfg_attr(alef, alef(skip))]` sets `binding_excluded`.
/// When its real type is not in the binding surface the extract sanitizer rewrites it to the
/// `String` placeholder while recording `original_type`; the native data class must omit the
/// field entirely instead of emitting a fabricated `val upstream: String?`.
#[test]
fn native_struct_omits_binding_excluded_field() {
    let mut skipped = make_field("upstream", TypeRef::String, true);
    skipped.binding_excluded = true;
    skipped.sanitized = true;
    skipped.original_type = Some("UpstreamError".to_string());

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
        version: "0.1.0".into(),
        types: vec![make_type(
            "Failure",
            vec![
                make_field("message", TypeRef::String, false),
                skipped,
                make_field("retry_after", TypeRef::Primitive(PrimitiveType::U32), true),
            ],
        )],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let kt = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "kt"))
        .unwrap();
    let content = &kt.content;

    assert!(
        content.contains("val message: String"),
        "non-excluded field must remain: {content}"
    );
    assert!(
        content.contains("val retryAfter: Int?"),
        "non-excluded optional field must remain: {content}"
    );
    assert!(
        !content.contains("upstream") && !content.contains("String?"),
        "binding-excluded field must be omitted entirely, never fabricated as String?: {content}"
    );
}

/// Unit enum emits `enum class` with SCREAMING_SNAKE_CASE variants.
#[test]
fn native_unit_enum_emits_enum_class() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "OutputFormat".to_string(),
            rust_path: "demo::OutputFormat".to_string(),
            original_rust_path: String::new(),
            methods: vec![],
            doc: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Markdown".to_string(),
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
                    name: "PlainText".to_string(),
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
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let kt = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "kt"))
        .unwrap();
    let content = &kt.content;

    assert!(
        content.contains("enum class OutputFormat {"),
        "missing enum class: {content}"
    );
    assert!(content.contains("MARKDOWN"), "missing MARKDOWN variant: {content}");
    assert!(content.contains("PLAIN_TEXT"), "missing PLAIN_TEXT variant: {content}");
}

/// Functions emit memScoped bodies that call the C FFI symbol.
#[test]
fn native_function_uses_mem_scoped() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![make_function(
            "convert_html",
            vec![make_param("input", TypeRef::String)],
            TypeRef::String,
            false,
        )],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let kt = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "kt"))
        .unwrap();
    let content = &kt.content;

    assert!(content.contains("fun convertHtml("), "missing function: {content}");
    assert!(content.contains("memScoped {"), "missing memScoped: {content}");
    // cinterop converts a `String` argument to `const char*` itself.
    assert!(
        content.contains("demo_convert_html(input)"),
        "missing C call: {content}"
    );
}

/// Fallible functions check last_error_code and throw on failure.
#[test]
fn native_fallible_function_checks_error_code() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![make_fallible_function(
            "parse_document",
            vec![make_param("source", TypeRef::String)],
            TypeRef::String,
        )],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "DemoError".to_string(),
            rust_path: "demo::DemoError".to_string(),
            original_rust_path: String::new(),
            doc: String::new(),
            variants: vec![ErrorVariant {
                doc_hidden: false,
                name: "ParseFailed".to_string(),
                error_code: None,
                is_unit: true,
                is_tuple: false,
                fields: vec![],
                message_template: None,
                has_source: false,
                has_from: false,
                is_transparent: false,
                doc: String::new(),
            }],
            methods: vec![],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let kt = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "kt"))
        .unwrap();
    let content = &kt.content;

    assert!(
        content.contains("demo_last_error_code()"),
        "missing error code check: {content}"
    );
    assert!(content.contains("throw RuntimeException("), "missing throw: {content}");
    assert!(
        content.contains("demo_last_error_context()"),
        "missing error context: {content}"
    );
}

/// .def file references the correct header, prefix, and library name.
#[test]
fn native_def_file_has_correct_fields() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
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
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let def = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "def"))
        .unwrap();
    let content = &def.content;

    assert!(
        content.contains("headers = demo.h"),
        "missing header in .def: {content}"
    );
    assert!(
        content.contains("headerFilter = demo.h"),
        "missing headerFilter in .def: {content}"
    );
    assert!(content.contains("-ldemo_ffi"), "missing linker flag in .def: {content}");
}

/// .kt file is emitted under packages/kotlin-native/src/nativeMain/kotlin/<package>/.
#[test]
fn native_kt_file_is_at_correct_path() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-crate".into(),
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
    let config = make_native_config("my-crate");
    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let kt = files
        .iter()
        .find(|f| f.path.extension().is_some_and(|e| e == "kt"))
        .unwrap();
    let path_str = kt.path.to_string_lossy().replace('\\', "/");

    assert!(
        path_str.contains("packages/kotlin-native/src/nativeMain/kotlin"),
        "wrong path for .kt file: {path_str}"
    );
    assert!(
        path_str.contains("dev/sample_crate/demo"),
        "package path missing from .kt file path: {path_str}"
    );
    assert!(
        path_str.ends_with("MyCrate.kt"),
        "wrong filename for .kt file: {path_str}"
    );
}
