//! Value equality for the collection fields of FRB-generated Dart DTOs.
//!
//! FRB compares every field of a DTO with `==`, which Dart answers by identity for lists, typed
//! lists, maps and sets. Two decodings of the same value then differ.

use regex::{Captures, NoExpand, Regex};
use std::sync::LazyLock;

/// A top-level class, from its declaration to the closing brace `dart format` puts in column 0.
static CLASS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?ms)^(?:(?:abstract|base|final|sealed) )*class \w[^\n]*\{$.*?^\}").expect("valid class regex")
});

/// A field declaration whose type is a core collection or a `dart:typed_data` list.
static COLLECTION_FIELD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^\s*final\s+(?:(?:List|Map|Set)<[^;=]*>|(?:Uint|Int|Float)(?:8|16|32|64)(?:Clamped|x2|x4)?List)\??\s+(\w+);",
    )
    .expect("valid field regex")
});

/// Marks a source that already carries the helpers.
const HELPER_MARKER: &str = "bool _alefValueEquals(";

const HELPERS: &str = "
bool _alefValueEquals(Object? a, Object? b) {
  if (identical(a, b)) return true;
  if (a is List && b is List) {
    if (a.length != b.length) return false;
    for (var i = 0; i < a.length; i++) {
      if (!_alefValueEquals(a[i], b[i])) return false;
    }
    return true;
  }
  if (a is Map && b is Map) {
    return a.length == b.length &&
        a.keys.every(
          (key) => b.containsKey(key) && _alefValueEquals(a[key], b[key]),
        );
  }
  if (a is Set && b is Set) {
    return a.length == b.length && a.containsAll(b);
  }
  if (a is (Object?, Object?) && b is (Object?, Object?)) {
    return _alefValueEquals(a.$1, b.$1) && _alefValueEquals(a.$2, b.$2);
  }
  return a == b;
}

int _alefValueHash(Object? value) {
  if (value is List) return Object.hashAll(value.map(_alefValueHash));
  if (value is Map) {
    return Object.hashAllUnordered(
      value.entries.map(
        (entry) => Object.hash(entry.key, _alefValueHash(entry.value)),
      ),
    );
  }
  if (value is Set) return Object.hashAllUnordered(value);
  if (value is (Object?, Object?)) {
    return Object.hash(_alefValueHash(value.$1), _alefValueHash(value.$2));
  }
  return value.hashCode;
}
";

/// Compare and hash the collection fields of FRB's Dart classes by value.
pub(crate) fn compare_collection_fields_by_value(source: &str) -> String {
    let mut rewritten_any = false;
    let mut result = CLASS
        .replace_all(source, |class: &Captures<'_>| {
            let original = &class[0];
            let mut body = original.to_string();
            for field in COLLECTION_FIELD.captures_iter(original) {
                body = compare_field_by_value(&body, &field[1]);
            }
            rewritten_any |= body != original;
            body
        })
        .into_owned();
    if rewritten_any && !result.contains(HELPER_MARKER) {
        result.push_str(HELPERS);
    }
    result
}

fn compare_field_by_value(class: &str, field: &str) -> String {
    let name = regex::escape(field);
    let equality = Regex::new(&format!(r"\b{name}\s*==\s*other\.{name}\b")).expect("valid equality regex");
    let hash = Regex::new(&format!(r"\b{name}\.hashCode\b")).expect("valid hash regex");
    let class = equality.replace_all(class, NoExpand(&format!("_alefValueEquals({field}, other.{field})")));
    hash.replace_all(&class, NoExpand(&format!("_alefValueHash({field})")))
        .into_owned()
}

#[cfg(test)]
#[path = "value_equality_tests.rs"]
mod tests;
