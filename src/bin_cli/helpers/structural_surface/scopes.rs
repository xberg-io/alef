//! Type-scope discovery for the structural extractor.
//!
//! A declaration key alone is not unique across a file: `public func f()` under `struct A` and
//! the same declaration under `struct B` must not compare equal. This module finds the type and
//! extension bodies in Swift, and the public `const` type declarations in Zig, so the extractor
//! can qualify every member with its declaring type.
//!
//! It also summarizes the parts of a Zig public type that the declaration key cannot express:
//! struct/union fields, enum variants and error-set members. Those are the shape changes a
//! `constClient=struct` key alone would miss.

use super::{
    Language, is_identifier_byte, next_non_whitespace, normalize, preceded_by_identifier, previous_non_whitespace,
    skip_whitespace, type_declaration_end, word_at, word_start_at,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScopeKind {
    SwiftType,
    SwiftExtension,
    ZigStruct,
    ZigEnum,
    ZigUnion,
    ZigUnionEnum,
    ZigOpaque,
    ZigError,
}

#[derive(Debug, Clone)]
pub(super) struct Scope {
    pub(super) open: usize,
    pub(super) close: usize,
    pub(super) path: String,
    pub(super) kind: ScopeKind,
    /// Zig only: whether the declaring `const` is `pub`.
    pub(super) public: bool,
}

struct RawScope {
    open: usize,
    close: usize,
    name: String,
    kind: ScopeKind,
    public: bool,
}

/// All Swift type and extension bodies, with nested paths such as `Outer.Inner`.
pub(super) fn swift_scopes(text: &str) -> Vec<Scope> {
    let mut raw = Vec::new();
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let Some((end, word)) = word_at(text, i) else {
            break;
        };
        let word_start = word_start_at(text, i);
        let is_type_keyword = matches!(word, "struct" | "class" | "enum" | "extension" | "actor" | "protocol");
        let is_member_access = previous_non_whitespace(text, word_start).is_some_and(|index| bytes[index] == b'.');
        if is_type_keyword && !preceded_by_identifier(text, word_start) && !is_member_access {
            let class_is_modifier = word == "class" && next_word_is_member(text, end);
            if !class_is_modifier
                && let Some((name, open)) = swift_scope_name_and_open(text, word_start, word)
                && let Some(close) = matching_brace(text, open)
            {
                raw.push(RawScope {
                    open,
                    close,
                    name,
                    kind: if word == "extension" {
                        ScopeKind::SwiftExtension
                    } else {
                        ScopeKind::SwiftType
                    },
                    public: true,
                });
                i = open + 1;
                continue;
            }
        }
        i += 1;
    }
    build_paths(raw)
}

/// All Zig `const Name = <type>` bodies, public or not; only public ones contribute members.
pub(super) fn zig_scopes(text: &str) -> Vec<Scope> {
    let mut raw = Vec::new();
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        let Some((end, word)) = word_at(text, i) else {
            break;
        };
        let word_start = word_start_at(text, i);
        let is_member_access = previous_non_whitespace(text, word_start).is_some_and(|index| bytes[index] == b'.');
        if word == "const" && !preceded_by_identifier(text, word_start) && !is_member_access {
            let public = previous_word(text, word_start) == Some("pub");
            if let Some((name, kind, open)) = zig_type_declaration_at(text, end)
                && let Some(close) = matching_brace(text, open)
            {
                raw.push(RawScope {
                    open,
                    close,
                    name,
                    kind,
                    public,
                });
                i = open + 1;
                continue;
            }
        }
        i += 1;
    }
    build_paths(raw)
}

/// The innermost scope containing `position`.
pub(super) fn enclosing_scope(scopes: &[Scope], position: usize) -> Option<&Scope> {
    scopes
        .iter()
        .filter(|scope| scope.open < position && position < scope.close)
        .max_by_key(|scope| scope.open)
}

/// Keys for a public Zig type's fields, variants and error-set members.
pub(super) fn zig_type_member_keys(text: &str, scopes: &[Scope]) -> Vec<String> {
    let mut keys = Vec::new();
    for scope in scopes {
        if !scope.public {
            continue;
        }
        let body = &text[scope.open + 1..scope.close];
        match scope.kind {
            ScopeKind::ZigError => keys.extend(error_members(&scope.path, body)),
            ScopeKind::ZigEnum | ScopeKind::ZigUnionEnum => keys.extend(enum_members(&scope.path, body)),
            ScopeKind::ZigStruct | ScopeKind::ZigUnion | ScopeKind::ZigOpaque => {
                keys.extend(field_members(&scope.path, body));
            }
            ScopeKind::SwiftType | ScopeKind::SwiftExtension => {}
        }
    }
    keys
}

fn swift_scope_name_and_open(text: &str, keyword_start: usize, keyword: &str) -> Option<(String, usize)> {
    let name = swift_scope_name(text, skip_whitespace(text, keyword_start + keyword.len()), keyword)?;
    let open = type_declaration_end(text, keyword_start, Language::Swift);
    (open < text.len() && text.as_bytes()[open] == b'{').then_some((name, open))
}

fn swift_scope_name(text: &str, start: usize, keyword: &str) -> Option<String> {
    let (end, first) = word_at(text, start)?;
    if keyword != "extension" {
        return Some(first.to_owned());
    }
    let mut name = first.to_owned();
    let mut j = end;
    while let Some(next) = next_non_whitespace(text, j) {
        if text.as_bytes()[next] != b'.' {
            break;
        }
        let (segment_end, segment) = word_at(text, next + 1)?;
        name.push('.');
        name.push_str(segment);
        j = segment_end;
    }
    Some(name)
}

fn next_word_is_member(text: &str, after_keyword: usize) -> bool {
    let Some((_, word)) = word_at(text, skip_whitespace(text, after_keyword)) else {
        return false;
    };
    matches!(word, "func" | "var" | "let" | "subscript" | "init")
}

fn zig_type_declaration_at(text: &str, after_const: usize) -> Option<(String, ScopeKind, usize)> {
    let name_start = skip_whitespace(text, after_const);
    let (name_end, name) = word_at(text, name_start)?;
    let equals = find_at_depth(text, name_end, b'=')?;
    let initializer_start = skip_whitespace(text, equals + 1);
    let (initializer_end, initializer) = word_at(text, initializer_start)?;
    let kind = match initializer {
        "struct" => ScopeKind::ZigStruct,
        "enum" => ScopeKind::ZigEnum,
        "union" => {
            if next_non_whitespace(text, initializer_end)
                .is_some_and(|index| text.as_bytes()[index..].starts_with(b"(enum)"))
            {
                ScopeKind::ZigUnionEnum
            } else {
                ScopeKind::ZigUnion
            }
        }
        "opaque" => ScopeKind::ZigOpaque,
        "error" => ScopeKind::ZigError,
        _ => return None,
    };
    let open = next_open_brace(text, initializer_end)?;
    Some((name.to_owned(), kind, open))
}

fn next_open_brace(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut index = start;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => paren += 1,
            b')' => paren = (paren - 1).max(0),
            b'[' => bracket += 1,
            b']' => bracket = (bracket - 1).max(0),
            b'{' if paren == 0 && bracket == 0 => return Some(index),
            // A `;` at the declaration's top level ends it. Scanning past this point would
            // attribute the NEXT declaration's brace to this one -- exactly how an
            // `error.Invalid;` constant used to hide the struct that followed it. ~keep
            b';' if paren == 0 && bracket == 0 => return None,
            _ => {}
        }
        index += 1;
    }
    None
}

fn matching_brace(text: &str, open: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut depth = 0i32;
    let mut index = open;
    while index < bytes.len() {
        match bytes[index] {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(index);
                }
            }
            _ => {}
        }
        index += 1;
    }
    None
}

fn build_paths(mut raw: Vec<RawScope>) -> Vec<Scope> {
    raw.sort_by_key(|scope| scope.open);
    let mut scopes: Vec<Scope> = Vec::new();
    let mut stack: Vec<usize> = Vec::new();
    for raw_scope in raw {
        while let Some(&last) = stack.last() {
            let parent = &scopes[last];
            if parent.open < raw_scope.open && raw_scope.close <= parent.close {
                break;
            }
            stack.pop();
        }
        let path = match stack.last() {
            Some(&last) => format!("{}.{}", scopes[last].path, raw_scope.name),
            None => raw_scope.name,
        };
        scopes.push(Scope {
            open: raw_scope.open,
            close: raw_scope.close,
            path,
            kind: raw_scope.kind,
            public: raw_scope.public,
        });
        stack.push(scopes.len() - 1);
    }
    scopes
}

fn previous_word(text: &str, at: usize) -> Option<&str> {
    let mut end = at;
    while end > 0 && text.as_bytes()[end - 1].is_ascii_whitespace() {
        end -= 1;
    }
    let mut start = end;
    while start > 0 && is_identifier_byte(text.as_bytes()[start - 1]) {
        start -= 1;
    }
    (start < end).then(|| &text[start..end])
}

fn find_at_depth(text: &str, start: usize, target: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut index = start;
    while index < bytes.len() {
        match bytes[index] {
            b'(' => paren += 1,
            b')' => paren = (paren - 1).max(0),
            b'[' => bracket += 1,
            b']' => bracket = (bracket - 1).max(0),
            byte if byte == target && paren == 0 && bracket == 0 => return Some(index),
            _ => {}
        }
        index += 1;
    }
    None
}

fn error_members(path: &str, body: &str) -> Vec<String> {
    body.split(',')
        .map(str::trim)
        .filter(|member| is_identifier(member))
        .map(|member| format!("error:{path}.{member}"))
        .collect()
}

fn enum_members(path: &str, body: &str) -> Vec<String> {
    top_level_segments(body)
        .into_iter()
        .map(str::trim)
        .filter(|segment| !segment.is_empty())
        .filter_map(|segment| {
            let name_end = segment.find(['=', ':']).unwrap_or(segment.len());
            let name = segment[..name_end].trim();
            is_identifier(name).then(|| format!("variant:{path}.{}", normalize(segment)))
        })
        .collect()
}

fn field_members(path: &str, body: &str) -> Vec<String> {
    top_level_segments(body)
        .into_iter()
        .filter_map(|segment| {
            let trimmed = segment.trim();
            if trimmed.is_empty() || starts_with_declaration(trimmed) {
                return None;
            }
            let colon = find_top_level(trimmed, ':')?;
            let name = trimmed[..colon].trim();
            if !is_identifier(name) {
                return None;
            }
            let mut ty = trimmed[colon + 1..].trim();
            if let Some(equals) = find_top_level(ty, '=') {
                ty = ty[..equals].trim();
            }
            Some(format!("field:{path}.{name}:{}", normalize(ty)))
        })
        .collect()
}

fn starts_with_declaration(segment: &str) -> bool {
    let word: String = segment
        .chars()
        .take_while(|character| character.is_ascii_alphanumeric() || *character == '_')
        .collect();
    matches!(
        word.as_str(),
        "pub"
            | "fn"
            | "const"
            | "var"
            | "comptime"
            | "usingnamespace"
            | "test"
            | "inline"
            | "extern"
            | "export"
            | "threadlocal"
            | "noinline"
    )
}

fn top_level_segments(body: &str) -> Vec<&str> {
    let bytes = body.as_bytes();
    let mut segments = Vec::new();
    let mut start = 0;
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'(' => paren += 1,
            b')' => paren = (paren - 1).max(0),
            b'[' => bracket += 1,
            b']' => bracket = (bracket - 1).max(0),
            b'{' => brace += 1,
            b'}' => brace = (brace - 1).max(0),
            b',' | b';' if paren == 0 && bracket == 0 && brace == 0 => {
                segments.push(&body[start..index]);
                start = index + 1;
            }
            _ => {}
        }
    }
    if start < body.len() {
        segments.push(&body[start..]);
    }
    segments
}

fn find_top_level(text: &str, target: char) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut paren = 0i32;
    let mut bracket = 0i32;
    let mut brace = 0i32;
    for (index, byte) in bytes.iter().enumerate() {
        match byte {
            b'(' => paren += 1,
            b')' => paren = (paren - 1).max(0),
            b'[' => bracket += 1,
            b']' => bracket = (bracket - 1).max(0),
            b'{' => brace += 1,
            b'}' => brace = (brace - 1).max(0),
            byte if *byte == target as u8 && paren == 0 && bracket == 0 && brace == 0 => return Some(index),
            _ => {}
        }
    }
    None
}

fn is_identifier(text: &str) -> bool {
    let mut characters = text.chars();
    matches!(characters.next(), Some(character) if character.is_ascii_alphabetic() || character == '_')
        && characters.all(|character| character.is_ascii_alphanumeric() || character == '_')
}
