//! Validation for extracted API surfaces before code generation.

use crate::core::ir::{
    ApiSurface, ErrorDef, FieldDef, FunctionDef, MethodDef, ParamDef, TypeRef, UnresolvedModuleDeclaration,
};
use anyhow::bail;

const SUGGESTED_FIX: &str = "Expose a binding-safe DTO/newtype for this Rust type, include the referenced type in \
the binding surface, or mark the item with #[cfg_attr(alef, alef(skip))] or #[doc(hidden)].";

/// A public-API item whose declared type the sanitizer may have rewritten to a lossy placeholder
/// (most commonly `TypeRef::String`).
///
/// A rewritten item and one genuinely declared as the placeholder type can resolve to the exact
/// same `TypeRef`, so nothing downstream can tell them apart by inspecting the type alone --
/// pattern-matching the placeholder after the fact is exactly the trap this trait exists to
/// avoid. The sanitizer sets `sanitized` only when it performs a *lossy* rewrite: a lossless
/// lowering (e.g. a fixed-size array of a known type collapsing to `Vec<T>`) records
/// `original_type` too but leaves `sanitized` false, so `original_type.is_some()` alone is not a
/// safe substitute for this query. `sanitized` is the one fact the sanitizer records exactly
/// when, and only when, it rewrote the declared type, which makes it the correct answer to "was
/// this rewritten?" without widening `TypeRef` with a dedicated placeholder variant. ~keep
trait TypeWasRewritten {
    /// Whether the sanitizer rewrote this item's declared type to a lossy placeholder.
    fn type_was_rewritten(&self) -> bool;
}

impl TypeWasRewritten for FieldDef {
    fn type_was_rewritten(&self) -> bool {
        self.sanitized
    }
}

impl TypeWasRewritten for ParamDef {
    fn type_was_rewritten(&self) -> bool {
        self.sanitized
    }
}

/// A lossy public API item that would otherwise be passed to binding generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SanitizedPublicApiDiagnostic {
    pub item_path: String,
    pub reason: String,
    pub suggested_fix: String,
    /// A best-effort, non-causal note naming any `mod` declarations this crate could not
    /// resolve to a source file, so a reader can rule them in or out by hand. `None` unless
    /// [`ApiSurface::unresolved_modules`] is non-empty -- see [`unresolved_modules_note`].
    /// Never claims that this specific item's sanitized type came from one of them: alef has no
    /// way to prove that link, only that resolution failed somewhere in the crate.
    pub note: Option<String>,
}

/// Fail when the public binding surface contains sanitized items.
pub fn validate_no_sanitized_public_items(api: &ApiSurface) -> anyhow::Result<()> {
    let diagnostics = sanitized_public_api_diagnostics(api);
    if diagnostics.is_empty() {
        return Ok(());
    }

    bail!("{}", format_sanitized_public_api_error(&diagnostics));
}

/// Return diagnostics for sanitized public fields, parameters, returns, functions, and methods.
pub fn sanitized_public_api_diagnostics(api: &ApiSurface) -> Vec<SanitizedPublicApiDiagnostic> {
    let mut diagnostics = Vec::new();

    for function in &api.functions {
        if function.binding_excluded {
            continue;
        }
        collect_function_diagnostics(function, &mut diagnostics);
    }

    for typ in &api.types {
        if typ.binding_excluded {
            continue;
        }
        for field in &typ.fields {
            if !field.binding_excluded {
                collect_field_diagnostic(
                    &format!("{}.{}", typ.name, field.name),
                    field,
                    &api.errors,
                    &mut diagnostics,
                );
            }
        }
        for method in &typ.methods {
            if !method.binding_excluded {
                collect_method_diagnostics(&format!("{}.{}", typ.name, method.name), method, &mut diagnostics);
            }
        }
    }

    for enum_def in &api.enums {
        if enum_def.binding_excluded {
            continue;
        }
        for variant in &enum_def.variants {
            if variant.binding_excluded {
                continue;
            }
            for field in &variant.fields {
                if !field.binding_excluded {
                    collect_field_diagnostic(
                        &format!("{}::{}.{}", enum_def.name, variant.name, field.name),
                        field,
                        &api.errors,
                        &mut diagnostics,
                    );
                }
            }
        }
    }

    for error_def in &api.errors {
        if error_def.binding_excluded {
            continue;
        }
        for variant in &error_def.variants {
            for field in &variant.fields {
                if !field.binding_excluded {
                    collect_field_diagnostic(
                        &format!("{}::{}.{}", error_def.name, variant.name, field.name),
                        field,
                        &api.errors,
                        &mut diagnostics,
                    );
                }
            }
        }
        for method in &error_def.methods {
            if !method.binding_excluded {
                collect_method_diagnostics(&format!("{}.{}", error_def.name, method.name), method, &mut diagnostics);
            }
        }
    }

    if let Some(note) = unresolved_modules_note(&api.unresolved_modules) {
        for entry in &mut diagnostics {
            entry.note = Some(note.clone());
        }
    }

    diagnostics
}

/// Build the shared, non-causal note describing every `mod` declaration this crate could not
/// resolve. Returns `None` when `unresolved` is empty, so a crate with no unresolved modules
/// gets a diagnostic and rendering byte-identical to before this note existed.
///
/// Deliberately names only the module path, the file that declares it, and the exact candidate
/// paths the extractor checked -- never the sanitized item's own type name, and never a claim
/// that this item's type is the missing module's content. ~keep
fn unresolved_modules_note(unresolved: &[UnresolvedModuleDeclaration]) -> Option<String> {
    if unresolved.is_empty() {
        return None;
    }

    let details = unresolved
        .iter()
        .map(|module| {
            let candidates = module
                .candidates
                .iter()
                .map(|candidate| candidate.display().to_string())
                .collect::<Vec<_>>()
                .join(" and ");
            format!(
                "`mod {}` declared in {} (checked {candidates})",
                module.module_path,
                module.declared_in.display()
            )
        })
        .collect::<Vec<_>>()
        .join("; ");

    Some(format!(
        "{} module declaration{} in this crate did not resolve to a source file ({details}); alef cannot tell \
         whether this item's type is one of them.",
        unresolved.len(),
        if unresolved.len() == 1 { "" } else { "s" }
    ))
}

fn collect_function_diagnostics(function: &FunctionDef, diagnostics: &mut Vec<SanitizedPublicApiDiagnostic>) {
    let path = format!("function {}", function.name);
    if function.sanitized {
        diagnostics.push(diagnostic(
            path.clone(),
            "function signature contains a sanitized parameter or return type".to_string(),
        ));
    }
    for param in &function.params {
        collect_param_diagnostic(&format!("{path} parameter {}", param.name), param, diagnostics);
    }
    if function.return_sanitized {
        diagnostics.push(diagnostic(
            format!("{path} return"),
            format!(
                "return type was sanitized to `{}`",
                type_ref_label(&function.return_type)
            ),
        ));
    }
}

fn collect_method_diagnostics(path: &str, method: &MethodDef, diagnostics: &mut Vec<SanitizedPublicApiDiagnostic>) {
    if method.sanitized {
        diagnostics.push(diagnostic(
            format!("method {path}"),
            "method signature contains a sanitized parameter or return type".to_string(),
        ));
    }
    for param in &method.params {
        collect_param_diagnostic(&format!("method {path} parameter {}", param.name), param, diagnostics);
    }
    if method.sanitized && !method.params.iter().any(|param| param.sanitized) {
        diagnostics.push(diagnostic(
            format!("method {path} return"),
            format!("return type was sanitized to `{}`", type_ref_label(&method.return_type)),
        ));
    }
}

fn collect_field_diagnostic(
    path: &str,
    field: &FieldDef,
    errors: &[ErrorDef],
    diagnostics: &mut Vec<SanitizedPublicApiDiagnostic>,
) {
    if !field.type_was_rewritten() {
        return;
    }
    let mut entry = diagnostic(
        format!("field {path}"),
        sanitized_type_reason("field type", field.original_type.as_deref(), &field.ty),
    );
    if let Some(error) = field.original_type.as_deref().and_then(|ty| named_error(ty, errors)) {
        entry.reason.push_str(&format!(
            ": `{error}` is a `thiserror` enum returned as an error, so alef binds it as an exception, not a value"
        ));
        entry.suggested_fix = "Store a separate enum without `thiserror::Error`, or mark the field or variant with \
                               #[cfg_attr(alef, alef(skip))]. An enum that is never returned as an error is bound as \
                               a value."
            .to_string();
    }
    diagnostics.push(entry);
}

/// The declared error enum that the Rust type `ty` names, at any depth of its generic arguments.
fn named_error<'a>(ty: &str, errors: &'a [ErrorDef]) -> Option<&'a str> {
    ty.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':'))
        .find_map(|token| {
            errors
                .iter()
                .find(|error| token == error.name || token == error.rust_path.replace('-', "_"))
        })
        .map(|error| error.name.as_str())
}

fn collect_param_diagnostic(path: &str, param: &ParamDef, diagnostics: &mut Vec<SanitizedPublicApiDiagnostic>) {
    if param.type_was_rewritten() {
        diagnostics.push(diagnostic(
            path.to_string(),
            sanitized_type_reason("parameter type", param.original_type.as_deref(), &param.ty),
        ));
    }
}

fn diagnostic(item_path: String, reason: String) -> SanitizedPublicApiDiagnostic {
    SanitizedPublicApiDiagnostic {
        item_path,
        reason,
        suggested_fix: SUGGESTED_FIX.to_string(),
        note: None,
    }
}

fn sanitized_type_reason(kind: &str, original_type: Option<&str>, sanitized_type: &TypeRef) -> String {
    let sanitized_type = type_ref_label(sanitized_type);
    match original_type {
        Some(original_type) => format!("{kind} `{original_type}` was sanitized to `{sanitized_type}`"),
        None => format!("{kind} was sanitized to `{sanitized_type}`"),
    }
}

fn format_sanitized_public_api_error(diagnostics: &[SanitizedPublicApiDiagnostic]) -> String {
    let mut message = String::from("public API validation failed: lossy sanitized items would be generated");
    for diagnostic in diagnostics {
        message.push_str("\n- item: ");
        message.push_str(&diagnostic.item_path);
        message.push_str("\n  reason: ");
        message.push_str(&diagnostic.reason);
        message.push_str("\n  suggested fix: ");
        message.push_str(&diagnostic.suggested_fix);
        if let Some(note) = &diagnostic.note {
            message.push_str("\n  note: ");
            message.push_str(note);
        }
    }
    message
}

fn type_ref_label(ty: &TypeRef) -> String {
    match ty {
        TypeRef::Primitive(primitive) => format!("{primitive:?}"),
        TypeRef::String => "String".to_string(),
        TypeRef::Bytes => "Vec<u8>".to_string(),
        TypeRef::Path => "PathBuf".to_string(),
        TypeRef::Json => "serde_json::Value".to_string(),
        TypeRef::Unit => "()".to_string(),
        TypeRef::Optional(inner) => format!("Option<{}>", type_ref_label(inner)),
        TypeRef::Vec(inner) => format!("Vec<{}>", type_ref_label(inner)),
        TypeRef::Map(key, value) => format!("Map<{}, {}>", type_ref_label(key), type_ref_label(value)),
        TypeRef::Named(name) => name.clone(),
        TypeRef::Duration => "Duration".to_string(),
        TypeRef::Char => "char".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef};

    fn sanitized_field(name: &str, original_type: &str) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty: TypeRef::String,
            optional: false,
            default: None,
            doc: String::new(),
            sanitized: true,
            is_boxed: false,
            type_rust_path: None,
            cfg: None,
            typed_default: None,
            core_wrapper: Default::default(),
            vec_inner_core_wrapper: Default::default(),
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
            original_type: Some(original_type.to_string()),
            version: Default::default(),
            core_field_wrapper_modeled: false,
            carried_core_eligible: None,
        }
    }

    // Regression coverage for #396: `String` is a valid placeholder the sanitizer rewrites unknown
    // types to, which means a field the source genuinely declared `String` and a field the
    // sanitizer rewrote to `String` resolve to the exact same `TypeRef`. The lossy-gate diagnostic
    // must tell them apart from the recorded rewrite (`sanitized` / `original_type`), not by
    // pattern-matching the resulting placeholder type.

    #[test]
    fn genuinely_declared_string_field_was_not_rewritten() {
        let field = FieldDef {
            name: "label".to_string(),
            ty: TypeRef::String,
            ..FieldDef::default()
        };

        assert!(
            !field.type_was_rewritten(),
            "a field genuinely declared String in the source must not be reported as rewritten"
        );
    }

    #[test]
    fn rewritten_string_field_is_detected_as_rewritten() {
        let field = sanitized_field("timeout", "Duration");

        assert!(
            field.type_was_rewritten(),
            "a field the sanitizer rewrote to String must be detectable as rewritten"
        );
    }

    #[test]
    fn distinguishes_a_genuinely_declared_string_field_from_one_rewritten_to_string() {
        let genuine_field = FieldDef {
            name: "label".to_string(),
            ty: TypeRef::String,
            ..FieldDef::default()
        };
        let rewritten_field = sanitized_field("timeout", "Duration");

        let api = ApiSurface {
            types: vec![crate::core::ir::TypeDef {
                name: "Config".to_string(),
                rust_path: "sample::Config".to_string(),
                fields: vec![genuine_field, rewritten_field],
                ..crate::core::ir::TypeDef::default()
            }],
            ..ApiSurface::default()
        };

        let diagnostics = sanitized_public_api_diagnostics(&api);

        assert_eq!(
            diagnostics.len(),
            1,
            "only the rewritten field should be reported, not the genuinely-declared String field: {diagnostics:?}"
        );
        assert_eq!(diagnostics[0].item_path, "field Config.timeout");
        assert!(
            diagnostics[0].reason.contains("Duration"),
            "the diagnostic must name the recorded original Rust type, not just the placeholder: {}",
            diagnostics[0].reason
        );
    }

    #[test]
    fn the_sanitized_note_is_absent_when_every_module_resolved() {
        let api = ApiSurface {
            types: vec![crate::core::ir::TypeDef {
                name: "Config".to_string(),
                rust_path: "sample::Config".to_string(),
                fields: vec![sanitized_field("timeout", "Duration")],
                ..crate::core::ir::TypeDef::default()
            }],
            ..ApiSurface::default()
        };

        let diagnostics = sanitized_public_api_diagnostics(&api);
        assert_eq!(diagnostics.len(), 1);
        assert!(
            diagnostics[0].note.is_none(),
            "no unresolved modules means no note: {:?}",
            diagnostics[0]
        );

        let rendered = format_sanitized_public_api_error(&diagnostics);
        let expected = format!(
            "public API validation failed: lossy sanitized items would be generated\n- item: field Config.timeout\n  \
             reason: field type `Duration` was sanitized to `String`\n  suggested fix: {SUGGESTED_FIX}"
        );
        assert_eq!(
            rendered, expected,
            "rendered error must stay byte-identical to before this note existed when nothing is unresolved"
        );
    }

    #[test]
    fn the_sanitized_note_names_the_count_without_claiming_causation() {
        let mut api = ApiSurface {
            types: vec![crate::core::ir::TypeDef {
                name: "Config".to_string(),
                rust_path: "sample::Config".to_string(),
                fields: vec![sanitized_field("timeout", "Duration")],
                ..crate::core::ir::TypeDef::default()
            }],
            ..ApiSurface::default()
        };
        api.unresolved_modules.push(UnresolvedModuleDeclaration {
            module_path: "credentials".to_string(),
            declared_in: "src/config.rs".into(),
            candidates: vec!["src/config/credentials.rs".into(), "src/credentials.rs".into()],
            declared_sources: vec![],
        });

        let diagnostics = sanitized_public_api_diagnostics(&api);
        assert_eq!(diagnostics.len(), 1);
        let note = diagnostics[0]
            .note
            .as_deref()
            .expect("a note must be present when a module is unresolved");
        assert!(note.contains("cannot tell"), "{note}");
        assert!(
            !note.contains("Duration") && !note.contains("timeout") && !note.contains("Config"),
            "the note must never claim this specific sanitized item's type came from the missing module: {note}"
        );
    }

    #[test]
    fn reports_sanitized_fields_params_returns_and_items() {
        let api = ApiSurface {
            functions: vec![FunctionDef {
                name: "render".to_string(),
                rust_path: "sample::render".to_string(),
                params: vec![ParamDef {
                    name: "request".to_string(),
                    ty: TypeRef::String,
                    sanitized: true,
                    original_type: Some("FrameworkRequest".to_string()),
                    ..ParamDef::default()
                }],
                return_type: TypeRef::String,
                sanitized: true,
                return_sanitized: true,
                ..Default::default()
            }],
            types: vec![crate::core::ir::TypeDef {
                name: "Config".to_string(),
                rust_path: "sample::Config".to_string(),
                fields: vec![sanitized_field("timeout", "Duration")],
                methods: vec![MethodDef {
                    name: "build".to_string(),
                    return_type: TypeRef::String,
                    sanitized: true,
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..ApiSurface::default()
        };

        let error = validate_no_sanitized_public_items(&api)
            .expect_err("sanitized public API items must fail validation")
            .to_string();

        assert!(error.contains("item: function render"), "{error}");
        assert!(error.contains("item: function render parameter request"), "{error}");
        assert!(error.contains("item: function render return"), "{error}");
        assert!(error.contains("item: field Config.timeout"), "{error}");
        assert!(error.contains("item: method Config.build"), "{error}");
        assert!(error.contains("item: method Config.build return"), "{error}");
        assert!(error.contains("suggested fix:"), "{error}");
    }

    #[test]
    fn allows_items_explicitly_binding_excluded() {
        let mut excluded_field = sanitized_field("internal", "InternalType");
        excluded_field.binding_excluded = true;

        let api = ApiSurface {
            types: vec![crate::core::ir::TypeDef {
                name: "Config".to_string(),
                rust_path: "sample::Config".to_string(),
                original_rust_path: String::new(),
                fields: vec![excluded_field],
                methods: vec![MethodDef {
                    name: "internal".to_string(),
                    params: Vec::new(),
                    return_type: TypeRef::String,
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: None,
                    doc: String::new(),
                    receiver: None,
                    cfg: None,
                    sanitized: true,
                    trait_source: None,
                    returns_ref: false,
                    returns_cow: false,
                    return_newtype_wrapper: None,
                    has_default_impl: false,
                    binding_excluded: true,
                    binding_exclusion_reason: Some("test exclusion".to_string()),
                    version: Default::default(),
                }],
                is_opaque: false,
                is_clone: false,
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
                super_traits: Vec::new(),
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_variant_wrapper: false,
                has_lifetime_params: false,
                has_private_fields: false,
                private_fields: Vec::new(),
                version: Default::default(),
            }],
            functions: vec![FunctionDef {
                name: "internal_fn".to_string(),
                rust_path: "sample::internal_fn".to_string(),
                original_rust_path: String::new(),
                params: Vec::new(),
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: None,
                doc: String::new(),
                cfg: None,
                sanitized: true,
                return_sanitized: true,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                binding_excluded: true,
                binding_exclusion_reason: Some("test exclusion".to_string()),
                version: Default::default(),
            }],
            ..ApiSurface::default()
        };

        validate_no_sanitized_public_items(&api).expect("binding-excluded sanitized items must be allowed");
    }

    #[test]
    fn reports_sanitized_enum_and_error_variant_fields() {
        let api = ApiSurface {
            enums: vec![EnumDef {
                serde_deny_unknown_fields: false,
                serde_variant_field_aliases: Default::default(),
                serde_variant_write_only_fields: Default::default(),
                is_non_exhaustive: false,
                name: "Event".to_string(),
                rust_path: "sample::Event".to_string(),
                original_rust_path: String::new(),
                variants: vec![EnumVariant {
                    name: "Created".to_string(),
                    fields: vec![sanitized_field("payload", "InternalPayload")],
                    ..EnumVariant::default()
                }],
                methods: vec![],
                doc: String::new(),
                cfg: None,
                is_copy: false,
                has_serde: false,
                has_default: false,
                serde_content: None,
                serde_tag: None,
                serde_untagged: false,
                serde_rename_all: None,
                rename_all_fields: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                excluded_variants: vec![],
                is_clone: false,
                version: Default::default(),
            }],
            errors: vec![ErrorDef {
                exception_base: None,
                name: "Error".to_string(),
                rust_path: "sample::Error".to_string(),
                original_rust_path: String::new(),
                variants: vec![ErrorVariant {
                    doc_hidden: false,
                    error_code: None,
                    name: "Invalid".to_string(),
                    message_template: None,
                    fields: vec![sanitized_field("source", "InternalError")],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: false,
                    is_tuple: false,
                    doc: String::new(),
                }],
                doc: String::new(),
                methods: Vec::new(),
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            }],
            ..ApiSurface::default()
        };

        let paths: Vec<_> = sanitized_public_api_diagnostics(&api)
            .into_iter()
            .map(|diagnostic| diagnostic.item_path)
            .collect();

        assert_eq!(
            paths,
            vec!["field Event::Created.payload", "field Error::Invalid.source"]
        );
    }

    #[test]
    fn skips_binding_excluded_enum_variants_with_sanitized_fields() {
        // Regression: a variant marked `#[cfg_attr(alef, alef(skip))]` or
        // `#[doc(hidden)]` wraps an internal type that sanitizes to String.  The
        let excluded_variant = EnumVariant {
            name: "Code".to_string(),
            fields: vec![sanitized_field("_0", "CodeMetadataInner")],
            binding_excluded: true,
            binding_exclusion_reason: Some("alef(skip)".to_string()),
            ..EnumVariant::default()
        };
        let public_variant = EnumVariant {
            name: "Document".to_string(),
            ..EnumVariant::default()
        };

        let api = ApiSurface {
            enums: vec![EnumDef {
                serde_deny_unknown_fields: false,
                serde_variant_field_aliases: Default::default(),
                serde_variant_write_only_fields: Default::default(),
                is_non_exhaustive: false,
                name: "FormatMetadata".to_string(),
                rust_path: "sample::FormatMetadata".to_string(),
                original_rust_path: String::new(),
                variants: vec![excluded_variant, public_variant],
                methods: vec![],
                doc: String::new(),
                cfg: None,
                is_copy: false,
                has_serde: false,
                has_default: false,
                serde_content: None,
                serde_tag: None,
                serde_untagged: false,
                serde_rename_all: None,
                rename_all_fields: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                excluded_variants: vec![],
                is_clone: false,
                version: Default::default(),
            }],
            ..ApiSurface::default()
        };

        let diagnostics = sanitized_public_api_diagnostics(&api);
        assert!(
            diagnostics.is_empty(),
            "binding-excluded variant must not produce diagnostics; got: {diagnostics:?}"
        );
    }

    fn sanitized_surface(source: &str) -> ApiSurface {
        let directory = tempfile::tempdir().expect("temp dir");
        let path = directory.path().join("lib.rs");
        std::fs::write(&path, source).expect("write source");
        let mut api = crate::extract::extractor::extract(&[path.as_path()], "sample", "0.1.0", None).expect("extract");
        crate::cli::pipeline::sanitize_binding_projection(&mut api);
        api
    }

    #[test]
    fn should_explain_a_thiserror_enum_used_as_a_payload() {
        let api = sanitized_surface(
            "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
             #[derive(Debug)] pub enum BuildError { Config(ConfigError) }\n\
             #[derive(Debug, thiserror::Error)] pub enum RunError { #[error(transparent)] Config(#[from] ConfigError) }\n\
             pub struct Report { pub failures: Vec<ConfigError> }",
        );

        let diagnostics = sanitized_public_api_diagnostics(&api);

        let paths: Vec<_> = diagnostics.iter().map(|entry| entry.item_path.as_str()).collect();
        assert_eq!(
            paths,
            [
                "field Report.failures",
                "field BuildError::Config._0",
                "field RunError::Config._0"
            ]
        );
        for entry in &diagnostics {
            assert!(
                entry.reason.ends_with(
                    "`ConfigError` is a `thiserror` enum returned as an error, so alef binds it as an exception, not a value"
                ),
                "{}",
                entry.reason
            );
            assert!(
                entry
                    .suggested_fix
                    .starts_with("Store a separate enum without `thiserror::Error`"),
                "{}",
                entry.suggested_fix
            );
        }
    }

    #[test]
    fn should_keep_the_generic_fix_for_a_payload_that_is_not_an_error_enum() {
        let api = sanitized_surface("pub struct Report { pub failure: Unknown }");

        let diagnostics = sanitized_public_api_diagnostics(&api);

        assert_eq!(diagnostics.len(), 1);
        assert_eq!(diagnostics[0].suggested_fix, SUGGESTED_FIX);
        assert!(
            !diagnostics[0].reason.contains("thiserror"),
            "{}",
            diagnostics[0].reason
        );
    }

    #[test]
    fn should_accept_a_skipped_error_payload_in_an_error_variant() {
        let api = sanitized_surface(
            "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
             #[derive(Debug, thiserror::Error)] pub enum RunError { #[error(transparent)] \
             Config(#[from] #[cfg_attr(alef, alef(skip))] ConfigError) }",
        );

        assert_eq!(sanitized_public_api_diagnostics(&api), []);
    }
}
