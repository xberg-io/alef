//! Helper functions for Kotlin code generation.
//!
//! Provides utilities for documentation emission and type/name formatting.

use crate::core::config::Language;
use crate::core::ir::VersionAnnotation;
use crate::docs::clean_doc;

/// Emit cleaned KDoc documentation for a declaration in ktfmt-canonical format.
///
/// Cleans Rust-specific doc strings and formats as KDoc (/** ... */), collapsing
/// short comments to single-line format when they fit within ktfmt's 100-character
/// line width limit. This ensures generated code requires no post-processing by ktfmt.
pub(crate) fn emit_cleaned_kdoc(out: &mut String, doc: &str, indent: &str) {
    if doc.is_empty() {
        return;
    }
    let cleaned = clean_doc(doc, Language::Kotlin);
    crate::codegen::doc_emission::emit_kdoc_ktfmt_canonical(out, &cleaned, indent);
}

/// Emit KDoc (including a `@deprecated` tag) plus the native `@Deprecated("...")`
/// annotation for a declaration carrying [`VersionAnnotation::deprecated`].
///
/// The annotation is emitted even when the declaration has no doc string, so the
/// compiler and IDE see the deprecation either way.
pub(crate) fn emit_kdoc_for_item(out: &mut String, doc: &str, version: &VersionAnnotation, indent: &str) {
    let message = version
        .deprecated
        .as_ref()
        .map(|dep| crate::codegen::doc_emission::deprecation_message(dep));
    if doc.is_empty() && message.is_none() {
        return;
    }

    let mut body = doc.to_string();
    if let Some(message) = &message {
        if !body.is_empty() {
            body.push_str("\n\n");
        }
        body.push_str("@deprecated ");
        body.push_str(&message.replace('\n', " ").replace('\r', " "));
    }
    emit_cleaned_kdoc(out, &body, indent);

    emit_deprecated_annotation(out, version, indent);
}

/// Emit only the native `@Deprecated("...")` annotation, for declarations that
/// carry hand-written line comments rather than KDoc.
pub(crate) fn emit_deprecated_annotation(out: &mut String, version: &VersionAnnotation, indent: &str) {
    let Some(dep) = version.deprecated.as_ref() else {
        return;
    };
    let message = crate::codegen::doc_emission::deprecation_message(dep);
    let escaped = crate::codegen::doc_emission::escape_quoted_message(&message).replace('$', "\\$");
    out.push_str(indent);
    out.push_str("@Deprecated(\"");
    out.push_str(&escaped);
    out.push_str("\")\n");
}
