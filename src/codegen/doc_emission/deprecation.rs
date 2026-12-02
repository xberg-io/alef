//! Native deprecation markers derived from the IR's [`DeprecationInfo`].
//!
//! Backends use [`deprecation_message`] as the single source of truth for the text
//! they put in `@Deprecated(...)`, `@deprecated`, `warnings.warn(...)` and
//! `@deprecated "..."`, so the wording cannot drift between languages.

use crate::core::ir::DeprecationInfo;

/// Human-readable deprecation message: the note when present, else a
/// `Deprecated since <since>` / `Deprecated` fallback.
///
/// Mirrors the wording the docs-site `enum_render` uses for variant notices.
pub fn deprecation_message(info: &DeprecationInfo) -> String {
    let since = info.since.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let note = info.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    match (since, note) {
        (Some(since), Some(note)) => format!("Deprecated since {since}: {note}"),
        (Some(since), None) => format!("Deprecated since {since}"),
        (None, Some(note)) => note.to_string(),
        (None, None) => "Deprecated".to_string(),
    }
}

/// Collapse a message to a single line and escape it for a double-quoted host
/// string literal (Kotlin, Elixir, Python).
pub fn escape_quoted_message(message: &str) -> String {
    message
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', " ")
        .replace('\r', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_and_since_form_the_message() {
        let info = DeprecationInfo {
            since: Some("1.2.0".to_string()),
            note: Some("use `new_api` instead".to_string()),
        };
        assert_eq!(
            deprecation_message(&info),
            "Deprecated since 1.2.0: use `new_api` instead"
        );
    }

    #[test]
    fn empty_note_falls_back_to_since_then_plain_deprecated() {
        let with_since = DeprecationInfo {
            since: Some("2.0".to_string()),
            note: Some("  ".to_string()),
        };
        assert_eq!(deprecation_message(&with_since), "Deprecated since 2.0");

        let bare = DeprecationInfo {
            since: None,
            note: None,
        };
        assert_eq!(deprecation_message(&bare), "Deprecated");
    }

    #[test]
    fn quoted_escaping_keeps_the_message_on_one_line() {
        assert_eq!(escape_quoted_message("say \"hi\"\nnow"), "say \\\"hi\\\" now");
    }
}
