use super::super::FfiBackend;
use super::common::*;

#[test]
fn emitted_code_blocks_preserve_newline_after_safety_comments() {
    let first = crate::backends::ffi::template_env::render(
        "emitted_code_block.jinja",
        crate::alef_context! { content => "// SAFETY: the pointer was validated." },
    );
    let second = crate::backends::ffi::template_env::render(
        "emitted_code_block.jinja",
        crate::alef_context! { content => "unsafe { consume(); }" },
    );
    let source = format!("fn boundary() {{\n{first}{second}}}\n");

    assert!(source.contains("validated.\nunsafe"), "{source}");
    syn::parse_file(&source).expect("a safety comment must not absorb the following unsafe block");
}
use crate::core::backend::Backend;
use crate::core::ir::*;

#[test]
fn ffi_result_errors_use_stable_variant_taxonomy_codes() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"
"#,
    );
    let error = ErrorDef {
        exception_base: None,
        name: "RequestError".to_string(),
        rust_path: "sample_lib::RequestError".to_string(),
        variants: vec![
            ErrorVariant {
                error_code: Some(100),
                name: "InvalidInput".to_string(),
                is_unit: true,
                ..ErrorVariant::default()
            },
            ErrorVariant {
                error_code: Some(101),
                name: "Unavailable".to_string(),
                is_tuple: true,
                ..ErrorVariant::default()
            },
            ErrorVariant {
                error_code: None,
                name: "Legacy".to_string(),
                is_unit: true,
                ..ErrorVariant::default()
            },
        ],
        original_rust_path: String::new(),
        doc: String::new(),
        methods: Vec::new(),
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: VersionAnnotation::default(),
    };
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        errors: vec![
            error,
            ErrorDef {
                exception_base: None,
                name: "StorageError".to_string(),
                rust_path: "sample_lib::StorageError".to_string(),
                variants: vec![ErrorVariant {
                    error_code: Some(102),
                    name: "Unavailable".to_string(),
                    is_unit: true,
                    ..ErrorVariant::default()
                }],
                original_rust_path: String::new(),
                doc: String::new(),
                methods: Vec::new(),
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: VersionAnnotation::default(),
            },
        ],
        functions: vec![FunctionDef {
            name: "execute".to_string(),
            rust_path: "sample_lib::execute".to_string(),
            return_type: TypeRef::Unit,
            error_type: Some("RequestError".to_string()),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };
    let codes = api.error_taxonomy();

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();

    assert!(lib.content.contains("pub enum AlefFfiErrorCode"));
    assert!(lib.content.contains("SampleErrorCodeNone = 0"));
    assert!(lib.content.contains("SampleErrorCodeConversion = 1"));
    assert!(lib.content.contains("SampleErrorCodeUnknown = 2"));
    assert!(lib.content.contains("SampleErrorCodePanic = 3"));
    assert!(lib.content.contains("SampleErrorCodeInvalidHandle = 4"));
    assert!(lib.content.contains("SampleErrorCodeCancelled = 5"));
    assert!(lib.content.contains("SampleErrorCodeInvalidArgument = 6"));
    assert!(lib.content.contains("SampleErrorCodeInvalidJson = 7"));
    assert!(lib.content.contains("SampleLibRequestErrorUnavailable = 101"));
    assert!(lib.content.contains("SampleLibStorageErrorUnavailable = 102"));
    assert!(lib.content.contains("sample_lib::RequestError::InvalidInput =>"));
    assert!(lib.content.contains("sample_lib::RequestError::Unavailable(..) =>"));
    assert!(
        lib.content
            .contains("sample_lib::RequestError::Legacy => ALEF_FFI_UNKNOWN_ERROR")
    );
    assert!(lib.content.contains("_ => ALEF_FFI_UNKNOWN_ERROR"));
    assert!(lib.content.contains("set_last_error_from(&e, &e.to_string())"));
    assert!(
        lib.content.contains(
            "set_last_error(alef_ffi_error_code(error), message);\n    alef_ffi_capture_error_fields(error);"
        ),
        "the typed-error setter must derive the code and capture the introspection fields together"
    );
    for taxonomy in codes {
        assert!(lib.content.contains(&format!("= {}", taxonomy.code)));
    }
}

/// cbindgen copies enum member identifiers into the C header verbatim, and C enum
/// members live in the global namespace. A bare member therefore collides with
/// platform headers — X11 defines `None` as `0L` — and with a second alef-generated
/// library linked into the same translation unit. ~keep
#[test]
fn ffi_error_enum_members_are_namespaced_for_the_c_global_scope() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"
"#,
    );
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        errors: vec![ErrorDef {
            exception_base: None,
            name: "Error".to_string(),
            rust_path: "sample_lib::error::Error".to_string(),
            variants: vec![ErrorVariant {
                error_code: Some(100),
                name: "NotFound".to_string(),
                is_unit: true,
                ..ErrorVariant::default()
            }],
            original_rust_path: String::new(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: VersionAnnotation::default(),
        }],
        functions: vec![FunctionDef {
            name: "execute".to_string(),
            rust_path: "sample_lib::execute".to_string(),
            return_type: TypeRef::Unit,
            error_type: Some("Error".to_string()),
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();
    let body = lib
        .content
        .split_once("pub enum AlefFfiErrorCode {")
        .expect("the generated crate must declare the error enum")
        .1
        .split_once('}')
        .expect("the error enum must be terminated")
        .0;

    let members: Vec<&str> = body
        .lines()
        .filter_map(|line| line.split_once('=').map(|(member, _)| member.trim()))
        .collect();
    assert_eq!(
        members.len(),
        9,
        "expected eight built-ins plus one taxonomy member: {members:?}"
    );
    for member in &members {
        assert!(
            member.starts_with("SampleErrorCode") || member.starts_with("SampleLib"),
            "member `{member}` is not namespaced and would collide in C's global scope"
        );
    }

    assert!(members.contains(&"SampleLibErrorNotFound"), "{members:?}");
}

#[test]
fn ffi_rejects_duplicate_and_reserved_domain_error_codes() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]
[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]
[crates.ffi]
prefix = "sample"
"#,
    );
    let make_api = |codes: [u32; 2]| ApiSurface {
        errors: vec![ErrorDef {
            exception_base: None,
            name: "RequestError".to_string(),
            rust_path: "sample_lib::RequestError".to_string(),
            variants: codes
                .into_iter()
                .enumerate()
                .map(|(index, code)| ErrorVariant {
                    error_code: Some(code),
                    name: format!("Variant{index}"),
                    is_unit: true,
                    ..ErrorVariant::default()
                })
                .collect(),
            original_rust_path: String::new(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: VersionAnnotation::default(),
        }],
        ..ApiSurface::default()
    };

    let duplicate = FfiBackend
        .generate_bindings(&make_api([100, 100]), &config)
        .unwrap_err();
    assert!(
        duplicate
            .to_string()
            .contains("sample_lib::RequestError::Variant1 duplicates")
    );
    let reserved = FfiBackend.generate_bindings(&make_api([2, 100]), &config).unwrap_err();
    assert!(
        reserved
            .to_string()
            .contains("sample_lib::RequestError::Variant0 is outside the domain range")
    );
}

#[test]
fn cbindgen_maps_feature_gates_to_header_macros() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"
"#,
    );
    let mut api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        ..ApiSurface::default()
    };
    api.functions.push(FunctionDef {
        name: "render".to_string(),
        rust_path: "sample_lib::render".to_string(),
        cfg: Some(r#"all(feature = "document-render", feature = "native")"#.to_string()),
        ..FunctionDef::default()
    });

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let cbindgen = files.iter().find(|file| file.path.ends_with("cbindgen.toml")).unwrap();

    // cbindgen's `[defines]` key matcher (`DefineKey::load` in cbindgen's
    // `ir::cfg`) splits the key on `=` and only trims whitespace — it never
    // strips quotes. The value must therefore be the bare feature name
    // (matching cbindgen's own documented `"feature = serde" = "DEFINE_SERDE"`
    // example), not a quoted string: a quoted value never equals the unquoted
    // `cfg_value` cbindgen extracts from a parsed `#[cfg(feature = "...")]`
    // attribute via `LitStr::value()`, so the mapping silently fails to match
    // and the item is emitted with no `#if` guard at all. ~keep
    assert!(
        cbindgen
            .content
            .contains(r#""feature = document-render" = "SAMPLE_FEATURE_DOCUMENT_RENDER""#)
    );
    assert!(
        cbindgen
            .content
            .contains(r#""feature = native" = "SAMPLE_FEATURE_NATIVE""#)
    );
    assert!(
        !cbindgen.content.contains('\\'),
        "cbindgen.toml [defines] keys must not carry escaped quotes, got:\n{}",
        cbindgen.content
    );
}

#[test]
fn ffi_omits_free_bytes_without_an_out_param_producer() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"
"#,
    );
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![FunctionDef {
            name: "render".to_string(),
            rust_path: "sample_lib::render".to_string(),
            return_type: TypeRef::String,
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    };

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();

    assert!(!lib.content.contains("fn sample_free_bytes("));
}

#[test]
fn ffi_entrypoints_clear_stale_errors_but_error_accessors_preserve_them() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sample"
"#,
    );
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        ..ApiSurface::default()
    };

    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|file| file.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("fn catch_ffi_panic<T>(fallback: T, body: impl FnOnce() -> T) -> T {\n    clear_last_error();")
    );
    assert!(
        lib.content
            .contains("catch_ffi_panic_preserving_error(ALEF_FFI_PANIC_ERROR, || LAST_ERROR_CODE.with_borrow")
    );
    assert!(
        lib.content
            .contains("catch_ffi_panic_preserving_error(std::ptr::null(), || LAST_ERROR_CONTEXT.with_borrow")
    );
}

/// Regression: `catch_ffi_panic`/`catch_ffi_panic_preserving_error` unconditionally stamped
/// the generic panic marker on its `Err` branch, clobbering a more specific error a body may
/// have already reported via `set_last_error`/`set_handle_error` moments before an unrelated
/// panic later in the same call. Compiles and runs the emitted `last_error.jinja` module
/// standalone to prove the specific error now survives, while an unmarked panic still gets
/// the generic marker (the guard must not suppress it unconditionally). ~keep
#[test]
fn catch_ffi_panic_preserves_a_more_specific_error_set_before_an_unrelated_panic() {
    let module = crate::backends::ffi::template_env::render(
        "last_error.jinja",
        crate::alef_context! {
            prefix => "sample",
            builtin_prefix => "",
            error_code_impls => Vec::<String>::new(),
            has_error_code_impls => false,
            taxonomy => Vec::<String>::new(),
            no_error_code => 0,
            conversion_error_code => 1,
            unknown_error_code => 2,
            panic_error_code => 3,
            invalid_handle_error_code => 4,
            cancelled_error_code => 5,
            invalid_argument_error_code => 6,
            invalid_json_error_code => 7,
        },
    );

    let source = format!(
        r#"
use std::cell::RefCell;
use std::ffi::{{c_char, CString}};

{module}

fn main() {{
    std::panic::set_hook(Box::new(|_| {{}}));

    let result = catch_ffi_panic(0, || {{
        set_last_error(7, "a specific domain error");
        panic!("unrelated internal bug");
    }});
    assert_eq!(result, 0);
    assert_eq!(
        LAST_ERROR_CODE.with_borrow(|c| *c),
        7,
        "the specific error code must survive the panic"
    );
    let ctx = LAST_ERROR_CONTEXT.with_borrow(std::clone::Clone::clone);
    assert_eq!(
        ctx.as_deref().map(|s| s.to_str().unwrap()),
        Some("a specific domain error"),
        "the specific error message must survive the panic"
    );

    let result = catch_ffi_panic(0, || {{
        panic!("no prior error was recorded");
    }});
    assert_eq!(result, 0);
    assert_eq!(
        LAST_ERROR_CODE.with_borrow(|c| *c),
        3,
        "an unmarked panic must still be reported via the generic panic marker"
    );
}}
"#
    );

    let directory = tempfile::tempdir().expect("temporary directory");
    let source_path = directory.path().join("catch_ffi_panic_preserving_error.rs");
    let binary_path = directory.path().join("catch-ffi-panic-preserving-error-test");
    std::fs::write(&source_path, &source).expect("write compile harness");
    let compile = std::process::Command::new("rustc")
        .current_dir(directory.path())
        .args(["--edition=2024", "-o"])
        .arg(&binary_path)
        .arg(&source_path)
        .output()
        .expect("run rustc");
    assert!(
        compile.status.success(),
        "{}\n---source---\n{source}",
        String::from_utf8_lossy(&compile.stderr)
    );
    let run = std::process::Command::new(&binary_path)
        .current_dir(directory.path())
        .output()
        .expect("run compiled harness");
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn test_legacy_visitor_callbacks_use_configured_function_signature() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "doc"
visitor_callbacks = true

[[crates.trait_bridges]]
trait_name = "HtmlVisitor"
type_alias = "RenderHandle"
param_name = "renderer"
context_type = "NodeContext"
result_type = "VisitResult"
"#,
    );
    let mut api = visitor_api();
    api.types.push(TypeDef {
        name: "RenderSettings".to_string(),
        rust_path: "my_lib::RenderSettings".to_string(),
        fields: vec![],
        is_clone: true,
        ..TypeDef::default()
    });
    api.types.push(TypeDef {
        name: "RenderedDocument".to_string(),
        rust_path: "my_lib::RenderedDocument".to_string(),
        fields: vec![],
        is_clone: true,
        is_return_type: true,
        ..TypeDef::default()
    });
    api.functions.push(FunctionDef {
        name: "render_document".to_string(),
        rust_path: "my_lib::render_document".to_string(),
        original_rust_path: String::new(),
        params: vec![
            ParamDef {
                name: "source".to_string(),
                ty: TypeRef::String,
                is_ref: false,
                ..ParamDef::default()
            },
            ParamDef {
                name: "settings".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::Named("RenderSettings".to_string()))),
                optional: true,
                ..ParamDef::default()
            },
            ParamDef {
                name: "renderer".to_string(),
                ty: TypeRef::Named("RenderHandle".to_string()),
                optional: true,
                ..ParamDef::default()
            },
        ],
        return_type: TypeRef::Named("RenderedDocument".to_string()),
        original_return_type: None,
        is_async: false,
        error_type: Some("RenderError".to_string()),
        doc: String::new(),
        cfg: None,
        sanitized: true,
        return_sanitized: false,
        returns_ref: false,
        returns_cow: false,
        return_newtype_wrapper: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    });
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content
            .contains("#![allow(unsafe_op_in_unsafe_fn, unsafe_attr_outside_unsafe)]"),
        "generated FFI crate must contain implementation-only unsafe lints"
    );
    assert!(lib.content.contains("fn doc_render_document("));
    assert!(lib.content.contains("fn doc_render_document_with_visitor("));
    // Parameters and results are handles, as on every other export.
    assert!(lib.content.contains("settings: AlefHandle"));
    assert!(!lib.content.contains("*const my_lib::RenderSettings"));
    assert!(!lib.content.contains("*mut my_lib::RenderedDocument"));
    assert!(
        lib.content
            .contains("match my_lib::render_document(source_rs, settings_rs, None)")
    );
    assert!(
        lib.content
            .contains("match my_lib::render_document(source_rs, settings_rs, visitor_handle)")
    );
    assert!(!lib.content.contains("my_lib::convert("));
    assert!(
        !lib.content.contains("ConversionOptions") && !lib.content.contains("ConversionResult"),
        "legacy visitor callback path must not assume conversion-shaped names"
    );
}

/// Fix 1 regression test: `type_ref_to_rust_type` must use the configured `core_import`
/// for `TypeRef::Named` variants, not a hard-coded `"sample_core"` prefix.
///
/// When a crate uses `core_import = "my_custom_lib"`, generated Vec/Map turbofish type
/// annotations that reference Named types must use `my_custom_lib::TypeName`, not
/// `sample_core::TypeName`.
#[test]
fn test_core_import_parameterization_uses_configured_import_not_hardcoded_sample_crate() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "my-custom-lib"
sources = ["src/lib.rs"]
core_import = "my_custom_lib"
"#,
    );
    let api = sample_api();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        !lib.content.contains("sample_crate::"),
        "generated code must not hard-code 'sample_crate::' when core_import is 'my_custom_lib'; got:\n{}",
        &lib.content[..lib.content.len().min(2000)]
    );
    assert!(
        lib.content.contains("my_custom_lib::"),
        "generated code must use the configured core_import 'my_custom_lib::' as a type qualifier"
    );
}

/// Fix 2 regression test: functions returning `Result<Vec<u8>>` must use the out-param
/// convention (i32 return + out_ptr/out_len/out_cap parameters) and the module must
/// include a companion `{prefix}_free_bytes` function.
#[test]
fn test_bytes_result_return_uses_out_params_and_emits_free_bytes() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "render_page".to_string(),
            rust_path: "my_lib::render_page".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "page_index".to_string(),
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
                core_wrapper: crate::core::ir::CoreWrapper::None,
            }],
            return_type: TypeRef::Bytes,
            original_return_type: None,
            is_async: false,
            error_type: Some("MyError".to_string()),
            doc: "Render a page to PNG bytes.".to_string(),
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
    let config = sample_config();
    let backend = FfiBackend;

    let files = backend.generate_bindings(&api, &config).unwrap();
    let lib = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    assert!(
        lib.content.contains("out_ptr: *mut *mut u8"),
        "Result<Vec<u8>> function must have out_ptr out-param"
    );
    assert!(
        lib.content.contains("out_len: *mut usize"),
        "Result<Vec<u8>> function must have out_len out-param"
    );
    assert!(
        lib.content.contains("out_cap: *mut usize"),
        "Result<Vec<u8>> function must have out_cap out-param"
    );
    assert!(
        lib.content.contains("fn my_lib_render_page("),
        "function must be emitted with the correct FFI name"
    );
    assert!(
        lib.content.contains("into_boxed_slice()"),
        "Result<Vec<u8>> success arm must transfer a boxed slice"
    );
    assert!(
        lib.content.contains("fn my_lib_free_bytes("),
        "module must include my_lib_free_bytes companion function"
    );
    assert!(
        lib.content.contains("Box::<[u8]>::from_raw(slice)"),
        "free_bytes must reconstruct and drop the boxed slice"
    );
    assert!(
        lib.content.contains("if len != cap"),
        "free_bytes must reject modified allocation metadata"
    );
}
