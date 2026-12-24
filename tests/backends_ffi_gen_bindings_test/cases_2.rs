use super::*;

#[test]
fn test_error_and_clear_paths_preserve_export_specific_return_lengths() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.output]
ffi = "crates/mylib-ffi/src/"
"#,
    );

    let api = make_empty_api();
    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let code = &lib_rs.content;

    let set_error = code
        .split("fn set_last_error(code: i32, message: &str) {")
        .nth(1)
        .and_then(|s| s.split("\n}").next())
        .expect("set_last_error body");
    assert!(
        !set_error.contains("LAST_RETURN_LENGTHS"),
        "set_last_error must not erase unrelated export-specific lengths: {set_error}"
    );

    let clear_error = code
        .split("fn clear_last_error() {")
        .nth(1)
        .and_then(|s| s.split("\n}").next())
        .expect("clear_last_error body");
    assert!(
        !clear_error.contains("LAST_RETURN_LENGTHS"),
        "clear_last_error must not erase unrelated export-specific lengths: {clear_error}"
    );
}

/// A type declared in [workspace.opaque_types] must have its _new() and _free()
/// FFI functions emitted, even though it is not defined in the API surface.
/// This enables return values like `fn get_language() -> Language` to work.
/// Regression: alef 0.23.0 excluded all opaque_types from FFI emission, causing
/// cgo compilation to fail with "could not determine what C.language_free refers to".
#[test]
fn test_opaque_type_configured_in_workspace_emits_ffi_allocators() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]
opaque_types = { Language = "mylib::Language" }

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.output]
ffi = "crates/mylib-ffi/src/"
"#,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "mylib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Language".to_string(),
            rust_path: "mylib::Language".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
            is_clone: false,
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
            name: "get_language".to_string(),
            rust_path: "mylib::get_language".to_string(),
            original_rust_path: String::new(),
            params: vec![make_param("name", TypeRef::String, true)],
            return_type: TypeRef::Named("Language".to_string()),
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

    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let code = &lib_rs.content;

    assert!(
        code.contains("pub unsafe extern \"C\" fn ml_get_language("),
        "ml_get_language function must be emitted; got:\n{code}"
    );

    assert!(
        code.contains("pub unsafe extern \"C\" fn ml_language_free("),
        "opaque type Language must emit ml_language_free() for cgo compatibility; got:\n{code}"
    );
}

#[test]
fn test_opaque_type_filter_simple_newtype_not_excluded() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]
opaque_types = { Language = "mylib::Language" }

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.output]
ffi = "crates/mylib-ffi/src/"
"#,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "mylib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Language".to_string(),
            rust_path: "mylib::Language".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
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
            doc: "Simple opaque language type".to_string(),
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

    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let code = &lib_rs.content;

    assert!(
        code.contains("pub unsafe extern \"C\" fn ml_language_free("),
        "opaque type Language must emit ml_language_free() for simple newtype opaque (no generics in path)"
    );
}

#[test]
fn test_opaque_type_filter_generic_path_excluded() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]
opaque_types = { Handler = "std::sync::Arc<std::sync::Mutex<dyn mylib::Handler>>" }

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.output]
ffi = "crates/mylib-ffi/src/"
"#,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "mylib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Handler".to_string(),
            rust_path: "mylib::Handler".to_string(),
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
            doc: "Generic opaque handler type".to_string(),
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

    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let code = &lib_rs.content;

    assert!(
        !code.contains("pub unsafe extern \"C\" fn ml_handler_free("),
        "opaque type Handler must NOT emit ml_handler_free() for generic-path opaque (contains '<')"
    );
}

/// A stack overflow inside a Tokio worker thread aborts the process with SIGBUS instead of
/// raising a catchable panic. `get_ffi_runtime()` must build its worker threads with an
/// explicit, generous stack size rather than tokio's ~2 MB default — regression coverage for
/// a defect where the shared FFI runtime helper used `Runtime::new()` (default stack) and a
/// deep extraction future overflowed it.
#[test]
fn ffi_shared_runtime_builds_with_explicit_worker_stack_size() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "ml"

[crates.output]
ffi = "crates/mylib-ffi/src/"
"#,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "mylib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "extract_bytes".to_string(),
            rust_path: "mylib::extract_bytes".to_string(),
            original_rust_path: String::new(),
            params: vec![make_param("data", TypeRef::String, true)],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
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

    let backend = FfiBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let code = &lib_rs.content;

    assert!(
        code.contains("fn get_ffi_runtime() -> &'static tokio::runtime::Runtime"),
        "an async free function must trigger emission of the shared FFI runtime helper"
    );
    assert!(
        code.contains("const FFI_RUNTIME_STACK_SIZE_BYTES: usize = 16 * 1024 * 1024;"),
        "the worker stack size must be a named constant, not a bare magic number"
    );
    assert!(
        code.contains("tokio::runtime::Builder::new_multi_thread()"),
        "the shared runtime must be built via the multi-thread builder, not Runtime::new()"
    );
    assert!(
        code.contains(".thread_stack_size(FFI_RUNTIME_STACK_SIZE_BYTES)"),
        "the builder must set an explicit worker thread stack size"
    );
    assert!(
        !code.contains("tokio::runtime::Runtime::new()"),
        "the generated crate must not construct a runtime with tokio's default (undersized) stack"
    );
}
