use ahash::AHashSet;

use super::shared::{to_screaming_snake, to_snake_case, variant_display_message};
use super::*;
use crate::core::ir::{ErrorDef, ErrorVariant};

use crate::core::ir::{CoreWrapper, FieldDef, PrimitiveType, TypeRef};

#[path = "tests/duration_methods.rs"]
mod duration_methods;
#[path = "tests/native_methods.rs"]
mod native_methods;
#[path = "tests/php_attributes.rs"]
mod php_attributes;
#[path = "tests/python_attributes.rs"]
mod python_attributes;
#[path = "tests/shared_classes.rs"]
mod shared_classes;

/// Helper to create a tuple-style field (e.g. `_0: String`).
fn tuple_field(index: usize) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: format!("_{index}"),
        ty: TypeRef::String,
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
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        core_field_wrapper_modeled: false,
        carried_core_eligible: None,
    }
}

/// Helper to create a named struct field.
fn named_field(name: &str) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty: TypeRef::String,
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
        binding_excluded: false,
        binding_exclusion_reason: None,
        original_type: None,
        core_field_wrapper_modeled: false,
        carried_core_eligible: None,
    }
}

fn sample_error() -> ErrorDef {
    ErrorDef {
        exception_base: None,
        name: "ConversionError".to_string(),
        rust_path: "sample_markup_rs::ConversionError".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(100),
                name: "ParseError".to_string(),
                message_template: Some("HTML parsing error: {0}".to_string()),
                fields: vec![tuple_field(0)],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: false,
                is_tuple: false,
                doc: String::new(),
            },
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(101),
                name: "IoError".to_string(),
                message_template: Some("I/O error: {0}".to_string()),
                fields: vec![tuple_field(0)],
                has_source: false,
                has_from: true,
                is_transparent: false,
                is_unit: false,
                is_tuple: false,
                doc: String::new(),
            },
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(102),
                name: "Other".to_string(),
                message_template: Some("Conversion error: {0}".to_string()),
                fields: vec![tuple_field(0)],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: false,
                is_tuple: false,
                doc: String::new(),
            },
        ],
        doc: "Error type for conversion operations.".to_string(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

fn sample_method(name: &str, return_type: TypeRef) -> crate::core::ir::MethodDef {
    crate::core::ir::MethodDef {
        name: name.to_string(),
        params: vec![],
        return_type,
        original_return_type: None,
        is_async: false,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: Some(crate::core::ir::ReceiverKind::Ref),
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

fn error_with_methods() -> ErrorDef {
    ErrorDef {
        exception_base: None,
        name: "SampleAppError".to_string(),
        rust_path: "sample_app::error::SampleAppError".to_string(),
        original_rust_path: String::new(),
        variants: vec![],
        doc: String::new(),
        methods: vec![
            sample_method("status_code", TypeRef::Primitive(crate::core::ir::PrimitiveType::U16)),
            sample_method("is_transient", TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool)),
            sample_method("error_type", TypeRef::String),
        ],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

#[test]
fn test_gen_error_types() {
    let error = sample_error();
    let output = gen_pyo3_error_types(&error, "_module", &mut AHashSet::new());
    assert!(output.contains("pyo3::create_exception!(_module, ConversionError, pyo3::exceptions::PyException);"));
    assert!(output.contains("pyo3::create_exception!(_module, ParseError, ConversionError);"));
    assert!(output.contains("pyo3::create_exception!(_module, IoError, ConversionError);"));
    assert!(output.contains("pyo3::create_exception!(_module, OtherError, ConversionError);"));
}

#[test]
fn test_gen_error_converter() {
    let error = sample_error();
    let output = gen_pyo3_error_converter(&error, "sample_markup_rs");
    assert!(output.contains("fn conversion_error_to_py_err(e: sample_markup_rs::ConversionError) -> pyo3::PyErr {"));
    assert!(output.contains("sample_markup_rs::ConversionError::ParseError(..) => ParseError::new_err(msg),"));
}

/// Regression: 0b5f9db27 ("feat(node-python): expose stable error codes") interpolated the
/// per-variant taxonomy code straight into the exception message text
/// (`format!("[{code}] {}", msg)`), so every Python exception a consumer saw carried a literal
/// `[N] ` prefix ahead of the real message — a genuine user-visible regression in every error
/// path of a published binding. The message must be the message alone; a bracketed leading
/// integer immediately followed by the `{}` message placeholder is exactly the shape that
/// regression takes, so assert its absence structurally (in both the plain and the
/// has-introspection-methods converter shapes) rather than merely asserting the real message
/// text is present, which would still pass with the prefix. (~keep)
#[test]
fn test_gen_error_converter_message_has_no_bracketed_numeric_prefix() {
    let bracket_prefix = regex::Regex::new(r"\[\d+\]\s*\{\}").expect("valid regex");

    let plain = gen_pyo3_error_converter(&sample_error(), "sample_markup_rs");
    assert!(
        !bracket_prefix.is_match(&plain),
        "exception message must not carry a bracketed numeric code prefix, got:\n{plain}"
    );

    let mut with_methods = error_with_methods();
    with_methods.variants = sample_error().variants;
    let with_methods_output = gen_pyo3_error_converter(&with_methods, "sample_app");
    assert!(
        !bracket_prefix.is_match(&with_methods_output),
        "exception message must not carry a bracketed numeric code prefix even when the error \
         has introspection methods, got:\n{with_methods_output}"
    );
    assert!(
        with_methods_output.contains("u32, e.status_code(), e.is_transient(), e.error_type().to_string())"),
        "the numeric code must still travel as its own tuple element, got:\n{with_methods_output}"
    );
}

/// The stable numeric code lives in the `{ErrorName}Info` companion pyclass's `code` getter
/// (see `gen_pyo3_error_methods_impl`), extracted from index 1 of the exception args tuple the
/// converter builds — `code` shifted `status_code`/`is_transient`/`error_type` from indices
/// 1–3 to 2–4 when it was added, so this pins the extraction indices against the converter's
/// tuple shape (`(message, code, status_code, is_transient, error_type)`) drifting apart.
/// Substrings are whitespace-agnostic (no leading indentation asserted) since each field's
/// extraction is a multi-line continuation whose indentation isn't the thing under test.
#[test]
fn test_gen_pyo3_error_methods_impl_exposes_code_field_at_shifted_index() {
    let error = error_with_methods();
    let output = gen_pyo3_error_methods_impl(&error);
    assert!(output.contains("pub code: u32,"), "code field on the struct: {output}");
    assert!(
        output.contains("fn code(&self) -> u32 {\n        self.code\n    }"),
        "code getter: {output}"
    );
    assert!(output.contains("code: args"), "code ctor field: {output}");
    assert!(
        output.contains(".and_then(|a| a.get_item(1).ok())"),
        "code must be extracted from tuple index 1, got:\n{output}"
    );
    assert!(
        output.contains(".and_then(|a| a.get_item(2).ok())"),
        "status_code must shift to tuple index 2, got:\n{output}"
    );
    assert!(
        output.contains(".and_then(|a| a.get_item(3).ok())"),
        "is_transient must shift to tuple index 3, got:\n{output}"
    );
    assert!(
        output.contains(".and_then(|a| a.get_item(4).ok())"),
        "error_type must shift to tuple index 4, got:\n{output}"
    );
    assert!(
        !output.contains(".and_then(|a| a.get_item(5).ok())"),
        "only four fields are extracted from the tuple, got:\n{output}"
    );
}

#[test]
fn test_gen_error_registration() {
    let error = sample_error();
    let regs = gen_pyo3_error_registration(&error, &mut AHashSet::new());
    assert_eq!(regs.len(), 4);
    assert!(regs[0].contains("\"ParseError\""));
    assert!(regs[3].contains("\"ConversionError\""));
}

#[test]
fn test_unit_variant_pattern() {
    let error = ErrorDef {
        exception_base: None,
        name: "MyError".to_string(),
        rust_path: "my_crate::MyError".to_string(),
        original_rust_path: String::new(),
        variants: vec![ErrorVariant {
            doc_hidden: false,
            error_code: Some(100),
            name: "NotFound".to_string(),
            message_template: Some("not found".to_string()),
            fields: vec![],
            has_source: false,
            has_from: false,
            is_transparent: false,
            is_unit: true,
            is_tuple: false,
            doc: String::new(),
        }],
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let output = gen_pyo3_error_converter(&error, "my_crate");
    assert!(output.contains("my_crate::MyError::NotFound => NotFoundError::new_err(msg),"));
    assert!(!output.contains("NotFound(..)"));
}

#[test]
fn test_struct_variant_pattern() {
    let error = ErrorDef {
        exception_base: None,
        name: "MyError".to_string(),
        rust_path: "my_crate::MyError".to_string(),
        original_rust_path: String::new(),
        variants: vec![ErrorVariant {
            doc_hidden: false,
            error_code: Some(100),
            name: "Parsing".to_string(),
            message_template: Some("parsing error: {message}".to_string()),
            fields: vec![named_field("message")],
            has_source: false,
            has_from: false,
            is_transparent: false,
            is_unit: false,
            is_tuple: false,
            doc: String::new(),
        }],
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let output = gen_pyo3_error_converter(&error, "my_crate");
    assert!(
        output.contains("my_crate::MyError::Parsing { .. } => ParsingError::new_err(msg),"),
        "Struct variants must use {{ .. }} pattern, got:\n{output}"
    );
    assert!(!output.contains("Parsing(..)"));
}

/// Regression: `gen_pyo3_error_converter` used to branch on `has_methods` with a
/// `{%- if %}...{%- else %}...{%- endif %}` nested inside the template's `{%- for %}` loop.
/// Each inner tag's leading `-` trims the newline the *previous* rendered line ended with, so
/// every match arm collapsed onto one line (`match &e {        arm1,        arm2,    }`) —
/// syntactically valid Rust, but a real formatting defect in the emitted source (verified by
/// dumping actual generator output, not by inspecting the template). The fix moved branching
/// into Rust and flattened the template to a plain loop over pre-rendered arm strings, which
/// has no such interaction. Assert every arm and the closing brace land on their own
/// correctly-indented line. (~keep)
#[test]
fn test_error_converter_match_arms_are_newline_separated_and_indented() {
    let error = ErrorDef {
        exception_base: None,
        name: "MyError".to_string(),
        rust_path: "my_crate::MyError".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(100),
                name: "Parsing".to_string(),
                message_template: Some("parsing error: {message}".to_string()),
                fields: vec![named_field("message")],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: false,
                is_tuple: false,
                doc: String::new(),
            },
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(101),
                name: "NotFound".to_string(),
                message_template: Some("not found".to_string()),
                fields: vec![],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: true,
                is_tuple: false,
                doc: String::new(),
            },
        ],
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let output = gen_pyo3_error_converter(&error, "my_crate");
    assert!(
        output.contains("match &e {\n        my_crate::MyError::Parsing { .. } => ParsingError::new_err(msg),\n        my_crate::MyError::NotFound => NotFoundError::new_err(msg),\n        _ => MyError::new_err(msg),\n    }"),
        "each match arm and the closing brace must be on its own indented line, got:\n{output}"
    );
}

#[test]
fn test_gen_napi_error_types() {
    let error = sample_error();
    let output = gen_napi_error_types(&error);
    assert!(output.contains("CONVERSION_ERROR_ERROR_PARSE_ERROR"));
    assert!(output.contains("CONVERSION_ERROR_ERROR_IO_ERROR"));
    assert!(output.contains("CONVERSION_ERROR_ERROR_OTHER"));
}

#[test]
fn test_gen_napi_error_converter() {
    let error = sample_error();
    let output = gen_napi_error_converter(&error, "sample_markup_rs");
    assert!(output.contains("fn conversion_error_to_napi_err(e: sample_markup_rs::ConversionError) -> napi::Error {"));
    assert!(output.contains("napi::Error::new(napi::Status::GenericFailure, e.to_string())"));
    assert!(output.contains("#[allow(dead_code)]"));
}

/// Regression: 0b5f9db27 interpolated the per-variant taxonomy code straight into the
/// `napi::Error` message (`format!("[{code}] {}", msg)`), so every thrown Node exception
/// carried a literal `[N] ` prefix ahead of the real message. A bracketed leading integer
/// immediately followed by the `{}` message placeholder is exactly the shape that regression
/// takes, so assert its absence structurally, not just that the real message text is present
/// (which would still pass with the prefix). (~keep)
#[test]
fn test_gen_napi_error_converter_message_has_no_bracketed_numeric_prefix() {
    let error = sample_error();
    let output = gen_napi_error_converter(&error, "sample_markup_rs");
    let bracket_prefix = regex::Regex::new(r"\[\d+\]\s*\{\}").expect("valid regex");
    assert!(
        !bracket_prefix.is_match(&output),
        "napi error message must not carry a bracketed numeric code prefix, got:\n{output}"
    );
}

/// The stable numeric code lives in the `Js{Name}Info` companion class's `code` field
/// (see `gen_napi_error_class`), resolved via the same per-variant match the message-leak
/// regression test above proves is no longer in the message. Unit variants must not render
/// with a spurious `(..)` tuple-pattern suffix.
#[test]
fn test_napi_error_class_code_field_resolves_per_variant_and_unit_pattern_has_no_tuple_suffix() {
    let mut error = error_with_methods();
    error.name = "MyError".to_string();
    error.rust_path = "my_crate::MyError".to_string();
    error.variants = vec![ErrorVariant {
        doc_hidden: false,
        error_code: Some(100),
        name: "NotFound".to_string(),
        message_template: None,
        fields: vec![],
        has_source: false,
        has_from: false,
        is_transparent: false,
        is_unit: true,
        is_tuple: false,
        doc: String::new(),
    }];
    let code = error.variants[0]
        .taxonomy(&error.rust_path)
        .expect("explicit test error code")
        .code;
    let output = gen_napi_error_class(&error, "my_crate");
    assert!(output.contains(&format!("my_crate::MyError::NotFound => {code},")));
    assert!(!output.contains("NotFound(..)"));
    assert!(output.contains("pub code: u32,"));
    assert!(output.contains("code: my_error_error_code(e),"));
}

#[test]
fn test_gen_wasm_error_converter() {
    let mut error = sample_error();
    let mut observed = named_field("observed_size");
    observed.ty = TypeRef::Primitive(PrimitiveType::U64);
    let mut max = named_field("max_size");
    max.ty = TypeRef::Primitive(PrimitiveType::U64);
    let mut source = named_field("source");
    source.ty = TypeRef::Named("std::io::Error".to_string());
    let mut excluded = named_field("internal_limit");
    excluded.ty = TypeRef::Primitive(PrimitiveType::U64);
    excluded.binding_excluded = true;
    let mut skipped = named_field("skipped_limit");
    skipped.ty = TypeRef::Primitive(PrimitiveType::U64);
    skipped.serde_skip = true;
    let mut cfg_field = named_field("feature_limit");
    cfg_field.ty = TypeRef::Primitive(PrimitiveType::U64);
    cfg_field.cfg = Some("feature = \"limits\"".to_string());
    error.variants.push(ErrorVariant {
        name: "InputTooLarge".to_string(),
        fields: vec![observed, max, source, excluded, skipped, cfg_field],
        has_source: true,
        ..Default::default()
    });
    let output = gen_wasm_error_converter(&error, "sample_markup_rs", &[]);
    assert!(
        output.contains(
            "fn conversion_error_to_js_value(e: sample_markup_rs::ConversionError) -> wasm_bindgen::JsValue {"
        )
    );
    assert!(output.contains("let message = e.to_string();") && output.contains("js_sys::Error::new(&message)"));
    assert!(output.contains("js_sys::Reflect::set(&obj, &\"code\".into(), &code.into()).ok()"));
    assert!(
        output
            .contains("if let sample_markup_rs::ConversionError::InputTooLarge { observed_size: __alef_error_field_0, max_size: __alef_error_field_1, .. } = &e {")
    );
    assert_eq!(output.matches("match &e {").count(), 1);
    assert!(output.contains("js_sys::Reflect::set(&obj, &\"observed_size\".into(), &__alef_error_value_0).ok()"));
    assert!(output.contains("js_sys::Reflect::set(&obj, &\"max_size\".into(), &__alef_error_value_1).ok()"));
    for field in ["source", "internal_limit", "skipped_limit", "feature_limit"] {
        assert!(
            !output.contains(&format!("&\"{field}\".into()")),
            "unsafe or unavailable field `{field}` must not be projected:\n{output}"
        );
    }
    assert!(output.contains("obj.into()"));
    assert!(output.contains("fn conversion_error_error_code(e: &sample_markup_rs::ConversionError) -> &'static str {"));
    assert!(output.contains("\"parse_error\""));
    assert!(output.contains("\"io_error\""));
    assert!(output.contains("\"other\""));
    assert!(output.contains("#[allow(dead_code)]"));
}

#[test]
fn test_gen_wasm_error_converter_uses_match_for_multiple_payload_variants() {
    let mut error = sample_error();
    for (name, field_name) in [("InputTooLarge", "observed_size"), ("RateLimited", "retry_after")] {
        let mut field = named_field(field_name);
        field.ty = TypeRef::Primitive(PrimitiveType::U64);
        error.variants.push(ErrorVariant {
            name: name.to_string(),
            fields: vec![field],
            ..Default::default()
        });
    }

    let output = gen_wasm_error_converter(&error, "sample_markup_rs", &[]);
    assert!(output.contains("match &e {"));
    assert!(
        output.contains(
            "sample_markup_rs::ConversionError::InputTooLarge { observed_size: __alef_error_field_0, .. } =>"
        )
    );
    assert!(
        output.contains("sample_markup_rs::ConversionError::RateLimited { retry_after: __alef_error_field_0, .. } =>")
    );
}

#[test]
fn test_gen_php_error_converter() {
    let error = sample_error();
    let output = gen_php_error_converter(&error, "sample_markup_rs");
    assert!(output.contains(
        "fn conversion_error_to_php_err(e: sample_markup_rs::ConversionError) -> ext_php_rs::exception::PhpException {"
    ));
    assert!(output.contains("PhpParseError"));
    assert!(output.contains("#[allow(dead_code)]"));
}

#[test]
fn test_gen_magnus_error_converter() {
    let error = error_with_methods();
    let output = gen_magnus_error_converter(&error, "sample_app", "SampleMarkup");
    assert!(
        output.contains("fn sample_app_error_to_magnus_err(e: sample_app::error::SampleAppError) -> magnus::Error {")
    );
    assert!(output.contains("let class: magnus::ExceptionClass = module.const_get(class_name)?;"));
    assert!(output.contains("define_module(\"SampleMarkup\")"));
    assert!(output.contains("exception.funcall::<_, _, magnus::Value>(\"instance_variable_set\", (\"@status_code\""));
    assert!(output.contains("#[allow(dead_code)]"));
}

#[test]
fn magnus_dispatch_downcasts_to_each_error_converter() {
    let api = crate::core::ir::ApiSurface {
        errors: vec![error_with_methods()],
        ..Default::default()
    };
    let output = gen_magnus_error_dispatch(&api, "sample_app");
    assert!(output.contains("fn alef_magnus_err<E: std::fmt::Display + 'static>(e: E) -> magnus::Error {"));
    assert!(output.contains("downcast::<sample_app::error::SampleAppError>()"));
    assert!(output.contains("sample_app_error_to_magnus_err(*typed)"));
}

#[test]
fn magnus_registers_error_classes_with_readers() {
    let api = crate::core::ir::ApiSurface {
        errors: vec![error_with_methods()],
        ..Default::default()
    };
    let lines = gen_magnus_error_class_registrations(&api).unwrap().join("\n");
    assert!(lines.contains("module.define_error(\"SampleAppError\""));
    assert!(lines.contains("define_attr(\"status_code\", magnus::Attr::Read)"));
    assert!(lines.contains("define_alias(\"transient?\", \"is_transient\")"));
}

#[test]
fn test_gen_go_error_struct_with_methods() {
    let error = error_with_methods();
    let output = gen_go_error_struct(&error, "sampleapp", false);
    assert!(output.contains("type Error struct {"), "struct def: {output}");
    assert!(output.contains("StatusCode uint16"), "StatusCode field: {output}");
    assert!(output.contains("IsTransient bool"), "IsTransient field: {output}");
    assert!(output.contains("ErrorType string"), "ErrorType field: {output}");
    assert!(
        !output.contains("func (e Error) StatusCode()"),
        "no StatusCode accessor: {output}"
    );
    assert!(
        !output.contains("func (e Error) IsTransient()"),
        "no IsTransient accessor: {output}"
    );
    assert!(
        !output.contains("func (e Error) ErrorType()"),
        "no ErrorType accessor: {output}"
    );
}

#[test]
fn test_gen_go_error_struct_no_field_method_collision() {
    use crate::core::ir::{ErrorDef, ErrorVariant, PrimitiveType, TypeRef};
    let error = ErrorDef {
        exception_base: None,
        name: "ApiError".to_string(),
        rust_path: String::new(),
        original_rust_path: String::new(),
        doc: String::new(),
        variants: vec![ErrorVariant {
            doc_hidden: false,
            error_code: Some(100),
            name: "Network".to_string(),
            message_template: None,
            fields: vec![],
            has_source: false,
            has_from: false,
            is_transparent: false,
            is_unit: true,
            is_tuple: false,
            doc: String::new(),
        }],
        methods: vec![
            sample_method("retry_count", TypeRef::Primitive(PrimitiveType::U32)),
            sample_method("permanent", TypeRef::Primitive(PrimitiveType::Bool)),
        ],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let output = gen_go_error_struct(&error, "mypkg", false);
    assert!(output.contains("RetryCount uint32"), "RetryCount field: {output}");
    assert!(output.contains("Permanent bool"), "Permanent field: {output}");
    assert!(
        !output.contains("func (e ApiError) RetryCount()"),
        "no RetryCount accessor: {output}"
    );
    assert!(
        !output.contains("func (e ApiError) Permanent()"),
        "no Permanent accessor: {output}"
    );
}

#[test]
fn test_gen_go_error_struct_no_methods() {
    let error = sample_error();
    let output = gen_go_error_struct(&error, "mylib", false);
    assert!(output.contains("type ConversionError struct {"), "{output}");
    assert!(!output.contains("StatusCode"), "{output}");
    assert!(!output.contains("IsTransient"), "{output}");
}

#[test]
fn test_gen_go_error_struct_uses_pointer_receiver() {
    let output = gen_go_error_struct(&error_with_methods(), "sampleapp", false);
    assert!(
        output.contains("func (e *Error) Error() string { return e.Message }"),
        "{output}"
    );
    assert!(!output.contains("func (e Error)"), "no value receivers: {output}");
    assert!(
        !output.contains("Unwrap"),
        "a non-constructed error has no Unwrap: {output}"
    );
    assert!(
        !output.contains("sentinel"),
        "a non-constructed error has no sentinel: {output}"
    );
}

#[test]
fn test_gen_go_error_struct_carrying_sentinel_unwraps_it() {
    let output = gen_go_error_struct(&error_with_methods(), "sampleapp", true);
    assert!(output.contains("\tsentinel error\n"), "{output}");
    assert!(
        output.contains("func (e *Error) Unwrap() error { return e.sentinel }"),
        "{output}"
    );
}

#[test]
fn test_gen_go_error_struct_maps_optional_duration_to_duration_millis_pointer() {
    let mut error = error_with_methods();
    error.methods.push(sample_method(
        "retry_after",
        TypeRef::Optional(Box::new(TypeRef::Duration)),
    ));
    let output = gen_go_error_struct(&error, "sampleapp", false);
    assert!(output.contains("RetryAfter *DurationMillis"), "{output}");
}

#[test]
fn test_gen_java_error_types_with_methods() {
    let error = error_with_methods();
    let files = gen_java_error_types(&error, "dev.sample_crate.sampleapp", "SampleApp");
    assert_eq!(files.len(), 1);
    let base = &files[0].1;
    assert!(
        !base.contains("implements "),
        "legacy helpers emit no interface files: {base}"
    );
    assert!(
        base.contains("extends SampleAppException {"),
        "base exception must extend the method exception: {base}"
    );
    assert!(
        base.contains("private final int statusCode;"),
        "statusCode field: {base}"
    );
    assert!(
        base.contains("private final boolean isTransientFlag;"),
        "isTransientFlag field: {base}"
    );
    assert!(
        base.contains("private final String errorType;"),
        "errorType field: {base}"
    );
    assert!(
        base.contains("public int getStatusCode()"),
        "getStatusCode getter: {base}"
    );
    assert!(
        base.contains("public boolean isTransient()"),
        "isTransient getter: {base}"
    );
    assert!(
        base.contains("public String getErrorType()"),
        "getErrorType getter: {base}"
    );
    assert!(
        base.contains("public SampleAppErrorException(final String message)"),
        "simple ctor: {base}"
    );
    assert!(
            base.contains("public SampleAppErrorException(final String message, final int statusCode, final boolean isTransientFlag, final String errorType)"),
            "full ctor: {base}"
        );
}

#[test]
fn test_gen_java_error_types_no_methods() {
    let error = sample_error();
    let files = gen_java_error_types(&error, "dev.sample_crate.test", "Sample");
    let base = &files[0].1;
    assert!(
        !base.contains("implements "),
        "legacy helpers emit no interface files: {base}"
    );
    assert!(!base.contains("private final"), "no fields when no methods: {base}");
    assert!(
        base.contains("extends SampleException {"),
        "base exception must extend the method exception: {base}"
    );
    assert!(
        base.contains("public ConversionErrorException(final String message)"),
        "{base}"
    );
}

#[test]
fn test_gen_csharp_error_types_with_methods() {
    let error = error_with_methods();
    let files = gen_csharp_error_types(&error, "SampleCrate.SampleApp", None, &[]);
    assert_eq!(files.len(), 1);
    let base = &files[0].1;
    assert!(
        base.contains("public ushort StatusCode { get; }"),
        "StatusCode prop: {base}"
    );
    assert!(
        base.contains("public bool IsTransient { get; }"),
        "IsTransient prop: {base}"
    );
    assert!(
        base.contains("public string ErrorType { get; }"),
        "ErrorType prop: {base}"
    );
    assert!(
        base.contains("public SampleAppErrorException(string message) : base(message)"),
        "simple ctor: {base}"
    );
    assert!(
            base.contains("public SampleAppErrorException(string message, ushort statusCode, bool isTransientFlag, string errorType) : base(message)"),
            "full ctor: {base}"
        );
}

#[test]
fn test_gen_csharp_error_types_no_methods() {
    let error = sample_error();
    let files = gen_csharp_error_types(&error, "SampleCrate.Test", None, &[]);
    let base = &files[0].1;
    assert!(!base.contains("{ get; }"), "no properties when no methods: {base}");
    assert!(
        base.contains("public ConversionErrorException(string message) : base(message) { }"),
        "{base}"
    );
}

/// Regression: the GraphQLErrorException base doc previously leaked raw rustdoc
/// (`# Examples` heading, ```ignore code fence containing `Self::error_code`,
/// `Result<T, E>`, intra-doc links) into the `<summary>` element, causing
/// CS1002/CS1519 Roslyn errors. The sanitizer must strip all of that.
#[test]
fn test_gen_csharp_error_types_strips_rust_idioms_in_doc() {
    let mut error = error_with_methods();
    error.name = "GraphQLError".to_string();
    error.doc = "Errors that can occur during GraphQL operations\n\n\
            These errors are compatible with async-graphql error handling.\n"
        .to_string();
    error.methods[0].doc = "Convert error to HTTP status code\n\n\
            Public alias for the same codes returned by [`Self::error_code`].\n\n\
            # Examples\n\n\
            ```ignore\n\
            use sample_router_graphql::error::GraphQLError;\n\
            let error = GraphQLError::AuthenticationError(\"Invalid token\".to_string());\n\
            assert_eq!(error.status_code(), 401);\n\
            ```\n"
        .to_string();
    let files = gen_csharp_error_types(&error, "SampleRouter", None, &[]);
    let base = &files[0].1;
    assert!(
        !base.contains("```"),
        "code fence markers must not leak into <summary>: {base}"
    );
    assert!(!base.contains("# Examples"), "section heading must be stripped: {base}");
    assert!(
        !base.contains("Self::error_code"),
        "Self::method must be normalised: {base}"
    );
    assert!(!base.contains("[`"), "intra-doc link brackets must be stripped: {base}");
    assert!(
        !base.contains("GraphQLError::AuthenticationError"),
        "rust path inside fence must be dropped: {base}"
    );
    assert!(
        base.contains("Convert error to HTTP status code"),
        "first prose line survives: {base}"
    );
    assert!(
        base.contains("Errors that can occur during GraphQL operations"),
        "base error prose survives: {base}"
    );
}

#[test]
fn test_to_screaming_snake() {
    assert_eq!(to_screaming_snake("ConversionError"), "CONVERSION_ERROR");
    assert_eq!(to_screaming_snake("IoError"), "IO_ERROR");
    assert_eq!(to_screaming_snake("Other"), "OTHER");
}

#[test]
fn test_strip_thiserror_placeholders_struct_field() {
    assert_eq!(strip_thiserror_placeholders("OCR error: {message}"), "OCR error");
    assert_eq!(
        strip_thiserror_placeholders("plugin error in '{plugin_name}': {message}"),
        "plugin error in"
    );
    let result = strip_thiserror_placeholders("extraction timed out after {elapsed_ms}ms (limit: {limit_ms}ms)");
    assert!(!result.contains('{'), "no braces: {result}");
    assert!(!result.contains('}'), "no braces: {result}");
    assert!(result.starts_with("extraction timed out after"), "{result}");
}

#[test]
fn test_strip_thiserror_placeholders_positional() {
    assert_eq!(strip_thiserror_placeholders("I/O error: {0}"), "I/O error");
    assert_eq!(strip_thiserror_placeholders("Parse error: {0}"), "Parse error");
}

#[test]
fn test_strip_thiserror_placeholders_no_placeholder() {
    assert_eq!(strip_thiserror_placeholders("not found"), "not found");
    assert_eq!(strip_thiserror_placeholders("lock poisoned"), "lock poisoned");
}

#[test]
fn test_acronym_aware_snake_phrase_recognizes_acronyms() {
    assert_eq!(acronym_aware_snake_phrase("IoError"), "IO error");
    assert_eq!(acronym_aware_snake_phrase("OcrError"), "OCR error");
    assert_eq!(acronym_aware_snake_phrase("PdfParse"), "PDF parse");
    assert_eq!(acronym_aware_snake_phrase("HttpRequestFailed"), "HTTP request failed");
    assert_eq!(acronym_aware_snake_phrase("UrlInvalid"), "URL invalid");
}

#[test]
fn test_acronym_aware_snake_phrase_plain_words() {
    assert_eq!(acronym_aware_snake_phrase("Other"), "other");
    assert_eq!(acronym_aware_snake_phrase("ParseError"), "parse error");
    assert_eq!(acronym_aware_snake_phrase("LockPoisoned"), "lock poisoned");
}

#[test]
fn test_variant_display_message_acronym_first_word() {
    let variant = ErrorVariant {
        doc_hidden: false,
        error_code: Some(100),
        name: "Io".to_string(),
        message_template: Some("I/O error: {0}".to_string()),
        fields: vec![tuple_field(0)],
        has_source: false,
        has_from: false,
        is_transparent: false,
        is_unit: false,
        is_tuple: false,
        doc: String::new(),
    };
    let msg = variant_display_message(&variant);
    assert!(!msg.contains('{'), "no placeholders allowed: {msg}");
}

#[test]
fn test_variant_display_message_no_template_uses_acronyms() {
    let variant = ErrorVariant {
        doc_hidden: false,
        error_code: Some(100),
        name: "IoError".to_string(),
        message_template: None,
        fields: vec![],
        has_source: false,
        has_from: false,
        is_transparent: false,
        is_unit: false,
        is_tuple: false,
        doc: String::new(),
    };
    assert_eq!(variant_display_message(&variant), "IO error");
}

#[test]
fn test_variant_display_message_struct_template_no_leak() {
    let variant = ErrorVariant {
        doc_hidden: false,
        error_code: Some(100),
        name: "Ocr".to_string(),
        message_template: Some("OCR error: {message}".to_string()),
        fields: vec![named_field("message")],
        has_source: false,
        has_from: false,
        is_transparent: false,
        is_unit: false,
        is_tuple: false,
        doc: String::new(),
    };
    let msg = variant_display_message(&variant);
    assert_eq!(msg, "OCR error", "must not leak {{message}} placeholder: {msg}");
}

#[test]
fn test_go_sentinels_no_placeholder_leak() {
    let error = ErrorDef {
        exception_base: None,
        name: "SampleCrateError".to_string(),
        rust_path: "sample_crate::SampleCrateError".to_string(),
        original_rust_path: String::new(),
        variants: vec![
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(100),
                name: "Io".to_string(),
                message_template: Some("IO error: {message}".to_string()),
                fields: vec![named_field("message")],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: false,
                is_tuple: false,
                doc: String::new(),
            },
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(100),
                name: "Ocr".to_string(),
                message_template: Some("OCR error: {message}".to_string()),
                fields: vec![named_field("message")],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: false,
                is_tuple: false,
                doc: String::new(),
            },
            ErrorVariant {
                doc_hidden: false,
                error_code: Some(100),
                name: "Timeout".to_string(),
                message_template: Some("extraction timed out after {elapsed_ms}ms (limit: {limit_ms}ms)".to_string()),
                fields: vec![named_field("elapsed_ms"), named_field("limit_ms")],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: false,
                is_tuple: false,
                doc: String::new(),
            },
        ],
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    };
    let output = gen_go_sentinel_errors(std::slice::from_ref(&error));
    assert!(
        !output.contains('{'),
        "Go sentinels must not contain raw placeholders:\n{output}"
    );
    assert!(
        output.contains("ErrIo = errors.New(\"IO error\")"),
        "expected acronym-preserving Io sentinel, got:\n{output}"
    );
    assert!(
        output.contains("var (\n\t// ErrIo is returned when IO error.\n\tErrIo = errors.New(\"IO error\")\n"),
        "Go sentinel comments must be emitted on separate lines, got:\n{output}"
    );
    assert!(
        output.contains("ErrOcr = errors.New(\"OCR error\")"),
        "expected acronym-preserving Ocr sentinel, got:\n{output}"
    );
    assert!(
        output.contains("ErrTimeout = errors.New(\"extraction timed out\")\n"),
        "expected timeout sentinel without units or dangling words, got:\n{output}"
    );
}

#[test]
fn test_variant_display_message_drops_what_surrounded_each_value() {
    let cases = [
        ("plugin error in '{plugin_name}': {message}", "plugin error"),
        (
            "Extraction timed out after {elapsed_ms}ms (limit: {limit_ms}ms)",
            "extraction timed out",
        ),
        ("limit exceeded: {size}MB > {max}MB", "limit exceeded"),
        ("unknown \"{0}\" value", "unknown value"),
        ("connect to {host}:{port} failed", "connect failed"),
        ("unable to convert {from} to {to}: {source}", "unable to convert"),
        ("OCR failed (code={code}): {message}", "OCR failed"),
        ("{0}", "parse error"),
        ("not logged in", "not logged in"),
    ];
    for (template, expected) in cases {
        let variant = ErrorVariant {
            doc_hidden: false,
            error_code: Some(100),
            name: "ParseError".to_string(),
            message_template: Some(template.to_string()),
            fields: vec![],
            has_source: false,
            has_from: false,
            is_transparent: false,
            is_unit: false,
            is_tuple: false,
            doc: String::new(),
        };
        assert_eq!(variant_display_message(&variant), expected, "{template}");
    }
}
