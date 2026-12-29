//! Locate the `cfg` sites of Rust source, leaving comments and literals alone.

use super::predicate::Predicate;
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
enum Site {
    Cfg,
    CfgAttr,
    Macro,
}

const SITES: [(&str, Site); 5] = [
    ("#[cfg(", Site::Cfg),
    ("#![cfg(", Site::Cfg),
    ("#[cfg_attr(", Site::CfgAttr),
    ("#![cfg_attr(", Site::CfgAttr),
    ("cfg!(", Site::Macro),
];

pub(super) fn rewrite_cfg_sites(code: &str, replacements: &BTreeMap<String, Predicate>) -> String {
    let mut out = String::with_capacity(code.len());
    let mut copied = 0;
    let mut at = 0;
    while at < code.len() {
        let rest = &code[at..];
        if let Some(length) = comment_or_literal_length(rest) {
            at += length;
            continue;
        }
        if let Some((prefix, site)) = SITES.iter().find(|(prefix, _)| rest.starts_with(prefix))
            && !continues_identifier(code, at, prefix)
            && let Some((length, replacement)) = rewrite_site(rest, prefix, *site, replacements)
        {
            out.push_str(&code[copied..at]);
            at += length;
            if replacement.is_empty() {
                at += drop_emptied_line(&mut out, &code[at..]);
            }
            out.push_str(&replacement);
            copied = at;
            continue;
        }
        at += rest.chars().next().map_or(1, char::len_utf8);
    }
    out.push_str(&code[copied..]);
    out
}

/// Whether `cfg!(` here is the tail of a longer macro name.
fn continues_identifier(code: &str, at: usize, prefix: &str) -> bool {
    prefix.starts_with('c')
        && code[..at]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// The length of the site at the start of `rest` and its replacement, when its predicate changes.
fn rewrite_site(
    rest: &str,
    prefix: &str,
    site: Site,
    replacements: &BTreeMap<String, Predicate>,
) -> Option<(usize, String)> {
    let (predicate, after) = Predicate::parse(&rest[prefix.len()..])?;
    let predicate = predicate.substitute(replacements)?;
    let body_start = rest.len() - after.len();
    let close = body_start + closing_parenthesis(after)?;
    let opening = &prefix[..prefix.len() - "cfg(".len()];
    Some(match site {
        Site::Macro => match predicate {
            Predicate::True | Predicate::False => (close + 1, predicate.render()),
            other => (close + 1, format!("cfg!({})", other.render())),
        },
        Site::Cfg => {
            let length = close + 1 + rest[close + 1..].find(']')? + 1;
            match predicate {
                Predicate::True => (length, String::new()),
                other => (length, format!("{opening}cfg({})]", other.render())),
            }
        }
        Site::CfgAttr => {
            let length = close + 1 + rest[close + 1..].find(']')? + 1;
            let attributes = &rest[body_start..close];
            let opening = &prefix[..prefix.len() - "cfg_attr(".len()];
            match predicate {
                Predicate::True => {
                    let attributes = attributes.trim_start().trim_start_matches(',').trim();
                    (length, format!("{opening}{attributes}]"))
                }
                Predicate::False => (length, String::new()),
                other => (length, format!("{opening}cfg_attr({}{attributes})]", other.render())),
            }
        }
    })
}

/// The offset of the parenthesis closing the list `text` is inside.
fn closing_parenthesis(text: &str) -> Option<usize> {
    let mut depth = 0usize;
    let mut at = 0;
    while at < text.len() {
        let rest = &text[at..];
        if let Some(length) = comment_or_literal_length(rest) {
            at += length;
            continue;
        }
        let next = rest.chars().next()?;
        match next {
            '(' => depth += 1,
            ')' if depth == 0 => return Some(at),
            ')' => depth -= 1,
            _ => {}
        }
        at += next.len_utf8();
    }
    None
}

/// After removing an attribute that had a line to itself, drop the line's indentation and newline.
fn drop_emptied_line(out: &mut String, rest: &str) -> usize {
    let line_start = out.rfind('\n').map_or(0, |newline| newline + 1);
    if !out[line_start..].trim().is_empty() {
        return 0;
    }
    if rest.starts_with('\n') {
        out.truncate(line_start);
        return 1;
    }
    rest.len() - rest.trim_start_matches(' ').len()
}

/// The length of the comment, string or character literal starting `rest`.
fn comment_or_literal_length(rest: &str) -> Option<usize> {
    if rest.starts_with("//") {
        return Some(rest.find('\n').unwrap_or(rest.len()));
    }
    if rest.starts_with("/*") {
        return Some(rest.find("*/").map_or(rest.len(), |end| end + 2));
    }
    if let Some(raw) = rest.strip_prefix('r') {
        let hashes = raw.len() - raw.trim_start_matches('#').len();
        if let Some(body) = raw[hashes..].strip_prefix('"') {
            let terminator = format!("\"{}", "#".repeat(hashes));
            let body_start = rest.len() - body.len();
            return Some(
                body.find(&terminator)
                    .map_or(rest.len(), |end| body_start + end + terminator.len()),
            );
        }
    }
    if rest.starts_with('"') {
        let mut escaped = false;
        for (at, c) in rest.char_indices().skip(1) {
            match c {
                '"' if !escaped => return Some(at + 1),
                '\\' => escaped = !escaped,
                _ => escaped = false,
            }
        }
        return Some(rest.len());
    }
    let literal = rest.strip_prefix('\'')?;
    if literal.starts_with('\\') {
        return literal.get(2..)?.find('\'').map(|end| end + 4);
    }
    let first = literal.chars().next()?;
    // Anything else after a quote is a lifetime.
    literal[first.len_utf8()..]
        .starts_with('\'')
        .then(|| first.len_utf8() + 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rewrite(code: &str) -> String {
        let windows = Predicate::Atom("target_os = \"windows\"".to_string());
        let replacements = BTreeMap::from([
            ("svg".to_string(), Predicate::True),
            (
                "gpu".to_string(),
                Predicate::Any(vec![Predicate::Atom("feature = \"gpu\"".to_string()), windows]),
            ),
        ]);
        rewrite_cfg_sites(code, &replacements)
    }

    #[test]
    fn always_true_gates_disappear_and_never_leave_a_degenerate_list() {
        for (before, after) in [
            ("a\n    #[cfg(feature = \"svg\")]\n    Svg,\n", "a\n    Svg,\n"),
            ("#[cfg(feature = \"svg\")] Svg => 1,", "Svg => 1,"),
            ("#[cfg(not(feature = \"svg\"))]\n_ => 1,", "#[cfg(false)]\n_ => 1,"),
            ("#[cfg(all(feature = \"svg\", unix))]", "#[cfg(unix)]"),
            ("#[cfg(any(feature = \"svg\", unix))]\nfn f() {}", "fn f() {}"),
            (
                "#[cfg_attr(feature = \"svg\", serde(rename = \"a)\"))]",
                "#[serde(rename = \"a)\")]",
            ),
            ("if cfg!(feature = \"svg\") {}", "if true {}"),
            (
                "#[cfg(feature = \"gpu\")]",
                "#[cfg(any(feature = \"gpu\", target_os = \"windows\"))]",
            ),
        ] {
            assert_eq!(rewrite(before), after, "{before}");
        }
    }

    #[test]
    fn comments_literals_and_other_predicates_are_left_alone() {
        for code in [
            "/// Gate with `#[cfg(feature = \"svg\")]`.\nfn f() {}",
            "/* #[cfg(feature = \"svg\")] */",
            "let s = \"#[cfg(feature = \\\"svg\\\")]\";",
            "let s = r#\"#[cfg(feature = \"svg\")]\"#;",
            "#[cfg(target_feature = \"svg\")]",
            "#[cfg(feature = \"other\")]",
            "fn f<'a>(x: &'a str) -> char { '\"' }",
        ] {
            assert_eq!(rewrite(code), code);
        }
    }
}
