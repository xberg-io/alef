use super::*;
use crate::core::ir::{ParamDef, TypeDef};
use crate::docs::rust_param_samples::{rust_original_param_sample, rust_param_sample};
use crate::docs::test_helpers::TEST_PREFIX;

fn api_with_types() -> ApiSurface {
    let mut api = make_minimal_api("0.1.0");
    api.types = vec![
        TypeDef {
            name: "Config".to_string(),
            rust_path: "mylib::Config".to_string(),
            has_default: true,
            ..Default::default()
        },
        TypeDef {
            name: "Opaque".to_string(),
            rust_path: "mylib::Opaque".to_string(),
            has_default: false,
            ..Default::default()
        },
    ];
    api
}

fn param(ty: TypeRef, original_type: &str) -> ParamDef {
    ParamDef {
        name: "value".to_string(),
        ty,
        original_type: Some(original_type.to_string()),
        ..Default::default()
    }
}

fn assert_valid_expression(expression: &str) {
    syn::parse_str::<syn::Expr>(expression)
        .unwrap_or_else(|error| panic!("sample `{expression}` must parse as a Rust expression: {error}"));
}

#[test]
fn wrapper_samples_match_the_source_spelling() {
    let api = api_with_types();
    let cases = [
        (
            param(TypeRef::Bytes, "Arc<Vec<u8>>"),
            "Arc::new(vec![100, 97, 116, 97])",
        ),
        (
            param(TypeRef::Bytes, "std::sync::Arc<Vec<u8>>"),
            "std::sync::Arc::new(vec![100, 97, 116, 97])",
        ),
        (
            param(TypeRef::Bytes, "bytes::Bytes"),
            "bytes::Bytes::from(vec![100, 97, 116, 97])",
        ),
        (
            param(TypeRef::Named("Config".into()), "Arc<Config>"),
            "Arc::new(Config::default())",
        ),
        (
            param(TypeRef::Named("Config".into()), "Box<Config>"),
            "Box::new(Config::default())",
        ),
        (param(TypeRef::Named("Opaque".into()), "Box<Opaque>"), "Box::new(value)"),
        (
            param(TypeRef::Path, "Arc<PathBuf>"),
            "Arc::new(PathBuf::from(\"value\"))",
        ),
        (
            param(TypeRef::Path, "Box<PathBuf>"),
            "Box::new(PathBuf::from(\"value\"))",
        ),
    ];
    for (param, expected) in cases {
        let sample = rust_param_sample(&param, TEST_PREFIX, &api);
        assert_eq!(sample, expected, "original_type `{:?}`", param.original_type);
        assert_valid_expression(&sample);
    }
}

#[test]
fn borrowed_and_optional_samples_follow_the_rendered_signature_shape() {
    let api = api_with_types();
    let mut borrowed_vec = param(TypeRef::Bytes, "&Vec<u8>");
    borrowed_vec.is_ref = true;
    let mut borrowed_slice = param(TypeRef::Bytes, "&[u8]");
    borrowed_slice.is_ref = true;
    let mut borrowed_str = param(TypeRef::String, "&str");
    borrowed_str.is_ref = true;
    let mut borrowed_config = param(TypeRef::Named("Config".into()), "Config");
    borrowed_config.is_ref = true;
    let mut optional_config = param(TypeRef::Named("Config".into()), "Config");
    optional_config.optional = true;
    let mut optional_borrowed = param(TypeRef::Named("Config".into()), "Option<&Config>");
    optional_borrowed.is_ref = true;
    optional_borrowed.optional = true;

    let cases = [
        (borrowed_vec, "&vec![100, 97, 116, 97]"),
        (borrowed_slice, "b\"data\""),
        (borrowed_str, "\"value\""),
        (borrowed_config, "&Config::default()"),
        (optional_config, "Some(Config::default())"),
        (optional_borrowed, "Some(&Config::default())"),
    ];
    for (param, expected) in cases {
        let sample = rust_param_sample(&param, TEST_PREFIX, &api);
        assert_eq!(sample, expected, "original_type `{:?}`", param.original_type);
        assert_valid_expression(&sample);
    }
}

#[test]
fn unknown_generic_wrapper_falls_back_to_the_param_name_instead_of_inner_value() {
    let api = api_with_types();
    let mut wrapped = param(TypeRef::Named("Config".into()), "Wrapper<Config>");
    wrapped.sanitized = true;
    assert_eq!(rust_param_sample(&wrapped, TEST_PREFIX, &api), "value");
}

#[test]
fn original_param_sample_recursively_wraps_lossy_source_shapes() {
    let api = api_with_types();
    let cases = [
        (
            param(TypeRef::Bytes, "Arc<Vec<u8>>"),
            "Arc::new(vec![100, 97, 116, 97])",
        ),
        (
            param(TypeRef::Bytes, "bytes::Bytes"),
            "bytes::Bytes::from(vec![100, 97, 116, 97])",
        ),
        (
            param(TypeRef::Named("Config".into()), "Arc<Config>"),
            "Arc::new(Config::default())",
        ),
    ];
    for (param, expected) in cases {
        assert_eq!(
            rust_original_param_sample(&param, Language::Rust, &api).as_deref(),
            Some(expected)
        );
    }
}

#[test]
fn closure_parameters_sample_noop_closures_with_matching_arity() {
    let api = api_with_types();
    let cases = [
        ("impl Fn(&str)", "|_| {}"),
        ("impl FnMut()", "|| {}"),
        ("impl FnOnce(u32, String)", "|_, _| {}"),
        ("Box<dyn Fn(&str)>", "Box::new(|_| {})"),
    ];
    for (original, expected) in cases {
        let mut callback = param(TypeRef::String, original);
        callback.name = "callback".to_string();
        callback.sanitized = true;
        assert_eq!(
            rust_original_param_sample(&callback, Language::Rust, &api).as_deref(),
            Some(expected),
            "closure `{original}`"
        );
    }
}

#[test]
fn unsampled_parameter_example_names_the_parameter() {
    let api = api_with_types();
    let mut inputs = param(TypeRef::Named("Opaque".into()), "Opaque");
    inputs.name = "inputs".to_string();
    assert_eq!(
        rust_original_param_sample(&inputs, Language::Rust, &api).as_deref(),
        Some("inputs")
    );
}

#[test]
fn wildcard_parameter_gets_a_named_placeholder() {
    let api = api_with_types();
    let mut wildcard = param(TypeRef::Named("Opaque".into()), "Opaque");
    wildcard.name = "_".to_string();
    let sample = rust_original_param_sample(&wildcard, Language::Rust, &api).expect("sample");
    assert_eq!(sample, "value");
}

#[test]
fn wrapped_callback_keeps_its_input_types() {
    let api = api_with_types();
    for (original, expected) in [
        ("Box<Mutex<dyn Fn(&str)>>", "Box::new(Mutex::new(|_: &str| {}))"),
        ("Rc<RefCell<dyn Fn(&str)>>", "Rc::new(RefCell::new(|_: &str| {}))"),
    ] {
        let sample =
            rust_original_param_sample(&param(TypeRef::String, original), Language::Rust, &api).expect("sample");
        assert_eq!(sample, expected, "{original}");
        assert_valid_expression(&sample);
    }
}

#[test]
fn enum_sample_never_names_a_doc_hidden_variant() {
    let mut api = api_with_types();
    api.enums = vec![crate::core::ir::EnumDef {
        name: "Mode".to_string(),
        rust_path: "mylib::Mode".to_string(),
        variants: vec![
            crate::core::ir::EnumVariant {
                name: "Concealed".to_string(),
                is_default: true,
                binding_excluded: true,
                binding_exclusion_reason: Some("doc(hidden)".to_string()),
                ..Default::default()
            },
            crate::core::ir::EnumVariant {
                name: "Visible".to_string(),
                ..Default::default()
            },
        ],
        ..Default::default()
    }];
    let sample = rust_original_param_sample(&param(TypeRef::Named("Mode".into()), "Mode"), Language::Rust, &api);
    assert_eq!(sample.as_deref(), Some("Mode::Visible"));
}
