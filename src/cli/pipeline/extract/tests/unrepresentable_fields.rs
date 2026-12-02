use super::super::sanitizer::sanitize_unknown_types;
use crate::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};
use crate::extract::validation::{sanitized_public_api_diagnostics, validate_no_sanitized_public_items};

/// #986: a field-level `alef(skip)` keeps `binding_excluded` on the IR field, but the extract
/// sanitizer still rewrites its unresolvable type to `String`. That is safe only because every
/// emitter drops excluded fields. The same rewrite on a *non-skipped* field must never
/// reach generated code as a silent `String`: it is reported with the original type and fails
/// validation, so the consumer has to expose a representable type or mark the field skipped.
#[test]
fn unrepresentable_non_skipped_field_is_reported_while_skipped_field_is_ignored() {
    let mut api = ApiSurface {
        crate_name: "sample".to_string(),
        types: vec![TypeDef {
            name: "Failure".to_string(),
            rust_path: "sample::Failure".to_string(),
            fields: vec![
                FieldDef {
                    name: "upstream".to_string(),
                    ty: TypeRef::Named("UpstreamError".to_string()),
                    optional: true,
                    binding_excluded: true,
                    binding_exclusion_reason: Some("alef(skip)".to_string()),
                    ..FieldDef::default()
                },
                FieldDef {
                    name: "leaked".to_string(),
                    ty: TypeRef::Named("UpstreamError".to_string()),
                    ..FieldDef::default()
                },
            ],
            ..TypeDef::default()
        }],
        ..ApiSurface::default()
    };

    sanitize_unknown_types(&mut api);

    let skipped = &api.types[0].fields[0];
    let leaked = &api.types[0].fields[1];
    assert_eq!(skipped.ty, TypeRef::String);
    assert_eq!(skipped.original_type.as_deref(), Some("UpstreamError"));
    assert_eq!(leaked.ty, TypeRef::String);
    assert_eq!(leaked.original_type.as_deref(), Some("UpstreamError"));

    let diagnostics = sanitized_public_api_diagnostics(&api);
    assert_eq!(
        diagnostics.len(),
        1,
        "only the non-skipped field is a public-API problem: {diagnostics:?}"
    );
    assert_eq!(diagnostics[0].item_path, "field Failure.leaked");
    assert!(
        diagnostics[0].reason.contains("UpstreamError") && diagnostics[0].reason.contains("String"),
        "diagnostic must name the declared type and the placeholder: {}",
        diagnostics[0].reason
    );

    let error = validate_no_sanitized_public_items(&api)
        .expect_err("an unresolvable non-skipped field must fail generation, not fabricate String")
        .to_string();
    assert!(error.contains("Failure.leaked"), "{error}");
}
