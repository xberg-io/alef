//! Structural comparison for generated outputs alef cannot byte-compare.
//!
//! `alef verify`'s drift check can compare bytes exactly when it can reproduce what a formatter
//! leaves on disk (see [`super::format_drift`]). Two generated surfaces have no such prediction:
//! Zig sources `alef` runs `zig fmt` over, and the Swift bridge `MaterializeSwiftBridge` copies
//! out of swift-bridge's build output. Before alef#989 both were reported "NOT CHECKED", so a
//! public member could disappear from either file while the run stayed green.
//!
//! This module answers the question verify exists for without modelling the formatter: extract
//! the public declarations from the fresh render and from the file on disk, normalize away
//! formatting, and compare the two multisets. Whitespace, line breaks and trailing commas are
//! formatting; a missing function, property or type is not.
//!
//! The extractor is deliberately small and language-specific rather than a parser: it knows the
//! declaration shapes the Swift and Zig backends emit, and returns `None` for anything else so
//! an unfamiliar file stays an explicitly reported gap instead of a vacuous pass.

mod scopes;

use scopes::{enclosing_scope, swift_scopes, zig_scopes, zig_type_member_keys};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A public-surface difference between a file on disk and this run's fresh render.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StructuralDrift {
    /// Declarations present on disk that a fresh render does not contain. This is the alef#989
    /// repro: a deleted bridge member.
    pub(crate) only_on_disk: Vec<String>,
    /// Declarations the fresh render contains that disk does not.
    pub(crate) only_in_render: Vec<String>,
}

impl StructuralDrift {
    pub(crate) fn is_empty(&self) -> bool {
        self.only_on_disk.is_empty() && self.only_in_render.is_empty()
    }

    /// A one-line explanation naming the first few differing declarations.
    pub(crate) fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.only_on_disk.is_empty() {
            parts.push(format!(
                "{} public declaration(s) present on disk but missing from a fresh render: {}",
                self.only_on_disk.len(),
                sample(&self.only_on_disk)
            ));
        }
        if !self.only_in_render.is_empty() {
            parts.push(format!(
                "{} public declaration(s) in a fresh render but missing from disk: {}",
                self.only_in_render.len(),
                sample(&self.only_in_render)
            ));
        }
        parts.join("; ")
    }
}

fn sample(declarations: &[String]) -> String {
    const LIMIT: usize = 5;
    let mut shown = declarations.iter().take(LIMIT).cloned().collect::<Vec<_>>().join(", ");
    if declarations.len() > LIMIT {
        shown.push_str(&format!(", ... ({} more)", declarations.len() - LIMIT));
    }
    shown
}

/// Compare the public surface of `disk` with `fresh`.
///
/// Returns `None` when this path's language has no extractor or neither side exposes a public
/// declaration -- there is nothing to compare, and the caller must report the path as unchecked
/// rather than claim a match. Returns `Some(drift)` otherwise, including when one side is empty:
/// deleting every member of a file is drift, not an absence of surface.
pub(crate) fn compare(path: &Path, disk: &str, fresh: &str) -> Option<StructuralDrift> {
    let language = language_for(path)?;
    let disk_declarations = extract(language, disk);
    let fresh_declarations = extract(language, fresh);
    if disk_declarations.is_empty() && fresh_declarations.is_empty() {
        return None;
    }
    Some(diff(&disk_declarations, &fresh_declarations))
}

fn diff(disk: &BTreeMap<String, usize>, fresh: &BTreeMap<String, usize>) -> StructuralDrift {
    let mut only_on_disk = Vec::new();
    let mut only_in_render = Vec::new();
    for (declaration, disk_count) in disk {
        let fresh_count = fresh.get(declaration).copied().unwrap_or(0);
        for _ in fresh_count..*disk_count {
            only_on_disk.push(declaration.clone());
        }
    }
    for (declaration, fresh_count) in fresh {
        let disk_count = disk.get(declaration).copied().unwrap_or(0);
        for _ in disk_count..*fresh_count {
            only_in_render.push(declaration.clone());
        }
    }
    only_on_disk.sort();
    only_in_render.sort();
    StructuralDrift {
        only_on_disk,
        only_in_render,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Swift,
    Zig,
}

fn language_for(path: &Path) -> Option<Language> {
    match path.extension().and_then(|extension| extension.to_str()) {
        Some("swift") => Some(Language::Swift),
        Some("zig") => Some(Language::Zig),
        _ => None,
    }
}

fn extract(language: Language, content: &str) -> BTreeMap<String, usize> {
    let cleaned = strip_comments_and_strings(content, language);
    match language {
        Language::Swift => {
            let scopes = swift_scopes(&cleaned);
            extract_swift(&cleaned, &scopes)
        }
        Language::Zig => {
            let scopes = zig_scopes(&cleaned);
            extract_zig(&cleaned, &scopes)
        }
    }
}

/// Replace comments and string contents with spaces, preserving offsets and newlines.
///
/// Strings stay as quotes so a declaration that mentions one (a default value, a doc comment
/// that was already stripped) cannot merge with its neighbour.
fn strip_comments_and_strings(content: &str, language: Language) -> String {
    let bytes = content.as_bytes();
    let mut out = vec![b' '; bytes.len()];
    let mut state = ScanState::Normal;
    let mut i = 0;
    while i < bytes.len() {
        i = match state {
            ScanState::Normal => scan_normal(bytes, &mut out, i, language, &mut state),
            ScanState::LineComment => scan_line_comment(bytes, &mut out, i, &mut state),
            ScanState::BlockComment => scan_block_comment(bytes, &mut out, i, &mut state),
            ScanState::String => scan_string(bytes, &mut out, i, &mut state),
            ScanState::TripleString => scan_triple_string(bytes, &mut out, i, &mut state),
        };
    }
    String::from_utf8(out).unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanState {
    Normal,
    LineComment,
    BlockComment,
    String,
    TripleString,
}

fn scan_normal(bytes: &[u8], out: &mut [u8], i: usize, language: Language, state: &mut ScanState) -> usize {
    if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'/') {
        *state = ScanState::LineComment;
        i + 2
    } else if bytes[i] == b'/' && bytes.get(i + 1) == Some(&b'*') {
        *state = ScanState::BlockComment;
        i + 2
    } else if bytes[i] == b'"' {
        if language == Language::Swift && bytes.get(i + 1) == Some(&b'"') && bytes.get(i + 2) == Some(&b'"') {
            *state = ScanState::TripleString;
            out[i] = b'"';
            out[i + 1] = b'"';
            out[i + 2] = b'"';
            i + 3
        } else {
            *state = ScanState::String;
            out[i] = b'"';
            i + 1
        }
    } else {
        out[i] = bytes[i];
        i + 1
    }
}

fn scan_line_comment(bytes: &[u8], out: &mut [u8], i: usize, state: &mut ScanState) -> usize {
    if bytes[i] == b'\n' {
        out[i] = b'\n';
        *state = ScanState::Normal;
    }
    i + 1
}

fn scan_block_comment(bytes: &[u8], out: &mut [u8], i: usize, state: &mut ScanState) -> usize {
    if bytes[i] == b'*' && bytes.get(i + 1) == Some(&b'/') {
        *state = ScanState::Normal;
        i + 2
    } else {
        if bytes[i] == b'\n' {
            out[i] = b'\n';
        }
        i + 1
    }
}

fn scan_string(bytes: &[u8], out: &mut [u8], i: usize, state: &mut ScanState) -> usize {
    if bytes[i] == b'\\' {
        i + 2
    } else if bytes[i] == b'"' {
        out[i] = b'"';
        *state = ScanState::Normal;
        i + 1
    } else {
        if bytes[i] == b'\n' {
            out[i] = b'\n';
        }
        i + 1
    }
}

fn scan_triple_string(bytes: &[u8], out: &mut [u8], i: usize, state: &mut ScanState) -> usize {
    if bytes[i] == b'"' && bytes.get(i + 1) == Some(&b'"') && bytes.get(i + 2) == Some(&b'"') {
        out[i] = b'"';
        out[i + 1] = b'"';
        out[i + 2] = b'"';
        *state = ScanState::Normal;
        i + 3
    } else {
        if bytes[i] == b'\n' {
            out[i] = b'\n';
        }
        i + 1
    }
}

fn extract_swift(text: &str, scopes: &[scopes::Scope]) -> BTreeMap<String, usize> {
    let mut declarations = BTreeMap::new();
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let Some((end, word)) = word_at(text, i) else {
            break;
        };
        let word_start = word_start_at(text, i);
        if (word == "public" || word == "open") && !preceded_by_identifier(text, word_start) {
            if let Some((declaration, after)) = swift_declaration(text, end) {
                let key = qualify(enclosing_scope(scopes, word_start), declaration);
                *declarations.entry(key).or_insert(0) += 1;
                i = after.max(end);
                continue;
            }
            i = end;
            continue;
        }
        i += 1;
    }
    declarations
}

fn swift_declaration(text: &str, after_access: usize) -> Option<(String, usize)> {
    let mut modifiers: Vec<&str> = Vec::new();
    let mut j = skip_whitespace(text, after_access);
    loop {
        let (end, word) = word_at(text, j)?;
        match word {
            "public" | "private" | "fileprivate" | "internal" | "package" => {
                j = skip_whitespace(text, end);
            }
            "open" => {
                modifiers.push("open");
                j = skip_whitespace(text, end);
            }
            "final" | "static" | "override" | "convenience" | "required" | "mutating" | "nonmutating"
            | "nonisolated" | "unsafe" | "indirect" | "dynamic" | "lazy" | "weak" | "unowned" | "optional" => {
                modifiers.push(word);
                j = skip_whitespace(text, end);
            }
            "class" => {
                let next = word_at(text, skip_whitespace(text, end)).map(|(_, word)| word);
                if matches!(next, Some("func" | "var" | "let" | "subscript" | "init")) {
                    modifiers.push("class");
                    j = skip_whitespace(text, end);
                } else {
                    return swift_type_declaration(text, j, &modifiers);
                }
            }
            "func" | "init" | "subscript" => return swift_signature(text, j, &modifiers),
            "var" | "let" => return swift_property(text, j, &modifiers),
            "struct" | "enum" | "protocol" | "extension" | "typealias" | "actor" => {
                return swift_type_declaration(text, j, &modifiers);
            }
            _ => return None,
        }
    }
}

fn swift_signature(text: &str, start: usize, modifiers: &[&str]) -> Option<(String, usize)> {
    let end = signature_end(text, start, Language::Swift);
    (end > start).then(|| (with_modifiers(modifiers, &text[start..end]), end))
}

fn swift_property(text: &str, start: usize, modifiers: &[&str]) -> Option<(String, usize)> {
    let end = property_end(text, start);
    (end > start).then(|| (with_modifiers(modifiers, &text[start..end]), end))
}

fn swift_type_declaration(text: &str, start: usize, modifiers: &[&str]) -> Option<(String, usize)> {
    let end = type_declaration_end(text, start, Language::Swift);
    (end > start).then(|| (with_modifiers(modifiers, &text[start..end]), end))
}

fn with_modifiers(modifiers: &[&str], declaration: &str) -> String {
    normalize(&format!("{}{}", modifiers.join(" "), declaration))
}

fn qualify(scope: Option<&scopes::Scope>, declaration: String) -> String {
    match scope {
        Some(scope) => format!("{}.{}", scope.path, declaration),
        None => declaration,
    }
}

fn extract_zig(text: &str, scopes: &[scopes::Scope]) -> BTreeMap<String, usize> {
    let mut declarations = BTreeMap::new();
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let Some((end, word)) = word_at(text, i) else {
            break;
        };
        let word_start = word_start_at(text, i);
        if word == "pub" && !preceded_by_identifier(text, word_start) {
            if let Some((declaration, after)) = zig_declaration(text, end) {
                let key = qualify(enclosing_scope(scopes, word_start), declaration);
                *declarations.entry(key).or_insert(0) += 1;
                i = after.max(end);
                continue;
            }
            i = end;
            continue;
        }
        i += 1;
    }
    for key in zig_type_member_keys(text, scopes) {
        *declarations.entry(key).or_insert(0) += 1;
    }
    declarations
}

fn zig_declaration(text: &str, after_pub: usize) -> Option<(String, usize)> {
    let mut modifiers: Vec<&str> = Vec::new();
    let mut j = skip_whitespace(text, after_pub);
    loop {
        let (end, word) = word_at(text, j)?;
        match word {
            "inline" | "extern" | "export" | "threadlocal" | "noinline" => {
                modifiers.push(word);
                j = skip_whitespace(text, end);
            }
            "fn" => {
                let end = signature_end(text, j, Language::Zig);
                return (end > j).then(|| (with_modifiers(&modifiers, &text[j..end]), end));
            }
            "const" | "var" => {
                let end = zig_value_end(text, j);
                return (end > j).then(|| (with_modifiers(&modifiers, &text[j..end]), end));
            }
            "usingnamespace" => {
                let end = signature_end(text, j, Language::Zig);
                return (end > j).then(|| (with_modifiers(&modifiers, &text[j..end]), end));
            }
            _ => return None,
        }
    }
}

fn zig_value_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth = (depth - 1).max(0),
            b'{' if depth == 0 => return i,
            b';' if depth == 0 => return i,
            b'\n' if depth == 0 && !value_continues(text, start, i) => return i,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn value_continues(text: &str, start: usize, newline: usize) -> bool {
    let before = text[start..newline].trim_end();
    if before.ends_with([
        '=', ',', '(', '[', '<', ':', '.', '&', '|', '+', '-', '*', '/', '%', '^', '?', '!',
    ]) {
        return true;
    }
    if before.contains('=')
        && let Some(next) = next_non_whitespace(text, newline + 1)
    {
        let rest = &text[next..];
        if matches!(
            rest.split(|character: char| !character.is_ascii_alphabetic())
                .next()
                .unwrap_or_default(),
            "struct" | "enum" | "union" | "opaque" | "error"
        ) {
            return true;
        }
    }
    false
}

fn signature_end(text: &str, start: usize, language: Language) -> usize {
    let bytes = text.as_bytes();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut angle = 0i32;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren = (paren - 1).max(0),
            b'[' => bracket += 1,
            b']' => bracket = (bracket - 1).max(0),
            b'<' if paren == 0 && bracket == 0 && looks_like_generic_open(text, i) => angle += 1,
            b'>' if angle > 0 => angle -= 1,
            b'{' if paren == 0 && bracket == 0 && angle == 0 => return i,
            b';' if paren == 0 && bracket == 0 && angle == 0 => return i,
            b'\n' if paren == 0 && bracket == 0 && angle == 0 && !signature_continues(text, start, i, language) => {
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn property_end(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren = (paren - 1).max(0),
            b'[' => bracket += 1,
            b']' => bracket = (bracket - 1).max(0),
            b'{' | b'}' | b'=' | b';' if paren == 0 && bracket == 0 => return i,
            b'\n' if paren == 0 && bracket == 0 && !property_continues(text, start, i) => return i,
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn property_continues(text: &str, start: usize, newline: usize) -> bool {
    text[start..newline]
        .trim_end()
        .ends_with([':', ',', '[', '(', '<', '&', '=', '?', '!', '|'])
}

fn type_declaration_end(text: &str, start: usize, language: Language) -> usize {
    let bytes = text.as_bytes();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut angle = 0i32;
    let mut i = start;
    while i < bytes.len() {
        match bytes[i] {
            b'(' => paren += 1,
            b')' => paren = (paren - 1).max(0),
            b'[' => bracket += 1,
            b']' => bracket = (bracket - 1).max(0),
            b'<' if paren == 0 && bracket == 0 && looks_like_generic_open(text, i) => angle += 1,
            b'>' if angle > 0 => angle -= 1,
            b'{' if paren == 0 && bracket == 0 && angle == 0 => return i,
            b';' if paren == 0 && bracket == 0 && angle == 0 => return i,
            b'\n' if paren == 0 && bracket == 0 && angle == 0 && !signature_continues(text, start, i, language) => {
                return i;
            }
            _ => {}
        }
        i += 1;
    }
    bytes.len()
}

fn signature_continues(text: &str, start: usize, newline: usize, language: Language) -> bool {
    let before = text[start..newline].trim_end();
    if before.ends_with([',', '(', '[', '<', ':', '&', '=', '>', '-', '@', '.', '?', '!', '\\']) {
        return true;
    }
    for suffix in ["where", "throws", "rethrows", "async", "inout", "some", "any"] {
        if before.ends_with(suffix) {
            return true;
        }
    }
    let Some(next) = next_non_whitespace(text, newline + 1) else {
        return false;
    };
    let rest = &text[next..];
    if rest.starts_with('{') {
        return true;
    }
    if rest.starts_with('}') || rest.starts_with(';') {
        return false;
    }
    if rest.starts_with("->") || rest.starts_with('!') || rest.starts_with('?') {
        return true;
    }
    if let Some((_, word)) = word_at(text, next)
        && matches!(
            word,
            "where" | "throws" | "rethrows" | "async" | "inout" | "some" | "any"
        )
    {
        return true;
    }
    // A continuation line that starts with a closing generic argument or an operator is still
    // part of the declaration; anything else is the next declaration.
    language == Language::Swift && (rest.starts_with('>') || rest.starts_with('&'))
}

fn looks_like_generic_open(text: &str, at: usize) -> bool {
    let previous = previous_non_whitespace(text, at);
    let next = next_non_whitespace(text, at + 1);
    let previous_is_type = previous.is_some_and(|index| {
        let byte = text.as_bytes()[index];
        is_identifier_byte(byte) || byte == b'>' || byte == b')'
    });
    let next_is_type = next.is_some_and(|index| {
        let byte = text.as_bytes()[index];
        is_identifier_byte(byte) || byte == b'[' || byte == b'(' || byte == b'_'
    });
    previous_is_type && next_is_type
}

pub(super) fn normalize(declaration: &str) -> String {
    let mut normalized: String = declaration
        .chars()
        .filter(|character| !character.is_whitespace())
        .collect();
    while normalized.contains(",)") {
        normalized = normalized.replace(",)", ")");
    }
    while normalized.contains(",]") {
        normalized = normalized.replace(",]", "]");
    }
    while normalized.contains(",}") {
        normalized = normalized.replace(",}", "}");
    }
    normalized
}

pub(super) fn word_start_at(text: &str, position: usize) -> usize {
    let bytes = text.as_bytes();
    let mut index = position;
    while index < bytes.len() && !is_identifier_byte(bytes[index]) {
        index += 1;
    }
    index
}

pub(super) fn word_at(text: &str, start: usize) -> Option<(usize, &str)> {
    let bytes = text.as_bytes();
    let mut index = start;
    while index < bytes.len() && !is_identifier_byte(bytes[index]) {
        index += 1;
    }
    if index >= bytes.len() {
        return None;
    }
    let end = bytes[index..]
        .iter()
        .position(|byte| !is_identifier_byte(*byte))
        .map_or(bytes.len(), |offset| index + offset);
    Some((end, &text[index..end]))
}

pub(super) fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

pub(super) fn preceded_by_identifier(text: &str, at: usize) -> bool {
    at > 0 && is_identifier_byte(text.as_bytes()[at - 1])
}

pub(super) fn skip_whitespace(text: &str, start: usize) -> usize {
    let bytes = text.as_bytes();
    let mut index = start;
    while index < bytes.len() && bytes[index].is_ascii_whitespace() {
        index += 1;
    }
    index
}

pub(super) fn next_non_whitespace(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut index = start;
    while index < bytes.len() {
        if !bytes[index].is_ascii_whitespace() {
            return Some(index);
        }
        index += 1;
    }
    None
}

pub(super) fn previous_non_whitespace(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut index = start;
    while index > 0 {
        index -= 1;
        if !bytes[index].is_ascii_whitespace() {
            return Some(index);
        }
    }
    None
}

/// What [`verify_post_build_surfaces`] found across every configured backend.
#[derive(Default)]
pub(crate) struct PostBuildVerification {
    pub(crate) drifted: Vec<String>,
    pub(crate) verified_paths: std::collections::HashSet<PathBuf>,
    pub(crate) unchecked: BTreeMap<PathBuf, String>,
}

/// Structurally verify post-build-owned files that have no in-memory fresh render.
///
/// Swift's `MaterializeSwiftBridge` writes the swift-bridge trio straight to disk, so these paths
/// are in `alef verify`'s managed surface but never in the backend's `GeneratedFile` list. The
/// same build output the writer copies from is the fresh render: when it exists, the committed
/// `.swift` files are compared declaration by declaration; when it does not, each path is named
/// as requiring a build rather than passed. ~keep
pub(crate) fn verify_post_build_surfaces(
    config: &crate::core::config::ResolvedCrateConfig,
    base_dir: &Path,
) -> PostBuildVerification {
    let mut verification = PostBuildVerification::default();
    for language in &config.languages {
        let Some(backend) = crate::cli::registry::try_get_backend(*language) else {
            continue;
        };
        let Some(build_config) = backend.build_config_with_config(config) else {
            continue;
        };
        for step in &build_config.post_build {
            let crate::core::backend::PostBuildStep::MaterializeSwiftBridge {
                binding_crate_name,
                package_root,
            } = step
            else {
                continue;
            };
            let package_root = base_dir.join(package_root);
            let fresh_files = crate::backends::swift::gen_bindings::bridge_artifacts::emit_swift_bridge_files(
                "",
                binding_crate_name,
                &package_root,
                true,
            );
            let fresh_by_path: BTreeMap<PathBuf, String> = match fresh_files {
                Ok(Some(files)) => files.into_iter().map(|file| (file.path, file.content)).collect(),
                Ok(None) => BTreeMap::new(),
                Err(error) => {
                    tracing::debug!(
                        binding = %binding_crate_name,
                        "could not re-render the Swift bridge for structural verification: {error:#}"
                    );
                    BTreeMap::new()
                }
            };
            for owned in step.owned_paths(base_dir) {
                if owned.extension().and_then(|extension| extension.to_str()) != Some("swift") {
                    continue;
                }
                let Some(fresh) = fresh_by_path.get(&owned) else {
                    verification.unchecked.insert(
                        owned,
                        "requires a swift-bridge build output (`cargo build` for the binding crate)".to_owned(),
                    );
                    continue;
                };
                let Ok(disk) = std::fs::read_to_string(&owned) else {
                    verification
                        .unchecked
                        .insert(owned, "could not be read for structural comparison".to_owned());
                    continue;
                };
                match compare(&owned, &disk, fresh) {
                    Some(drift) if drift.is_empty() => {
                        verification.verified_paths.insert(owned);
                    }
                    Some(drift) => {
                        verification
                            .drifted
                            .push(format!("{}: {}", owned.display(), drift.describe()));
                    }
                    None => {
                        verification
                            .unchecked
                            .insert(owned, "contains no public surface this check can compare".to_owned());
                    }
                }
            }
        }
    }
    verification
}

#[cfg(test)]
#[path = "structural_surface_tests.rs"]
mod tests;
