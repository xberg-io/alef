use crate::codegen::conversions::is_tuple_variant;
use crate::core::ir::{ErrorDef, ErrorVariant};

/// Generate a wildcard match pattern for an error variant.
/// Struct variants use `{ .. }`, tuple variants use `(..)`, unit variants have no suffix.
pub(crate) fn error_variant_wildcard_pattern(rust_path: &str, variant: &ErrorVariant) -> String {
    if variant.is_unit {
        format!("{rust_path}::{}", variant.name)
    } else if is_tuple_variant(&variant.fields) {
        format!("{rust_path}::{}(..)", variant.name)
    } else {
        format!("{rust_path}::{} {{ .. }}", variant.name)
    }
}

/// Python builtin exception names that must not be shadowed (A004 compliance).
const PYTHON_BUILTIN_EXCEPTIONS: &[&str] = &[
    "ConnectionError",
    "TimeoutError",
    "PermissionError",
    "FileNotFoundError",
    "ValueError",
    "TypeError",
    "RuntimeError",
    "OSError",
    "IOError",
    "KeyError",
    "IndexError",
    "AttributeError",
    "ImportError",
    "MemoryError",
    "OverflowError",
    "StopIteration",
    "RecursionError",
    "SystemError",
    "ReferenceError",
    "BufferError",
    "EOFError",
    "LookupError",
    "ArithmeticError",
    "AssertionError",
    "BlockingIOError",
    "BrokenPipeError",
    "ChildProcessError",
    "FileExistsError",
    "InterruptedError",
    "IsADirectoryError",
    "NotADirectoryError",
    "ProcessLookupError",
    "UnicodeError",
];

/// Compute a prefix from the error type name by stripping a trailing "Error" suffix.
/// E.g. `"CrawlError"` -> `"Crawl"`, `"MyException"` -> `"MyException"`.
pub(super) fn error_base_prefix(error_name: &str) -> &str {
    error_name.strip_suffix("Error").unwrap_or(error_name)
}

/// Return the Python exception name for a variant, avoiding shadowing of Python builtins.
///
/// 1. Appends `"Error"` suffix if not already present (N818 compliance).
/// 2. If the resulting name shadows a Python builtin, prefixes it with the error type's base
///    name. E.g. for `CrawlError::Connection` -> `ConnectionError` (shadowed) -> `CrawlConnectionError`.
pub fn python_exception_name(variant_name: &str, error_name: &str) -> String {
    let candidate = if variant_name.ends_with("Error") {
        variant_name.to_string()
    } else {
        format!("{}Error", variant_name)
    };

    let name = if PYTHON_BUILTIN_EXCEPTIONS.contains(&candidate.as_str()) {
        let prefix = error_base_prefix(error_name);
        if candidate.starts_with(prefix) {
            candidate
        } else {
            format!("{}{}", prefix, candidate)
        }
    } else {
        candidate
    };
    unclaimed_exception_name(name, error_base_prefix(error_name))
}

/// Move an exception class off a name a generated type already holds, prefixing the error type's
/// base name: `RunError::Config` beside an enum `ConfigError` becomes `RunConfigError`.
fn unclaimed_exception_name(name: String, prefix: &str) -> String {
    if !super::python_names::is_taken(&name) {
        return name;
    }
    let mut renamed = format!("{prefix}{name}");
    while super::python_names::is_taken(&renamed) {
        renamed = format!("{}VariantError", renamed.trim_end_matches("Error"));
    }
    renamed
}

/// Snake-case an error or variant name for use in generated symbol names.
///
/// Delegates to [`crate::codegen::naming::pascal_to_snake`], the repo's single acronym-aware
/// PascalCase→snake_case conversion. A local re-implementation used to split before *every*
/// uppercase letter, so `GraphQLError` became `graph_q_l_error` while the same type's other C
/// symbols (emitted through `c_consumer::method_symbol`, which uses `pascal_to_snake`) spelled
/// it `graph_ql_error` — two spellings for one type in one header.
pub(super) fn to_snake_case(s: &str) -> String {
    crate::codegen::naming::pascal_to_snake(s)
}

/// The literal prefix of `variant`'s `#[error("...")]` template, or `None` when there is no literal
/// text before its first `{` placeholder (or no template at all): such a variant cannot be told
/// apart by its message.
///
/// The C# and Java bindings dispatch on it, and `e2e::codegen::declared_error_variant` asks it
/// whether a test can expect the variant's class, so the two cannot disagree. ~keep
pub(crate) fn variant_dispatch_prefix(variant: &ErrorVariant) -> Option<String> {
    let template = variant.message_template.as_deref()?;
    let prefix_end = template.find('{').unwrap_or(template.len());
    let prefix = template[..prefix_end].trim_end().to_string();
    if prefix.is_empty() { None } else { Some(prefix) }
}

/// Every variant without a stable `error_code` that its message prefix identifies, as
/// `(declaring error, variant, prefix)`. The C ABI reports these all as "unknown", so the message
/// is what is left. A prefix that two classes claim identifies neither and is dropped. Longer
/// prefixes come first, so a prefix never shadows a more specific one; variants sharing a class
/// name and prefix appear once. ~keep
pub(crate) fn uncoded_variant_prefixes(errors: &[ErrorDef]) -> Vec<(&ErrorDef, &ErrorVariant, String)> {
    let candidates: Vec<(&ErrorDef, &ErrorVariant, String)> =
        crate::codegen::binding_projection::visible_errors(errors)
            .flat_map(|error| error.variants.iter().map(move |variant| (error, variant)))
            .filter(|(_, variant)| variant.error_code.is_none())
            .filter_map(|(error, variant)| variant_dispatch_prefix(variant).map(|prefix| (error, variant, prefix)))
            .collect();
    let mut claimants = std::collections::HashMap::<String, std::collections::HashSet<&str>>::new();
    for (_, variant, prefix) in &candidates {
        claimants.entry(prefix.clone()).or_default().insert(&variant.name);
    }
    let mut seen = std::collections::HashSet::new();
    let mut matches: Vec<(&ErrorDef, &ErrorVariant, String)> = candidates
        .into_iter()
        .filter(|(_, _, prefix)| claimants[prefix].len() == 1 && seen.insert(prefix.clone()))
        .collect();
    matches.sort_by_key(|(_, _, prefix)| std::cmp::Reverse(prefix.len()));
    matches
}

/// SCREAMING_SNAKE_CASE an error or variant name for generated constants.
///
/// Paired with [`to_snake_case`]: `gen_ffi_error_codes` emits the enum entries with this and
/// the typedef/function names with `to_snake_case`, so the two must split words identically.
pub(super) fn to_screaming_snake(s: &str) -> String {
    crate::codegen::naming::pascal_to_screaming_snake(s)
}

/// Well-known acronyms recognised by the doc/error renderers.
///
/// When emitting human-readable Display strings (e.g. for Go sentinel
/// `errors.New("...")`), variant names like `IoError` must render as
/// "IO error" — not "iO error" (the result of naive `lowercase first
/// character` after `to_snake_case`).
const TECHNICAL_ACRONYMS: &[&str] = &[
    "API", "ASCII", "CPU", "CSS", "CSV", "DNS", "EOF", "FFI", "FTP", "GID", "GPU", "GUI", "HTML", "HTTP", "HTTPS",
    "ID", "IO", "IP", "JSON", "JWT", "LDAP", "MFA", "MIME", "OCR", "OS", "PDF", "PID", "PNG", "QPS", "RAM", "RGB",
    "RPC", "RTF", "SDK", "SLA", "SMTP", "SQL", "SSH", "SSL", "SVG", "TCP", "TLS", "TOML", "TTL", "UDP", "UI", "UID",
    "URI", "URL", "UTF8", "UUID", "VM", "XML", "XMPP", "XSRF", "XSS", "YAML", "ZIP",
];

/// Strip `thiserror`-style `{name}` placeholders from a Display template
/// without leaving stray punctuation.
///
/// Examples:
///
/// - `"OCR error: {message}"`           → `"OCR error"`
/// - `"plugin error in '{plugin_name}'"` → `"plugin error"`
/// - `"timed out after {elapsed_ms}ms (limit: {limit_ms}ms)"` → `"timed out"`
/// - `"I/O error: {0}"`                  → `"I/O error"`
///
/// Used by `variant_display_message` and binding error renderers
/// (Dart, Go, …) so the literal placeholder string never reaches
/// the runtime.
pub fn strip_thiserror_placeholders(template: &str) -> String {
    let mut without_placeholders = String::with_capacity(template.len());
    let mut depth = 0u32;
    for ch in template.chars() {
        match ch {
            '{' => depth = depth.saturating_add(1),
            '}' => depth = depth.saturating_sub(1),
            other if depth == 0 => without_placeholders.push(other),
            _ => {}
        }
    }
    let mut compacted = String::with_capacity(without_placeholders.len());
    let mut last_was_space = false;
    for ch in without_placeholders.chars() {
        if ch.is_whitespace() {
            if !last_was_space && !compacted.is_empty() {
                compacted.push(' ');
            }
            last_was_space = true;
        } else {
            compacted.push(ch);
            last_was_space = false;
        }
    }
    let trimmed = compacted
        .trim()
        .trim_end_matches([':', ',', '-', ';', '(', '\'', '"', ' '])
        .trim();
    let cleaned = trimmed
        .replace("()", "")
        .replace("''", "")
        .replace("\"\"", "")
        .replace("  ", " ");
    cleaned.trim().to_string()
}

/// Convert a PascalCase variant name into a human readable phrase that
/// preserves canonical acronyms.
///
/// Examples:
/// - `"IoError"`           → `"IO error"`
/// - `"OcrError"`          → `"OCR error"`
/// - `"PdfParse"`          → `"PDF parse"`
/// - `"HttpRequestFailed"` → `"HTTP request failed"`
/// - `"Other"`             → `"other"`
pub fn acronym_aware_snake_phrase(variant_name: &str) -> String {
    if variant_name.is_empty() {
        return String::new();
    }
    let bytes = variant_name.as_bytes();
    let mut words: Vec<&str> = Vec::new();
    let mut start = 0usize;
    for i in 1..bytes.len() {
        if bytes[i].is_ascii_uppercase() {
            words.push(&variant_name[start..i]);
            start = i;
        }
    }
    words.push(&variant_name[start..]);

    let mut rendered: Vec<String> = Vec::with_capacity(words.len());
    for word in &words {
        let upper = word.to_ascii_uppercase();
        if TECHNICAL_ACRONYMS.contains(&upper.as_str()) {
            rendered.push(upper);
        } else {
            rendered.push(word.to_ascii_lowercase());
        }
    }
    rendered.join(" ")
}

/// Stands for a removed `{…}` value while the text around it is cleaned up.
const REMOVED_VALUE: char = '\u{1}';

/// Suffixes written against a placeholder that are the unit of its value.
const UNIT_SUFFIXES: &[&str] = &[
    "%", "ns", "us", "µs", "ms", "s", "m", "h", "B", "KB", "MB", "GB", "KiB", "MiB", "GiB", "px", "x",
];

/// Words that only introduce the value which follows them.
const VALUE_CONNECTORS: &[&str] = &[
    "after", "at", "by", "for", "from", "in", "of", "on", "than", "to", "with",
];

/// A `Display` template as a fixed message: the placeholders are removed together with the units,
/// quotes, brackets, connecting words and colons that only made sense around their values.
///
/// [`strip_thiserror_placeholders`], which Dart also uses, only removes the placeholders; a
/// template without any is passed to it unchanged.
fn message_without_values(template: &str) -> String {
    if !template.contains('{') {
        return strip_thiserror_placeholders(template);
    }
    let marked = drop_bracketed_values(merge_adjacent_values(mark_values(template)));
    let mut message = String::with_capacity(marked.len());
    let mut separator = None;
    let mut start = 0;
    let mut chars = marked.char_indices().peekable();
    while let Some((index, ch)) = chars.next() {
        let ends_clause = matches!(ch, ':' | ';')
            && chars
                .peek()
                .is_none_or(|&(_, next)| next.is_whitespace() || next == REMOVED_VALUE);
        if ends_clause {
            push_clause(&mut message, separator, &marked[start..index]);
            separator = Some(ch);
            start = index + ch.len_utf8();
        }
    }
    push_clause(&mut message, separator, &marked[start..]);
    message
}

/// Replace every placeholder, and a unit written against it, with [`REMOVED_VALUE`].
/// `{{` and `}}` are literal braces.
fn mark_values(template: &str) -> String {
    let mut marked = String::with_capacity(template.len());
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        if matches!(ch, '{' | '}') && chars.peek() == Some(&ch) {
            chars.next();
            marked.push(ch);
        } else if ch == '{' {
            chars.by_ref().find(|&inner| inner == '}');
            let mut suffix = String::new();
            while let Some(next) = chars.next_if(|next| next.is_alphanumeric() || *next == '%') {
                suffix.push(next);
            }
            marked.push(REMOVED_VALUE);
            if !UNIT_SUFFIXES.contains(&suffix.as_str()) {
                marked.push_str(&suffix);
            }
        } else {
            marked.push(ch);
        }
    }
    marked
}

/// Fold `{a}:{b}`, `{a}.{b}` and quoted values such as `'{a}'` into a single removed value.
fn merge_adjacent_values(mut marked: String) -> String {
    let value = REMOVED_VALUE.to_string();
    loop {
        let before = marked.len();
        for joint in [":", "/", ".", "-", ", "] {
            marked = marked.replace(&format!("{value}{joint}{value}"), &value);
        }
        for quote in ['\'', '"', '`'] {
            marked = marked.replace(&format!("{quote}{value}{quote}"), &value);
        }
        if marked.len() == before {
            return marked;
        }
    }
}

/// Drop every `(…)` or `[…]` group that held a value.
fn drop_bracketed_values(mut marked: String) -> String {
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut from = 0;
        while let Some(end) = marked[from..].find(close).map(|offset| from + offset) {
            match marked[..end].rfind(open) {
                Some(begin) if marked[begin..end].contains(REMOVED_VALUE) => {
                    marked.replace_range(begin..=end, &REMOVED_VALUE.to_string());
                    from = begin;
                }
                _ => from = end + 1,
            }
        }
    }
    marked
}

/// Append one `:`-delimited clause, unless nothing readable is left of it.
fn push_clause(message: &mut String, separator: Option<char>, clause: &str) {
    let spaced = clause.replace(REMOVED_VALUE, &format!(" {REMOVED_VALUE} "));
    let mut words: Vec<&str> = Vec::new();
    for word in spaced.split_whitespace() {
        if word.chars().eq([REMOVED_VALUE]) {
            while words.last().is_some_and(|last| {
                last.ends_with('=') || VALUE_CONNECTORS.contains(&last.to_ascii_lowercase().as_str())
            }) {
                words.pop();
            }
        } else {
            words.push(word);
        }
    }
    let mut text = words.join(" ");
    if clause.contains(REMOVED_VALUE) {
        text = text.replace(" .", ".").replace(" ,", ",");
        text = text
            .trim_matches([' ', ',', '-', '=', '/', '|', '<', '>', '+'])
            .to_string();
    }
    if !text.chars().any(char::is_alphanumeric) {
        return;
    }
    if let Some(separator) = separator
        && !message.is_empty()
    {
        message.push(separator);
        message.push(' ');
    }
    message.push_str(&text);
}

/// Generate a human-readable message for an error variant.
///
/// Uses the `message_template` if present, otherwise falls back to a
/// space-separated version of the variant name (e.g. "ParseError" -> "parse error").
pub(super) fn variant_display_message(variant: &ErrorVariant) -> String {
    if let Some(tmpl) = &variant.message_template {
        let stripped = message_without_values(tmpl);
        if stripped.is_empty() {
            return acronym_aware_snake_phrase(&variant.name);
        }
        let mut tokens = stripped.splitn(2, ' ');
        let head = tokens.next().unwrap_or("").to_string();
        let tail = tokens.next().unwrap_or("");
        let head_upper = head.to_ascii_uppercase();
        let head_rendered = if TECHNICAL_ACRONYMS.contains(&head_upper.as_str()) {
            head_upper
        } else {
            let mut chars = head.chars();
            match chars.next() {
                Some(c) => c.to_lowercase().to_string() + chars.as_str(),
                None => head,
            }
        };
        if tail.is_empty() {
            head_rendered
        } else {
            format!("{} {}", head_rendered, tail)
        }
    } else {
        acronym_aware_snake_phrase(&variant.name)
    }
}

/// The error methods that return a `Duration` or `Option<Duration>`.
///
/// Bindings carry these as whole milliseconds in an integer, the same convention every
/// `Duration` DTO field uses (`as_millis`/`from_millis` throughout the conversion layer), with
/// `None` standing for an absent `Option<Duration>`.
pub(super) fn duration_methods(error: &crate::core::ir::ErrorDef) -> Vec<(&crate::core::ir::MethodDef, bool)> {
    error
        .methods
        .iter()
        .filter_map(|method| match super::duration_shape(&method.return_type)? {
            super::DurationShape::Optional => Some((method, true)),
            super::DurationShape::Bare => Some((method, false)),
        })
        .collect()
}

/// `call` converted to whole milliseconds of integer type `cast` (`u64`, `i64`).
pub(super) fn millis_expr(call: &str, optional: bool, cast: &str) -> String {
    if optional {
        format!("{call}.map(|d| d.as_millis() as {cast})")
    } else {
        format!("{call}.as_millis() as {cast}")
    }
}

/// The binding-side integer type for a millisecond value.
pub(super) fn millis_type(optional: bool, cast: &str) -> String {
    if optional {
        format!("Option<{cast}>")
    } else {
        cast.to_string()
    }
}
