use super::super::FfiBackend;
use super::common::{resolved_one, sample_api, sample_config};
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, TypeDef, TypeRef};
use std::collections::HashMap;
use syn::visit::Visit;

fn generated_lib(api: &ApiSurface) -> String {
    let content = FfiBackend
        .generate_bindings(api, &sample_config())
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .unwrap()
        .content;
    syn::parse_file(&content).expect("generated FFI runtime must be valid Rust");
    content
}

fn generated_export_block<'a>(content: &'a str, function_name: &str) -> &'a str {
    let signature = format!("fn {function_name}(");
    let signature_start = content.find(&signature).unwrap();
    let block_start = content[..signature_start]
        .rfind("\n\n")
        .map_or(signature_start, |offset| offset + 2);
    let tail = &content[block_start..];
    let signature_offset = tail.find(&signature).unwrap();
    let open = signature_offset
        + tail[signature_offset..]
            .find('{')
            .unwrap_or_else(|| panic!("{function_name} must have a body"));
    let mut depth = 0i32;
    for (offset, ch) in tail[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &tail[..open + offset + 1];
                }
            }
            _ => {}
        }
    }
    panic!("{function_name} body must close; got:\n{tail}");
}

fn conversion_region<'a>(block: &'a str, export: &str) -> &'a str {
    let footer_marker = "Ok(value) => value,";
    let (conversion, _) = block
        .split_once(footer_marker)
        .unwrap_or_else(|| panic!("{export} must end with the panic footer marker `{footer_marker}`; got:\n{block}"));
    conversion
}

fn assert_no_discarded_conversion_error(block: &str, export: &str) {
    assert!(
        !conversion_region(block, export).contains("Err(_) =>"),
        "{export} must not discard conversion errors; got:\n{block}"
    );
}

fn assert_nul_conversion_error(block: &str, export: &str) {
    let message = format!("\"{export}: return value contains an interior NUL byte at position {{}}\"");
    assert!(
        block.contains(&message),
        "{export} must name the export and include the NUL position; got:\n{block}"
    );
    assert!(
        block.contains("error.nul_position()"),
        "{export} must pass the NUL error's position to the message; got:\n{block}"
    );
}

fn assert_json_serialization_conversion_error(block: &str, export: &str) {
    let message = format!("\"{export}: failed to serialize return value as JSON: {{}}\"");
    assert!(
        block.contains(&message),
        "{export} must name the export in the JSON serialization error; got:\n{block}"
    );
    let message_start = block.find(&message).unwrap();
    let tail = &block[message_start..];
    let end = tail.find("std::ptr::null_mut()").unwrap();
    assert!(
        tail[..end].contains("error"),
        "{export} must include the serde_json error in the serialization failure message; got:\n{block}"
    );
}

#[test]
fn string_return_lengths_are_isolated_by_export() {
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![
            FunctionDef {
                name: "short_value".to_string(),
                rust_path: "sample_lib::short_value".to_string(),
                return_type: TypeRef::String,
                ..FunctionDef::default()
            },
            FunctionDef {
                name: "long_value".to_string(),
                rust_path: "sample_lib::long_value".to_string(),
                return_type: TypeRef::String,
                ..FunctionDef::default()
            },
        ],
        ..ApiSurface::default()
    };
    let lib = generated_lib(&api);

    assert!(lib.contains("LAST_RETURN_LENGTHS"));
    assert!(!lib.contains("static LAST_RETURN_LEN:"));
    assert!(lib.contains("set_last_return_len(\"my_lib_short_value\", 0);"));
    assert!(lib.contains("set_last_return_len(\"my_lib_long_value\", 0);"));
    assert!(lib.contains("last_return_len(\"my_lib_short_value\")"));
    assert!(lib.contains("last_return_len(\"my_lib_long_value\")"));
    let short_export = generated_export_block(&lib, "my_lib_short_value");
    assert!(
        short_export.find("catch_unwind").unwrap() < short_export.find("set_last_return_len").unwrap(),
        "return-length storage may allocate and must remain inside the panic boundary"
    );
}

#[test]
fn c_string_return_nul_conversion_failure_sets_conversion_error_with_position() {
    let function = |name: &str, return_type: TypeRef| FunctionDef {
        name: name.to_string(),
        rust_path: format!("sample_lib::{name}"),
        return_type,
        ..FunctionDef::default()
    };
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![
            function("render_string", TypeRef::String),
            function("render_char", TypeRef::Char),
            function("render_path", TypeRef::Path),
            function("render_optional", TypeRef::Optional(Box::new(TypeRef::String))),
        ],
        ..ApiSurface::default()
    };
    let lib = generated_lib(&api);

    for export in [
        "my_lib_render_string",
        "my_lib_render_char",
        "my_lib_render_path",
        "my_lib_render_optional",
    ] {
        let block = generated_export_block(&lib, export);
        assert_eq!(
            block.matches("set_last_error(").count(),
            1,
            "{export} must report a NUL conversion failure; got:\n{block}"
        );
        assert_eq!(
            block.matches("ALEF_FFI_CONVERSION_ERROR").count(),
            1,
            "{export} must use the conversion error code; got:\n{block}"
        );
        let message = format!("\"{export}: return value contains an interior NUL byte at position {{}}\"");
        assert!(
            block.contains(&message),
            "{export} must name the function and include the NUL position; got:\n{block}"
        );
        assert!(
            block.contains("error.nul_position()"),
            "{export} must pass the NUL error's position to the message; got:\n{block}"
        );
        assert_no_discarded_conversion_error(block, export);
    }
}

#[test]
fn json_return_conversion_failures_set_conversion_error_for_nul_and_serialization() {
    let function = |name: &str, return_type: TypeRef| FunctionDef {
        name: name.to_string(),
        rust_path: format!("sample_lib::{name}"),
        return_type,
        ..FunctionDef::default()
    };
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        functions: vec![
            function("render_json", TypeRef::Json),
            function("render_vec", TypeRef::Vec(Box::new(TypeRef::String))),
            function(
                "render_map",
                TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
            ),
        ],
        ..ApiSurface::default()
    };
    let lib = generated_lib(&api);

    for export in ["my_lib_render_json", "my_lib_render_vec", "my_lib_render_map"] {
        let block = generated_export_block(&lib, export);
        assert_eq!(
            block.matches("set_last_error(").count(),
            2,
            "{export} must report both NUL and JSON serialization failures; got:\n{block}"
        );
        assert_eq!(
            block.matches("ALEF_FFI_CONVERSION_ERROR").count(),
            2,
            "{export} must use the conversion error code for both failures; got:\n{block}"
        );
        let nul_message = format!("\"{export}: return value contains an interior NUL byte at position {{}}\"");
        assert!(
            block.contains(&nul_message),
            "{export} must name the function and include the NUL position; got:\n{block}"
        );
        assert!(
            block.contains("error.nul_position()"),
            "{export} must pass the NUL error's position to the message; got:\n{block}"
        );
        let serialization_message = format!("\"{export}: failed to serialize return value as JSON: {{}}\"");
        assert!(
            block.contains(&serialization_message),
            "{export} must name the function in the JSON serialization error; got:\n{block}"
        );
        let serialization_start = block.find(&serialization_message).unwrap();
        let serialization_tail = &block[serialization_start..];
        let serialization_end = serialization_tail.find("std::ptr::null_mut()").unwrap();
        assert!(
            serialization_tail[..serialization_end].contains("error,"),
            "{export} must include the serde_json error in the serialization failure message; got:\n{block}"
        );
        assert_no_discarded_conversion_error(block, export);
    }
}

#[test]
fn method_return_conversion_errors_name_export_and_include_details() {
    let method = |name: &str, return_type: TypeRef, error_type: Option<&str>| MethodDef {
        name: name.to_string(),
        return_type,
        error_type: error_type.map(str::to_string),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
        ..MethodDef::default()
    };
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Widget".to_string(),
            rust_path: "sample_lib::Widget".to_string(),
            methods: vec![
                method("render_text", TypeRef::String, None),
                method("render_json", TypeRef::Json, None),
                method("try_render_text", TypeRef::String, Some("WidgetError")),
                method("try_render_json", TypeRef::Json, Some("WidgetError")),
            ],
            is_opaque: true,
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };
    let lib = generated_lib(&api);

    for export in ["my_lib_widget_render_text", "my_lib_widget_try_render_text"] {
        let block = generated_export_block(&lib, export);
        assert_eq!(
            block.matches("ALEF_FFI_CONVERSION_ERROR").count(),
            1,
            "{export} must report a NUL conversion failure; got:\n{block}"
        );
        assert_nul_conversion_error(block, export);
    }
    for export in ["my_lib_widget_render_json", "my_lib_widget_try_render_json"] {
        let block = generated_export_block(&lib, export);
        assert_eq!(
            block.matches("ALEF_FFI_CONVERSION_ERROR").count(),
            2,
            "{export} must report both NUL and JSON serialization failures; got:\n{block}"
        );
        assert_nul_conversion_error(block, export);
        assert_json_serialization_conversion_error(block, export);
    }
}

#[test]
fn field_accessor_conversion_errors_name_accessor_and_include_details() {
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "Record".to_string(),
            rust_path: "sample_lib::Record".to_string(),
            fields: vec![
                FieldDef {
                    name: "title".to_string(),
                    ty: TypeRef::String,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "payload".to_string(),
                    ty: TypeRef::Json,
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "optional_tag".to_string(),
                    ty: TypeRef::String,
                    optional: true,
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };
    let lib = generated_lib(&api);

    for export in ["my_lib_record_title", "my_lib_record_optional_tag"] {
        let block = generated_export_block(&lib, export);
        assert_eq!(
            block.matches("ALEF_FFI_CONVERSION_ERROR").count(),
            1,
            "{export} must report a NUL conversion failure; got:\n{block}"
        );
        assert_nul_conversion_error(block, export);
        assert_no_discarded_conversion_error(block, export);
    }
    let export = "my_lib_record_payload";
    let block = generated_export_block(&lib, export);
    assert_eq!(
        block.matches("ALEF_FFI_CONVERSION_ERROR").count(),
        2,
        "{export} must report both NUL and JSON serialization failures; got:\n{block}"
    );
    assert_nul_conversion_error(block, export);
    assert_json_serialization_conversion_error(block, export);
    assert_no_discarded_conversion_error(block, export);
}

#[test]
fn feature_gated_opaque_lifecycle_exports_are_symmetric() {
    let gated_type = TypeDef {
        name: "DownloadManager".to_string(),
        rust_path: "sample_lib::DownloadManager".to_string(),
        methods: vec![MethodDef {
            name: "new".to_string(),
            return_type: TypeRef::Named("DownloadManager".to_string()),
            is_static: true,
            ..MethodDef::default()
        }],
        is_opaque: true,
        cfg: Some(r#"feature = "download""#.to_string()),
        ..TypeDef::default()
    };
    let api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![gated_type],
        ..ApiSurface::default()
    };
    let lib = generated_lib(&api);

    let constructor = generated_export_block(&lib, "my_lib_download_manager_new");
    let destructor = generated_export_block(&lib, "my_lib_download_manager_free");
    assert!(constructor.contains("#[cfg(feature = \"download\")]"));
    assert!(destructor.contains("#[cfg(feature = \"download\")]"));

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
    let files = FfiBackend.generate_bindings(&api, &config).unwrap();
    let cbindgen = files.iter().find(|file| file.path.ends_with("cbindgen.toml")).unwrap();
    // Unquoted value: cbindgen's `[defines]` key matcher splits on `=` and only
    // trims whitespace, so a quoted value here never matches the unquoted
    // `cfg_value` cbindgen reads from `#[cfg(feature = "download")]` via
    // `LitStr::value()` — see the note in `cbindgen_feature_defines`. ~keep
    assert!(
        cbindgen
            .content
            .contains(r#""feature = download" = "SAMPLE_FEATURE_DOWNLOAD""#)
    );
}

#[test]
fn field_accessor_reports_conversion_errors_and_documents_ownership() {
    let lib = generated_lib(&sample_api());
    let accessor = generated_export_block(&lib, "my_lib_config_name");

    assert!(accessor.contains("catch_ffi_panic"));
    assert!(accessor.contains("ALEF_FFI_CONVERSION_ERROR"));
    assert_nul_conversion_error(accessor, "my_lib_config_name");
    assert_no_discarded_conversion_error(accessor, "my_lib_config_name");
    assert!(accessor.contains("A non-null returned pointer is owned by the caller."));
    assert!(accessor.contains("It must be freed with `my_lib_free_string`."));

    let named_api = ApiSurface {
        crate_name: "sample-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![
            TypeDef {
                name: "Metrics".to_string(),
                rust_path: "sample_lib::Metrics".to_string(),
                is_clone: true,
                ..TypeDef::default()
            },
            TypeDef {
                name: "ProcessResult".to_string(),
                rust_path: "sample_lib::ProcessResult".to_string(),
                fields: vec![FieldDef {
                    name: "metrics".to_string(),
                    ty: TypeRef::Named("Metrics".to_string()),
                    ..FieldDef::default()
                }],
                ..TypeDef::default()
            },
        ],
        ..ApiSurface::default()
    };
    let named_lib = generated_lib(&named_api);
    let named_accessor = generated_export_block(&named_lib, "my_lib_process_result_metrics");
    assert!(named_accessor.contains("A non-null returned handle is owned by the caller."));
    assert!(named_accessor.contains("It must be freed with `my_lib_metrics_free`."));
}

#[test]
fn go_header_destination_escapes_the_composed_rust_path() {
    let build = super::super::helpers::gen_build_rs(
        "sample.h",
        "libsample_ffi",
        "crates/sample-ffi",
        Some("packages/go/evil\"; panic!(\"pwned\"); //"),
        "sample",
        &HashMap::new(),
        None,
    )
    .expect("valid build.rs paths");
    let syntax = syn::parse_file(&build).expect("generated build.rs remains valid Rust");
    let mut visitor = GeneratedBuildVisitor::default();
    visitor.visit_file(&syntax);
    assert!(
        visitor
            .string_literals
            .contains(&"../../packages/go/evil\"; panic!(\"pwned\"); /include/sample.h".to_string()),
        "generated string literals: {:?}",
        visitor.string_literals
    );
    assert_eq!(
        visitor.panic_macros, 0,
        "payload must remain data, never executable syntax"
    );
}

#[test]
fn go_header_destination_is_relative_to_ffi_crate_root() {
    let build = super::super::helpers::gen_build_rs(
        "sample.h",
        "libsample_ffi",
        "native/ffi/deep",
        Some("packages/go"),
        "sample",
        &HashMap::new(),
        None,
    )
    .expect("valid build.rs paths");
    assert!(
        build.contains(r#"Path::new("../../../packages/go/include/sample.h")"#),
        "{build}"
    );
}

#[test]
fn go_header_destination_rejects_non_relative_output() {
    let error = super::super::helpers::gen_build_rs(
        "sample.h",
        "libsample_ffi",
        "crates/sample-ffi",
        Some("C:tmp/go"),
        "sample",
        &HashMap::new(),
        None,
    )
    .expect_err("drive-relative output must be rejected");
    assert!(
        error.to_string().contains("repository-relative POSIX path"),
        "unexpected error: {error:#}"
    );
}

#[derive(Default)]
struct GeneratedBuildVisitor {
    string_literals: Vec<String>,
    panic_macros: usize,
}

impl<'ast> Visit<'ast> for GeneratedBuildVisitor {
    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.string_literals.push(literal.value());
    }

    fn visit_expr_macro(&mut self, expression: &'ast syn::ExprMacro) {
        if expression.mac.path.is_ident("panic") {
            self.panic_macros += 1;
        }
        syn::visit::visit_expr_macro(self, expression);
    }
}
