use super::types::PathSegment;

/// Strip one layer of matching `"` / `'` delimiters from the contents of a `[...]` bracket.
///
/// A config path may write a map key either bare (`labels[theme]`) or quoted (`labels["theme"]`);
/// the quotes are path syntax, not part of the key. Every renderer re-adds quoting in its own
/// target language, so a key that arrived quoted and was carried through verbatim came out
/// DOUBLY quoted — `labels[""theme""]` (a syntax error in Swift/Go/Java/Ruby/...) or, worse,
/// `labels["\"theme\""]`, which is valid TypeScript that silently looks up a key no map holds.
/// Strip here, in the one place that parses brackets, so the renderers stay the only owners of
/// quoting. A quoted digit key (`labels["0"]`) is the same index as `labels[0]`; the delimiters
/// carry no type information. ~keep
fn strip_key_quotes(key: &str) -> &str {
    for delimiter in ['"', '\''] {
        if key.len() >= 2 && key.starts_with(delimiter) && key.ends_with(delimiter) {
            return &key[1..key.len() - 1];
        }
    }
    key
}

fn is_numeric_key(key: &str) -> bool {
    let unquoted = strip_key_quotes(key);
    !unquoted.is_empty() && unquoted.chars().all(|c| c.is_ascii_digit())
}

pub(super) fn strip_numeric_indices(path: &str) -> String {
    let mut result = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut key = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == ']' {
                    closed = true;
                    break;
                }
                key.push(inner);
            }
            if closed && is_numeric_key(&key) {
                // Numeric index — drop it entirely (including any trailing dot).
            } else {
                result.push('[');
                result.push_str(&key);
                if closed {
                    result.push(']');
                }
            }
        } else {
            result.push(c);
        }
    }
    // Collapse any double-dots introduced by dropping `[N].` sequences.
    while result.contains("..") {
        result = result.replace("..", ".");
    }
    if result.starts_with('.') {
        result.remove(0);
    }
    result
}

pub(crate) fn normalize_numeric_indices(path: &str) -> String {
    let mut result = String::with_capacity(path.len());
    let mut chars = path.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '[' {
            let mut key = String::new();
            let mut closed = false;
            for inner in chars.by_ref() {
                if inner == ']' {
                    closed = true;
                    break;
                }
                key.push(inner);
            }
            if closed && is_numeric_key(&key) {
                result.push_str("[0]");
            } else {
                result.push('[');
                result.push_str(&key);
                if closed {
                    result.push(']');
                }
            }
        } else {
            result.push(c);
        }
    }
    result
}

pub(crate) fn normalize_indices_to_wildcards(path: &str) -> String {
    let mut normalized = String::with_capacity(path.len());
    let mut characters = path.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '[' {
            normalized.push(character);
            continue;
        }
        let mut index = String::new();
        while let Some(&inner) = characters.peek() {
            characters.next();
            if inner == ']' {
                break;
            }
            index.push(inner);
        }
        normalized.push('[');
        if !is_numeric_key(&index) {
            normalized.push_str(&index);
        }
        normalized.push(']');
    }
    normalized
}

/// The field/array/map-access name carried by a path segment, or `None` for `.length`/`.count`
/// pseudo-segments, which never name a real struct field. Shared by every IR path-walker
/// (`ir_enum`, `ir_collection`) that has to advance a type cursor one segment at a time.
pub(super) fn segment_name(segment: &PathSegment) -> Option<&str> {
    match segment {
        PathSegment::Field(name) | PathSegment::ArrayField { name, .. } => Some(name),
        PathSegment::MapAccess { field, .. } => Some(field),
        PathSegment::Length => None,
    }
}

/// Split a path that starts at an element of the result itself (`[0]`, `[0].name`, `[1][0]`) into
/// its leading indices and the element-relative remainder, which is empty for a bare element.
pub(super) fn split_root_indices(path: &str) -> Option<(&str, &str)> {
    let mut end = 0;
    while let Some(after_open) = path[end..].strip_prefix('[') {
        let Some(close) = after_open.find(']') else { break };
        if !is_numeric_key(&after_open[..close]) {
            break;
        }
        end += close + 2;
    }
    let (indices, rest) = path.split_at(end);
    (end > 0).then(|| (indices, rest.strip_prefix('.').unwrap_or(rest)))
}

/// The segments an IR walker advances its type cursor through.
///
/// ~keep The call's IR root type is resolved through `Vec`, so it already names a list result's
/// ELEMENT type: a leading `[0]` moves the accessor, never the type cursor.
pub(super) fn walk_path(path: &str) -> Vec<PathSegment> {
    parse_path(split_root_indices(path).map_or(path, |(_, rest)| rest))
}

pub(super) fn parse_path(path: &str) -> Vec<PathSegment> {
    let mut segments = Vec::new();
    for part in path.split('.') {
        if part == "length" || part == "count" || part == "size" {
            segments.push(PathSegment::Length);
        } else if let Some(bracket_pos) = part.find('[') {
            let name = part[..bracket_pos].to_string();
            // Quotes are bracket syntax, never part of the key — the renderers own quoting.
            let key = strip_key_quotes(part[bracket_pos + 1..].trim_end_matches(']')).to_string();
            if key.is_empty() {
                // `foo[]` — a bare bracket LOSES its wildcard meaning here and becomes index 0,
                // indistinguishable from a hand-written `foo[0]`. Nothing downstream restores it:
                // `FieldResolver::inject_array_indexing` passes an explicit `ArrayField` straight
                // through ("the user's explicit index takes precedence"), and the renderers emit
                // the index verbatim. A caller that means "every element" must therefore split the
                // wildcard off with `FieldResolver::wildcard_split` BEFORE building an accessor —
                // reaching this arm with a wildcard is how a whole-array claim silently becomes an
                // element-zero check. ~keep
                segments.push(PathSegment::ArrayField { name, index: 0 });
            } else if !key.is_empty() && key.chars().all(|c| c.is_ascii_digit()) {
                // `foo[N]` — user-typed explicit numeric index.
                let index: usize = key.parse().unwrap_or(0);
                segments.push(PathSegment::ArrayField { name, index });
            } else {
                // `foo[key]` — string-keyed map access.
                segments.push(PathSegment::MapAccess { field: name, key });
            }
        } else {
            segments.push(PathSegment::Field(part.to_string()));
        }
    }
    segments
}
