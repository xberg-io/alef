//! Central validation diagnostics for generation inputs and backend readiness.
//!
//! Validation should happen between config/extraction resolution and backend
//! emission. This module provides the shared diagnostic shape; individual
//! validators can stay close to the subsystem they understand while returning
//! structured reports here.

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use crate::extract::validation::sanitized_public_api_diagnostics;
use ahash::AHashSet;

mod method_excludes;
mod newtype_metadata;
mod readiness;
mod since_version;
mod trait_bridge_carrier;

use newtype_metadata::newtype_metadata_diagnostics;
use readiness::backend_readiness_diagnostics;
use since_version::since_version_diagnostics;
use std::fmt;
pub use trait_bridge_carrier::trait_bridge_carrier_diagnostics;

/// Validation severity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationSeverity {
    Warning,
    Error,
}

impl fmt::Display for ValidationSeverity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Warning => f.write_str("warning"),
            Self::Error => f.write_str("error"),
        }
    }
}

/// Stable validation diagnostic code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationCode {
    UnknownNamedType,
    UnsupportedGenericItem,
    LossySanitizedSurface,
    MissingPublishMetadata,
    UnsupportedBackendCapability,
    TraitBridgeCarrierUnavailable,
    SerdeMetadataIncomplete,
    JsonValueResolutionAmbiguous,
    BackendStubPath,
    UnconsumedConfig,
    UnreadableFieldDefault,
    SerdeContainerConversionUnsupported,
    InvalidNewtypeMetadata,
    SinceNewerThanCrateVersion,
    SinceVersionUnparseable,
    UnresolvedModuleDeclaration,
    UnsupportedBorrowShape,
}

/// Diagnostics that are never safe to suppress globally.
pub fn is_critical_unsuppressible(code: ValidationCode) -> bool {
    matches!(
        code,
        ValidationCode::UnsupportedGenericItem | ValidationCode::InvalidNewtypeMetadata
    )
}

impl fmt::Display for ValidationCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownNamedType => f.write_str("unknown_named_type"),
            Self::UnsupportedGenericItem => f.write_str("unsupported_generic_item"),
            Self::LossySanitizedSurface => f.write_str("lossy_sanitized_surface"),
            Self::MissingPublishMetadata => f.write_str("missing_publish_metadata"),
            Self::UnsupportedBackendCapability => f.write_str("unsupported_backend_capability"),
            Self::TraitBridgeCarrierUnavailable => f.write_str("trait_bridge_carrier_unavailable"),
            Self::SerdeMetadataIncomplete => f.write_str("serde_metadata_incomplete"),
            Self::JsonValueResolutionAmbiguous => f.write_str("json_value_resolution_ambiguous"),
            Self::BackendStubPath => f.write_str("backend_stub_path"),
            Self::UnconsumedConfig => f.write_str("unconsumed_config"),
            Self::UnreadableFieldDefault => f.write_str("unreadable_field_default"),
            Self::SerdeContainerConversionUnsupported => f.write_str("serde_container_conversion_unsupported"),
            Self::InvalidNewtypeMetadata => f.write_str("invalid_newtype_metadata"),
            Self::SinceNewerThanCrateVersion => f.write_str("since_newer_than_crate_version"),
            Self::SinceVersionUnparseable => f.write_str("since_version_unparseable"),
            Self::UnresolvedModuleDeclaration => f.write_str("unresolved_module_declaration"),
            Self::UnsupportedBorrowShape => f.write_str("unsupported_borrow_shape"),
        }
    }
}

/// One structured validation issue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationDiagnostic {
    pub severity: ValidationSeverity,
    pub code: ValidationCode,
    pub crate_name: String,
    pub language: Option<Language>,
    pub item_path: Option<String>,
    pub reason: String,
    pub suggested_fix: String,
    /// A non-causal, best-effort note attached to some diagnostics (currently only
    /// [`ValidationCode::LossySanitizedSurface`]) -- see
    /// [`crate::extract::validation::SanitizedPublicApiDiagnostic::note`].
    pub note: Option<String>,
}

impl ValidationDiagnostic {
    pub fn error(
        code: ValidationCode,
        crate_name: impl Into<String>,
        item_path: impl Into<Option<String>>,
        reason: impl Into<String>,
        suggested_fix: impl Into<String>,
    ) -> Self {
        Self {
            severity: ValidationSeverity::Error,
            code,
            crate_name: crate_name.into(),
            language: None,
            item_path: item_path.into(),
            reason: reason.into(),
            suggested_fix: suggested_fix.into(),
            note: None,
        }
    }

    pub fn warning(
        code: ValidationCode,
        crate_name: impl Into<String>,
        language: Option<Language>,
        item_path: impl Into<Option<String>>,
        reason: impl Into<String>,
        suggested_fix: impl Into<String>,
    ) -> Self {
        Self {
            severity: ValidationSeverity::Warning,
            code,
            crate_name: crate_name.into(),
            language,
            item_path: item_path.into(),
            reason: reason.into(),
            suggested_fix: suggested_fix.into(),
            note: None,
        }
    }
}

impl fmt::Display for ValidationDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}:{}] crate `{}`", self.severity, self.code, self.crate_name)?;
        if let Some(language) = self.language {
            write!(f, " language `{language}`")?;
        }
        if let Some(item_path) = &self.item_path {
            write!(f, " item `{item_path}`")?;
        }
        write!(f, ": {} Suggested fix: {}", self.reason, self.suggested_fix)?;
        if let Some(note) = &self.note {
            write!(f, " Note: {note}")?;
        }
        Ok(())
    }
}

/// Collected validation diagnostics.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValidationReport {
    pub diagnostics: Vec<ValidationDiagnostic>,
}

impl ValidationReport {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, diagnostic: ValidationDiagnostic) {
        self.diagnostics.push(diagnostic);
    }

    pub fn extend(&mut self, diagnostics: impl IntoIterator<Item = ValidationDiagnostic>) {
        self.diagnostics.extend(diagnostics);
    }

    pub fn is_empty(&self) -> bool {
        self.diagnostics.is_empty()
    }

    pub fn has_errors(&self) -> bool {
        self.diagnostics
            .iter()
            .any(|diagnostic| diagnostic.severity == ValidationSeverity::Error)
    }

    pub fn errors(&self) -> impl Iterator<Item = &ValidationDiagnostic> {
        self.diagnostics
            .iter()
            .filter(|diagnostic| diagnostic.severity == ValidationSeverity::Error)
    }

    pub fn format_errors(&self) -> String {
        let mut message = String::from("validation failed");
        for diagnostic in self.errors() {
            message.push_str("\n- ");
            message.push_str(&diagnostic.to_string());
        }
        message
    }
}

/// Borrowed API surface that has passed central validation.
///
/// Public generation facades should accept this type so callers cannot
/// accidentally feed lossy or unsupported IR directly into backend emission.
#[derive(Debug, Clone, Copy)]
pub struct ValidatedApiSurface<'a> {
    api: &'a ApiSurface,
}

impl<'a> ValidatedApiSurface<'a> {
    pub fn new(api: &'a ApiSurface, suppress_codes: &[String]) -> Result<Self, ValidationReport> {
        Self::new_with_bridged_traits(api, suppress_codes, &AHashSet::new())
    }

    pub fn new_with_bridged_traits(
        api: &'a ApiSurface,
        suppress_codes: &[String],
        bridged_trait_names: &AHashSet<&str>,
    ) -> Result<Self, ValidationReport> {
        Self::new_for_resolved_languages(api, suppress_codes, bridged_trait_names, None)
    }

    /// [`Self::new_for_resolved_languages`], honoring the per-language excludes in `config`.
    pub(crate) fn new_for_config(
        api: &'a ApiSurface,
        config: &ResolvedCrateConfig,
        bridged_trait_names: &AHashSet<&str>,
        languages: &[Language],
    ) -> Result<Self, ValidationReport> {
        let report = validate_api_surface_for_config(api, bridged_trait_names, config, languages);
        Self::from_report(api, report, &config.suppress_validation_codes)
    }

    /// [`Self::new_with_bridged_traits`], scoped to the languages this run resolves.
    pub fn new_for_resolved_languages(
        api: &'a ApiSurface,
        suppress_codes: &[String],
        bridged_trait_names: &AHashSet<&str>,
        resolved_languages: Option<&[Language]>,
    ) -> Result<Self, ValidationReport> {
        let report = validate_api_surface_for_resolved_languages(api, bridged_trait_names, resolved_languages);
        Self::from_report(api, report, suppress_codes)
    }

    fn from_report(
        api: &'a ApiSurface,
        report: ValidationReport,
        suppress_codes: &[String],
    ) -> Result<Self, ValidationReport> {
        let fatal = report.errors().any(|diagnostic| {
            is_critical_unsuppressible(diagnostic.code)
                || !suppress_codes.iter().any(|code| code == &diagnostic.code.to_string())
        });
        if fatal { Err(report) } else { Ok(Self { api }) }
    }

    /// Re-wrap a surface **derived from an already-validated one** without revalidating.
    ///
    /// # Precondition
    ///
    /// `api` must be the output of a transform that can only *remove* from a surface this
    /// type already accepted. Validation reports errors about what a surface contains, so a
    /// subtractive transform cannot introduce one; an additive or rewriting transform can,
    /// and must go back through [`Self::new_with_bridged_traits`].
    ///
    /// The one caller is the generation pipeline's per-language carrier prune, which marks
    /// fields `binding_excluded` and changes nothing else. Revalidating there instead would
    /// re-emit every diagnostic once per target language on an ordinary run. ~keep
    pub(crate) fn from_subtractive_projection(api: &'a ApiSurface) -> Self {
        Self { api }
    }

    pub fn api(&self) -> &'a ApiSurface {
        self.api
    }
}

/// Validate the extracted public API surface before backend generation.
pub fn validate_api_surface(api: &ApiSurface) -> ValidationReport {
    validate_api_surface_with_bridged_traits(api, &AHashSet::new())
}

/// Validate the extracted public API surface before backend generation, allowing
/// excluded-type substitution only for traits with explicit bridge config.
///
/// Diagnostics whose relevance depends on which languages this run resolves (see
/// [`ValidationCode::SerdeContainerConversionUnsupported`]) fire unconditionally through this
/// entry point, matching prior behavior for the many callers (mostly tests) that do not know
/// the resolved language set. Callers that do know it should call
/// [`validate_api_surface_for_resolved_languages`] instead, so such diagnostics can be scoped
/// to the languages they actually affect. ~keep
pub fn validate_api_surface_with_bridged_traits(
    api: &ApiSurface,
    bridged_trait_names: &AHashSet<&str>,
) -> ValidationReport {
    validate_api_surface_for_resolved_languages(api, bridged_trait_names, None)
}

/// Same as [`validate_api_surface_with_bridged_traits`], additionally scoping any diagnostic
/// whose relevance depends on which languages this run resolves. Pass `None` for
/// `resolved_languages` to get that function's unscoped (always-fire) behavior.
pub fn validate_api_surface_for_resolved_languages(
    api: &ApiSurface,
    bridged_trait_names: &AHashSet<&str>,
    resolved_languages: Option<&[Language]>,
) -> ValidationReport {
    validate_api_surface_omitting(api, bridged_trait_names, resolved_languages, &|_, _| false)
}

/// [`validate_api_surface_for_resolved_languages`], honoring the per-language excludes in `config`.
pub(crate) fn validate_api_surface_for_config(
    api: &ApiSurface,
    bridged_trait_names: &AHashSet<&str>,
    config: &ResolvedCrateConfig,
    languages: &[Language],
) -> ValidationReport {
    validate_api_surface_omitting(api, bridged_trait_names, Some(languages), &|type_name, method_name| {
        !languages.is_empty()
            && languages
                .iter()
                .all(|&language| method_excludes::omits_method(config, language, type_name, method_name))
    })
}

fn validate_api_surface_omitting(
    api: &ApiSurface,
    bridged_trait_names: &AHashSet<&str>,
    resolved_languages: Option<&[Language]>,
    omitted: &dyn Fn(&str, &str) -> bool,
) -> ValidationReport {
    let mut report = ValidationReport::new();
    report.extend(
        sanitized_public_api_diagnostics(api)
            .into_iter()
            .map(|diagnostic| ValidationDiagnostic {
                note: diagnostic.note.clone(),
                ..ValidationDiagnostic::error(
                    ValidationCode::LossySanitizedSurface,
                    api.crate_name.clone(),
                    Some(diagnostic.item_path),
                    diagnostic.reason,
                    diagnostic.suggested_fix,
                )
            }),
    );
    report.extend(unresolved_module_diagnostics(api));
    report.extend(newtype_metadata_diagnostics(api, omitted));
    report.extend(api.unsupported_public_items.iter().map(|item| {
        ValidationDiagnostic::error(
            ValidationCode::UnsupportedGenericItem,
            api.crate_name.clone(),
            Some(item.item_path.clone()),
            format!(
                "{} `{}` is unsupported: {}",
                item.item_kind, item.item_path, item.reason
            ),
            item.suggested_fix.clone(),
        )
    }));
    report.extend(backend_readiness_diagnostics(
        api,
        bridged_trait_names,
        resolved_languages,
    ));
    report.extend(since_version_diagnostics(api));
    report
}

/// One standalone warning per `mod x;` declaration the extractor could not resolve to a source
/// file, regardless of whether anything downstream was sanitized as a result. See
/// [`crate::core::ir::UnresolvedModuleDeclaration`] -- this never claims that a specific
/// sanitized item came from the missing module, only that resolution failed and where alef
/// looked.
fn unresolved_module_diagnostics(api: &ApiSurface) -> Vec<ValidationDiagnostic> {
    api.unresolved_modules
        .iter()
        .map(|unresolved| {
            let mod_name = unresolved
                .module_path
                .rsplit("::")
                .next()
                .unwrap_or(&unresolved.module_path);
            let candidates = unresolved
                .candidates
                .iter()
                .map(|candidate| candidate.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            ValidationDiagnostic::warning(
                ValidationCode::UnresolvedModuleDeclaration,
                api.crate_name.clone(),
                None,
                Some(unresolved.module_path.clone()),
                format!(
                    "`mod {mod_name}` declared in {} did not resolve to a source file at either \
                     checked path: {candidates}",
                    unresolved.declared_in.display()
                ),
                "verify the module's source file exists at one of the checked paths, check for a stale or \
                 partially-vendored checkout, or correct this crate's `sources` entry in alef.toml"
                    .to_string(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
