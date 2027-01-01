//! Whether rendered code refers to a name, for deciding which imports it needs.

use std::iter::Peekable;
use std::str::Chars;

/// Whether Go `source` uses `needle` as code: outside comments and string literals, and not as
/// the tail of a longer name or a member (`.extractFile(` is not a use of `File(`).
pub(crate) fn code_references(source: &str, needle: &str) -> bool {
    references(source, needle, false)
}

/// [`code_references`] for Dart, where an interpolated `${..}` expression in a string is code.
pub(crate) fn dart_code_references(source: &str, needle: &str) -> bool {
    references(source, needle, true)
}

fn references(source: &str, needle: &str, interpolates: bool) -> bool {
    let mut code = String::new();
    scan_code(&mut source.chars().peekable(), &mut code, interpolates, false);
    code.match_indices(needle).any(|(at, _)| {
        !code[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '$'))
    })
}

/// Copy code into `out` until the end of input, or, `nested` in a string, the closing `}`.
fn scan_code(chars: &mut Peekable<Chars<'_>>, out: &mut String, interpolates: bool, nested: bool) {
    let mut depth = 0usize;
    while let Some(c) = chars.next() {
        match c {
            '/' if chars.peek() == Some(&'/') => {
                chars.find(|&c| c == '\n');
                out.push('\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut previous = ' ';
                chars.find(|&c| std::mem::replace(&mut previous, c) == '*' && c == '/');
                out.push(' ');
            }
            '"' | '\'' | '`' => {
                let raw = c == '`' || out.ends_with('r');
                skip_string(chars, out, c, interpolates && !raw, raw);
                out.push(' ');
            }
            '}' if nested && depth == 0 => return,
            _ => {
                depth = match c {
                    '{' => depth + 1,
                    '}' => depth.saturating_sub(1),
                    _ => depth,
                };
                out.push(c);
            }
        }
    }
}

/// Consume a string literal whose opening `quote` has been read, including a triple-quoted one.
fn skip_string(chars: &mut Peekable<Chars<'_>>, out: &mut String, quote: char, interpolates: bool, raw: bool) {
    let mut closing = 1;
    if quote != '`' && chars.peek() == Some(&quote) {
        chars.next();
        if chars.next_if_eq(&quote).is_none() {
            return;
        }
        closing = 3;
    }
    let mut seen = 0;
    while let Some(c) = chars.next() {
        seen = if c == quote { seen + 1 } else { 0 };
        if seen == closing {
            return;
        }
        match c {
            '\\' if !raw => {
                chars.next();
            }
            '$' if interpolates && chars.next_if_eq(&'{').is_some() => {
                out.push(' ');
                scan_code(chars, out, true, true);
                out.push(' ');
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{code_references, dart_code_references};

    #[test]
    fn a_go_string_does_not_interpolate() {
        assert!(!code_references(r#"x := "${os.Args}""#, "os."));
        assert!(code_references(r#"x := "${"; os.Exit(1)"#, "os."));
    }

    #[test]
    fn only_code_counts_as_a_use() {
        for source in [
            r#"x := "base64.""#,
            "x := `a\\` // base64.",
            "/* base64. */ y()",
            r#"a = 'it''s' "\" base64." r'\' "#,
            r#"a = '''it's base64.''';"#,
            "mybase64.x(); a.base64.y()",
        ] {
            assert!(!code_references(source, "base64."), "{source}");
        }
        assert!(dart_code_references("'${base64.decode({1})}'", "base64."));
        for source in ["base64.StdEncoding", "f(\"//\", base64.x)", "x(\n// it's\nbase64.y)"] {
            assert!(code_references(source, "base64."), "{source}");
        }
    }
}
