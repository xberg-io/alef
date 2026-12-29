use super::compare_collection_fields_by_value;

/// The shape FRB 2.x gives a DTO, with a field type `dart format` moved onto its own line.
const FRB_CLASS: &str = "import 'dart:typed_data';

/// Settings { with braces in the documentation.
class CrawlConfig {
  final List<String> includePaths;

  /// Raw bytes.
  final Uint8List? seed;
  final Map<String, List<String>>
  headers;
  final Set<String> tags;
  final List<(String, List<String>)> groups;
  final String name;

  const CrawlConfig({
    required this.includePaths,
    this.seed,
    required this.headers,
    required this.tags,
    required this.groups,
    required this.name,
  });

  @override
  int get hashCode =>
      includePaths.hashCode ^
      seed.hashCode ^
      headers.hashCode ^
      tags.hashCode ^
      groups.hashCode ^
      name.hashCode;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is CrawlConfig &&
          runtimeType == other.runtimeType &&
          includePaths == other.includePaths &&
          seed == other.seed &&
          headers ==
              other.headers &&
          tags == other.tags &&
          groups == other.groups &&
          name == other.name;
}
";

#[test]
fn only_collection_fields_are_compared_by_value() {
    let rewritten = compare_collection_fields_by_value(FRB_CLASS);
    for field in ["includePaths", "seed", "headers", "tags"] {
        assert!(
            rewritten.contains(&format!("_alefValueEquals({field}, other.{field})")),
            "{rewritten}"
        );
        assert!(rewritten.contains(&format!("_alefValueHash({field})")), "{rewritten}");
    }
    assert!(rewritten.contains("name == other.name;"), "{rewritten}");
    assert!(rewritten.contains("name.hashCode;"), "{rewritten}");
    assert_eq!(compare_collection_fields_by_value(&rewritten), rewritten);
}

#[test]
fn a_class_without_collection_fields_is_left_as_written() {
    let source = "class Point {\n  final int x;\n\n  @override\n  int get hashCode => x.hashCode;\n\n  \
                  @override\n  bool operator ==(Object other) => other is Point && x == other.x;\n}\n";
    assert_eq!(compare_collection_fields_by_value(source), source);
}

#[test]
#[ignore = "requires dart on PATH"]
fn rewritten_classes_are_equal_by_value_in_dart() {
    let program = format!(
        "{}
CrawlConfig build({{String path = 'a', int byte = 1, String header = 'v', String tag = 't', String member = 'm', bool empty = false}}) =>
    CrawlConfig(
      includePaths: empty ? <String>[] : <String>[path],
      seed: Uint8List.fromList(empty ? <int>[] : <int>[byte]),
      headers: empty ? <String, List<String>>{{}} : <String, List<String>>{{'k': <String>[header]}},
      tags: empty ? <String>{{}} : <String>{{tag}},
      groups: <(String, List<String>)>[('g', <String>[member])],
      name: 'n',
    );

void check(bool condition, String label) {{
  if (!condition) throw StateError(label);
}}

void main() {{
  for (final empty in [true, false]) {{
    final left = build(empty: empty);
    final right = build(empty: empty);
    check(left == right, 'equal values, empty: $empty');
    check(left.hashCode == right.hashCode, 'equal hashes, empty: $empty');
  }}
  check(build() != build(path: 'b'), 'list item');
  check(build() != build(byte: 2), 'typed list value');
  check(build() != build(header: 'w'), 'map value');
  check(build() != build(tag: 'u'), 'set item');
  check(build() != build(member: 'o'), 'list inside a record');
}}
",
        compare_collection_fields_by_value(FRB_CLASS)
    );
    let directory = tempfile::tempdir().expect("temporary directory");
    let script = directory.path().join("main.dart");
    std::fs::write(&script, program).expect("script");
    let output = std::process::Command::new("dart")
        .arg(&script)
        .output()
        .expect("run dart");
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
