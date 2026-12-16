//! Provenance coverage for return-type sanitization: an excluded named return type rewritten to
//! `String` must keep the Rust type it was declared with so the Rust reference page can render
//! canonical Rust instead of the binding placeholder.

use crate::cli::pipeline::extract::sanitizer::sanitize_unknown_types;
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, TypeDef, TypeRef};

fn optional_tuple_vec() -> TypeRef {
    TypeRef::Optional(Box::new(TypeRef::Vec(Box::new(TypeRef::Named(
        "(String, String)".to_string(),
    )))))
}

fn surface_with_method_return(return_type: TypeRef) -> ApiSurface {
    ApiSurface {
        crate_name: "sample".to_string(),
        types: vec![TypeDef {
            name: "Splitter".to_string(),
            rust_path: "sample::Splitter".to_string(),
            methods: vec![MethodDef {
                name: "extract".to_string(),
                return_type,
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    }
}

fn surface_with_function_return(return_type: TypeRef) -> ApiSurface {
    ApiSurface {
        crate_name: "sample".to_string(),
        functions: vec![FunctionDef {
            name: "split_and_extract".to_string(),
            rust_path: "sample::split_and_extract".to_string(),
            return_type,
            ..FunctionDef::default()
        }],
        ..ApiSurface::default()
    }
}

#[test]
fn a_method_return_rewritten_to_a_placeholder_records_its_original_type() {
    let mut api = surface_with_method_return(TypeRef::Vec(Box::new(TypeRef::Named("SplitSegment".to_string()))));

    sanitize_unknown_types(&mut api);

    let method = &api.types[0].methods[0];
    assert_eq!(
        method.return_type,
        TypeRef::Vec(Box::new(TypeRef::String)),
        "the unknown named return type must still be sanitized for binding surfaces"
    );
    assert!(
        method.sanitized,
        "a lossy return rewrite must keep the method flagged as sanitized"
    );
    assert_eq!(
        method.original_return_type.as_deref(),
        Some("Vec<SplitSegment>"),
        "the Rust reference page needs the declared return type, not the String placeholder"
    );
}

#[test]
fn a_function_return_rewritten_to_a_placeholder_records_its_original_type() {
    let mut api = surface_with_function_return(TypeRef::Vec(Box::new(TypeRef::Named("SplitSegment".to_string()))));

    sanitize_unknown_types(&mut api);

    let function = &api.functions[0];
    assert_eq!(
        function.return_type,
        TypeRef::Vec(Box::new(TypeRef::String)),
        "the unknown named return type must still be sanitized for binding surfaces"
    );
    assert!(
        function.sanitized && function.return_sanitized,
        "a lossy return rewrite must keep both sanitized flags set"
    );
    assert_eq!(
        function.original_return_type.as_deref(),
        Some("Vec<SplitSegment>"),
        "the Rust reference page needs the declared return type, not the String placeholder"
    );
}

#[test]
fn an_optional_tuple_vec_method_return_keeps_the_outer_option_in_provenance() {
    let mut api = surface_with_method_return(optional_tuple_vec());

    sanitize_unknown_types(&mut api);

    let method = &api.types[0].methods[0];
    assert!(
        method.sanitized,
        "the tuple-Vec rewrite must remain flagged as sanitized"
    );
    assert_eq!(
        method.original_return_type.as_deref(),
        Some("Option<Vec<(String, String)>>"),
        "return provenance must keep the full declared type, including the Option wrapper"
    );
}

#[test]
fn an_optional_tuple_vec_function_return_keeps_the_outer_option_in_provenance() {
    let mut api = surface_with_function_return(optional_tuple_vec());

    sanitize_unknown_types(&mut api);

    let function = &api.functions[0];
    assert!(
        function.sanitized && function.return_sanitized,
        "the tuple-Vec rewrite must remain flagged as sanitized"
    );
    assert_eq!(
        function.original_return_type.as_deref(),
        Some("Option<Vec<(String, String)>>"),
        "return provenance must keep the full declared type, including the Option wrapper"
    );
}
