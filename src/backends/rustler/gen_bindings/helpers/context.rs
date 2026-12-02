use crate::backends::rustler::elixir_escape::escape_elixir_string_literal;
use crate::core::config::ResolvedCrateConfig;
use crate::core::ir::VersionAnnotation;
use heck::ToPascalCase;

/// Render the first doc line for an Elixir function wrapper, appending the
/// deprecation note when the IR marks it deprecated.
///
/// Returns `(doc_first, deprecated)` where `deprecated` is empty for a
/// non-deprecated item. Both values are escaped for a double-quoted Elixir
/// literal, so a note ending in `\` or containing `#{` cannot break out of
/// `@doc "..."` / `@deprecated "..."`.
pub(in crate::backends::rustler::gen_bindings) fn doc_first_with_deprecation(
    doc: &str,
    version: &VersionAnnotation,
) -> (String, String) {
    let first = doc.lines().next().unwrap_or("").trim();
    match &version.deprecated {
        Some(dep) => {
            let message = crate::codegen::doc_emission::deprecation_message(dep);
            let note = format!("Deprecated: {message}");
            let rendered = if first.is_empty() {
                note
            } else {
                format!("{first} {note}")
            };
            (
                escape_elixir_string_literal(&rendered),
                escape_elixir_string_literal(&message),
            )
        }
        None => (escape_elixir_string_literal(first), String::new()),
    }
}

/// Get module name and prefix from config or derive from crate name.
pub(in crate::backends::rustler::gen_bindings) fn get_module_info(
    _api: &crate::core::ir::ApiSurface,
    config: &ResolvedCrateConfig,
) -> (String, String) {
    let app_name = config.elixir_app_name();
    let module_prefix = app_name.to_pascal_case();
    (app_name, module_prefix)
}

/// Emit an Elixir documentation attribute (`@moduledoc`, `@typedoc`, `@doc`).
///
/// Multi-line docs use the heredoc form `@attr """ ... """`. Single-line docs use the
/// inline quoted form `@attr "..."`. Empty docs emit nothing (caller is expected to
/// fall back to `@moduledoc false` separately when wanted).
///
/// The `indent` string is prepended to every emitted line so the helper can be used
/// inside `defmodule` blocks (2-space indent) or at module scope.
pub(in crate::backends::rustler::gen_bindings) fn emit_elixir_doc_attr(
    out: &mut String,
    attr: &str,
    doc: &str,
    indent: &str,
) {
    if doc.trim().is_empty() {
        return;
    }
    let trimmed = doc.trim_end_matches('\n');
    if !trimmed.contains('\n') {
        let escaped = escape_elixir_string_literal(trimmed);
        out.push_str(indent);
        out.push('@');
        out.push_str(attr);
        out.push_str(" \"");
        out.push_str(&escaped);
        out.push_str("\"\n");
        return;
    }
    out.push_str(indent);
    out.push('@');
    out.push_str(attr);
    out.push_str(" \"\"\"\n");
    for line in trimmed.lines() {
        let safe = escape_elixir_heredoc_line(line);
        if safe.is_empty() {
            out.push('\n');
        } else {
            out.push_str(indent);
            out.push_str(&safe);
            out.push('\n');
        }
    }
    out.push_str(indent);
    out.push_str("\"\"\"\n");
}

/// Escape one heredoc line: backslashes and `#` are neutralized so `\` cannot
/// escape the closing delimiter and `#{...}` stays literal text, while ordinary
/// quotes stay readable and `"""` is split so it cannot close the heredoc early.
fn escape_elixir_heredoc_line(line: &str) -> String {
    let mut escaped = String::with_capacity(line.len());
    for character in line.chars() {
        match character {
            '\\' => escaped.push_str("\\\\"),
            '#' => escaped.push_str("\\#"),
            control if control.is_control() => escaped.push_str(&format!("\\u{{{:x}}}", control as u32)),
            other => escaped.push(other),
        }
    }
    escaped.replace("\"\"\"", "\"\" \"")
}

#[cfg(test)]
mod tests {
    use super::{doc_first_with_deprecation, emit_elixir_doc_attr};
    use crate::core::ir::{DeprecationInfo, VersionAnnotation};

    fn deprecated(note: &str) -> VersionAnnotation {
        VersionAnnotation {
            deprecated: Some(DeprecationInfo {
                since: None,
                note: Some(note.to_string()),
            }),
            ..Default::default()
        }
    }

    #[test]
    fn doc_first_escapes_trailing_backslash_and_interpolation_in_deprecated_note() {
        let (doc_first, deprecated) = doc_first_with_deprecation("Run the engine.", &deprecated(r"use #{1 + 1} and \"));

        assert_eq!(deprecated, r"use \#{1 + 1} and \\");
        assert!(
            doc_first.ends_with(r"Deprecated: use \#{1 + 1} and \\"),
            "doc first must escape interpolation and the trailing backslash: {doc_first}"
        );
    }

    #[test]
    fn doc_first_escapes_backslash_in_non_deprecated_first_line() {
        let (doc_first, deprecated) = doc_first_with_deprecation(r"Path C:\temp", &VersionAnnotation::default());

        assert_eq!(doc_first, r"Path C:\\temp");
        assert!(deprecated.is_empty());
    }

    #[test]
    fn heredoc_doc_escapes_interpolation_and_backslash() {
        let mut out = String::new();
        emit_elixir_doc_attr(&mut out, "doc", "Path: C:\\temp\nValue: #{1 + 1}", "  ");

        assert!(out.contains(r"Path: C:\\temp"), "{out}");
        assert!(out.contains(r"Value: \#{1 + 1}"), "{out}");
    }
}
