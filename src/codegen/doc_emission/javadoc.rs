//! Line-level rendering of a rustdoc string into the body of a Javadoc comment.

const FENCE: &str = "```";

/// The body lines of a Javadoc comment for `doc`, without the ` * ` prefixes.
///
/// A Markdown code fence becomes a `<pre><code>` block whose content is HTML-escaped and otherwise
/// left as written: Javadoc would read a Rust generic as a tag, and the prose rewrites would change
/// the code. Every line outside a fence goes through `escape_prose`. An unclosed fence is closed at
/// the end of the comment.
pub(crate) fn javadoc_body_lines(doc: &str, escape_prose: impl Fn(&str) -> String) -> Vec<String> {
    let mut lines = Vec::new();
    let mut in_fence = false;
    for line in doc.lines() {
        if line.trim_start().starts_with(FENCE) {
            lines.push(if in_fence { "</code></pre>" } else { "<pre><code>" }.to_string());
            in_fence = !in_fence;
        } else if in_fence {
            lines.push(escape_code_line(line.trim_end()));
        } else {
            lines.push(escape_prose(line).trim_end().to_string());
        }
    }
    if in_fence {
        lines.push("</code></pre>".to_string());
    }
    lines
}

/// Escape a line of code for an HTML block inside `/** … */`: HTML metacharacters, `@` (a block or
/// inline tag to Javadoc), `*/` (ends the comment) and `\u` (a Java unicode escape).
fn escape_code_line(line: &str) -> String {
    line.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('@', "&#64;")
        .replace("*/", "*&#47;")
        .replace("\\u", "&#92;u")
}
