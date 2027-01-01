//! Whether rendered code refers to a name, for deciding which imports it needs.

use std::iter::Peekable;
use std::str::Chars;

/// Whether `source` uses `needle` as code: outside comments and string literals, and not as the
/// tail of a longer name or a member (`.extractFile(` is not a use of `File(`). An interpolated
/// `${..}` expression in a string counts as code.
pub(crate) fn code_references(source: &str, needle: &str) -> bool {
    let mut code = String::new();
    scan_code(&mut source.chars().peekable(), &mut code, false);
    code.match_indices(needle).any(|(at, _)| {
        !code[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '.' | '$'))
    })
}

/// Copy code into `out` until the end of input, or the `}` closing an interpolation.
fn scan_code(chars: &mut Peekable<Chars<'_>>, out: &mut String, interpolation: bool) {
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
                skip_string(chars, out, c, raw);
                out.push(' ');
            }
            '}' if interpolation && depth == 0 => return,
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
fn skip_string(chars: &mut Peekable<Chars<'_>>, out: &mut String, quote: char, raw: bool) {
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
            '$' if !raw && chars.next_if_eq(&'{').is_some() => {
                out.push(' ');
                scan_code(chars, out, true);
                out.push(' ');
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::code_references;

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
        for source in [
            "base64.StdEncoding",
            "f(\"//\", base64.x)",
            "'${base64.decode({1})}'",
            "x(\n// it's\nbase64.y)",
        ] {
            assert!(code_references(source, "base64."), "{source}");
        }
    }
}
