use super::*;
use crate::core::config::NewAlefConfig;
use crate::core::ir::{EnumDef, FieldDef};

fn resolve_config(toml_text: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml_text).expect("valid config");
    cfg.resolve().expect("resolve").remove(0)
}

fn minimal_config() -> ResolvedCrateConfig {
    resolve_config(
        r#"
[workspace]
languages = ["dart"]
[[crates]]
name = "my-lib"
sources = []
"#,
    )
}

fn find_file<'a>(files: &'a [GeneratedFile], path: &str) -> &'a GeneratedFile {
    files
        .iter()
        .find(|f| f.path == std::path::Path::new(path))
        .unwrap_or_else(|| panic!("missing scaffolded file: {path}"))
}

fn simple_type(name: &str) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        has_serde: true,
        fields: vec![
            FieldDef {
                name: "count".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                ..Default::default()
            },
            FieldDef {
                name: "label".to_string(),
                ty: TypeRef::String,
                ..Default::default()
            },
        ],
        ..Default::default()
    }
}

/// A visible DTO whose fields are all plain primitives/`String` is literal-constructed
/// twice and compared for equality — the strongest safe check, since it fails to
/// compile on a dropped/renamed field and fails at runtime on broken equality, not
/// just on a missing symbol.
#[test]
fn scaffold_test_round_trips_a_simple_dto() {
    let api = ApiSurface {
        types: vec![simple_type("Widget")],
        ..Default::default()
    };
    let out = scaffold_dart_test(&api, &minimal_config(), "my_lib", "my_lib/my_lib.dart");

    assert!(
        out.contains("import 'package:my_lib/my_lib.dart' as my_lib;"),
        "got:\n{out}"
    );
    assert!(
        out.contains("test('Widget equality holds for identical field values'"),
        "got:\n{out}"
    );
    assert!(
        out.contains("final a = my_lib.Widget(count: 1, label: 'alef-scaffold');"),
        "got:\n{out}"
    );
    assert!(
        out.contains("final b = my_lib.Widget(count: 1, label: 'alef-scaffold');"),
        "got:\n{out}"
    );
    assert!(out.contains("expect(a, equals(b));"), "got:\n{out}");
    assert!(
        !out.contains("expect(1 + 1, equals(2));"),
        "must not be the vacuous placeholder, got:\n{out}"
    );
    assert!(
        !out.contains("ignore: unused_import"),
        "the import is actually used here, got:\n{out}"
    );
}

/// An opaque type has no client-constructible representation, so it can't be literal
/// -constructed; the seed falls back to a compile-time existence check on the type
/// name instead of skipping straight to the vacuous placeholder.
#[test]
fn scaffold_test_falls_back_to_existence_check_for_an_opaque_type() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "Client".to_string(),
            is_opaque: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_dart_test(&api, &minimal_config(), "my_lib", "my_lib/my_lib.dart");

    assert!(out.contains("test('my_lib exposes `Client`'"), "got:\n{out}");
    assert!(out.contains("expect(my_lib.Client, isNotNull);"), "got:\n{out}");
    assert!(!out.contains("equals(b)"), "got:\n{out}");
}

/// A DTO with an unsupported field shape (e.g. `Optional<T>`) can't be literal
/// -constructed safely by this seed either — it also falls back to the existence
/// check rather than emitting a construction call with a guessed value.
#[test]
fn scaffold_test_falls_back_to_existence_check_for_unsupported_field_shape() {
    let api = ApiSurface {
        types: vec![TypeDef {
            name: "Config".to_string(),
            has_serde: true,
            fields: vec![FieldDef {
                name: "nickname".to_string(),
                ty: TypeRef::Optional(Box::new(TypeRef::String)),
                optional: true,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_dart_test(&api, &minimal_config(), "my_lib", "my_lib/my_lib.dart");

    assert!(out.contains("test('my_lib exposes `Config`'"), "got:\n{out}");
    assert!(out.contains("expect(my_lib.Config, isNotNull);"), "got:\n{out}");
}

/// With no visible struct at all, a visible enum is checked for existence instead.
#[test]
fn scaffold_test_falls_back_to_existence_check_for_an_enum_when_no_types_exist() {
    let api = ApiSurface {
        enums: vec![EnumDef {
            name: "Color".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let out = scaffold_dart_test(&api, &minimal_config(), "my_lib", "my_lib/my_lib.dart");

    assert!(out.contains("test('my_lib exposes `Color`'"), "got:\n{out}");
    assert!(out.contains("expect(my_lib.Color, isNotNull);"), "got:\n{out}");
}

/// `binding_excluded` types were never emitted into the generated Dart module, so the
/// seed must skip them rather than asserting against a type that doesn't exist.
#[test]
fn scaffold_test_skips_binding_excluded_types() {
    let api = ApiSurface {
        types: vec![
            TypeDef {
                name: "Hidden".to_string(),
                is_opaque: true,
                binding_excluded: true,
                ..Default::default()
            },
            TypeDef {
                name: "Visible".to_string(),
                is_opaque: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    let out = scaffold_dart_test(&api, &minimal_config(), "my_lib", "my_lib/my_lib.dart");

    assert!(out.contains("Visible"), "got:\n{out}");
    assert!(!out.contains("Hidden"), "got:\n{out}");
}

/// A genuinely empty API surface (no Rust code written yet) has nothing to assert
/// against beyond the import resolving — the only honest seed content, and the only
/// case where the placeholder assertion is legitimate.
#[test]
fn scaffold_test_falls_back_to_placeholder_when_api_surface_is_empty() {
    let out = scaffold_dart_test(
        &ApiSurface::default(),
        &minimal_config(),
        "my_lib",
        "my_lib/my_lib.dart",
    );

    assert!(
        out.contains("import 'package:my_lib/my_lib.dart' as my_lib;"),
        "got:\n{out}"
    );
    assert!(out.contains("test('placeholder', () {"), "got:\n{out}");
    assert!(out.contains("expect(1 + 1, equals(2));"), "got:\n{out}");
    assert!(
        out.contains("ignore: unused_import"),
        "placeholder never references the import, got:\n{out}"
    );
}

/// End-to-end through `scaffold_dart`: the emitted test file at
/// `test/{module}_test.dart` must carry a real assertion against the generated API
/// (not the vacuous `expect(1 + 1, equals(2))` placeholder) whenever the API surface
/// has something to assert against, and must be `generated_header: false` so the
/// create-only write-path guard (`write_scaffold_files_report`'s `can_skip`) never
/// overwrites a real hand-written suite once one exists at that path.
#[test]
fn scaffold_dart_emits_real_test_assertions_and_is_create_only() {
    let api = ApiSurface {
        crate_name: "my-lib".to_string(),
        types: vec![simple_type("Widget")],
        ..Default::default()
    };
    let files = scaffold_dart(&api, &minimal_config()).expect("scaffold");
    let test_file = find_file(&files, "packages/dart/test/my_lib_test.dart");

    assert!(
        !test_file.generated_header,
        "test seed must be generated_header: false (create-only)"
    );
    assert!(test_file.content.contains("equals(b)"), "got:\n{}", test_file.content);
    assert!(
        !test_file.content.contains("expect(1 + 1, equals(2));"),
        "must not emit the old vacuous placeholder test, got:\n{}",
        test_file.content
    );
}

/// Literal-for-literal reference set used by the migration tests below, all three
/// verified by directly reading `packages/dart/test/*.dart` in the named repo:
/// html-to-markdown carries the oldest placeholder shape on disk (no `package:`
/// import, no rationale comment -- exactly the shape a byte-match against the
/// *current* generator output would miss); liter-llm and tree-sitter-language-pack
/// are real hand-written suites that must never be touched.
fn h2m_historical_placeholder() -> &'static str {
    "import 'package:test/test.dart';\n\nvoid main() {\n  test('placeholder', () {\n    expect(1 + 1, equals(2));\n  });\n}\n"
}

fn liter_llm_hand_written_suite() -> &'static str {
    "import 'package:liter_llm/liter_llm.dart';\nimport 'package:test/test.dart';\n\nvoid main() {\n  test('AuthConfig equality is based on authType and envVar', () {\n    const a = AuthConfig(authType: AuthType.bearer, envVar: 'OPENAI_API_KEY');\n    const b = AuthConfig(authType: AuthType.bearer, envVar: 'OPENAI_API_KEY');\n    const c = AuthConfig(authType: AuthType.apiKey, envVar: 'OPENAI_API_KEY');\n\n    expect(a, equals(b));\n    expect(a.hashCode, equals(b.hashCode));\n    expect(a, isNot(equals(c)));\n  });\n}\n"
}

/// Verbatim copy of tree-sitter-language-pack's real
/// `packages/dart/test/tree_sitter_language_pack_test.dart` (162 lines, 17 `expect(`
/// calls across 18 `test(` blocks) -- the largest, most structurally different of the
/// three real hand-written suites checked against this predicate: `group()` nesting,
/// `setUpAll`/`tearDownAll`, async tests, and an unrelated `expectLater(` (which must
/// not be miscounted as `expect(`, since `expectLater(` does not contain the literal
/// substring `expect(` followed immediately by `(`... it contains `expect` followed by
/// `Later(`, so it is correctly excluded by construction, not by a special case).
const TREE_SITTER_LANGUAGE_PACK_HAND_WRITTEN_SUITE: &str = r#"import 'package:test/test.dart';
import 'package:tree_sitter_language_pack/tree_sitter_language_pack.dart';
import 'package:tree_sitter_language_pack/src/tree_sitter_language_pack_bridge_generated/frb_generated.dart' show RustLib;

// Requires the native `tree-sitter-language-pack-dart` Rust crate to be built
// via `mise run dart:build`, which compiles with TSLP_LINK_MODE=static and
// TSLP_LANGUAGES=mojo,nim,norg. Every test that needs a
// real grammar (parsing, root-node kind, `process()`) uses "nim", one of
// those three statically-compiled languages, so this suite needs no network
// access and no warm download cache. "python"/"rust"/"markdown" appear only
// as literal data values in the pure language-detection tests below, which
// consult a static extension/shebang lookup table and never touch a parser.

void main() {
  var rustLibInitialized = false;

  setUpAll(() async {
    await RustLib.init();
    rustLibInitialized = true;
  });

  tearDownAll(() async {
    if (rustLibInitialized) {
      RustLib.dispose();
    }
  });

  group('language detection (pure, no grammar required)', () {
    test('should_map_py_extension_to_python', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguageFromExtension('py');
      expect(result, equals('python'), reason: '"py" is a well-known extension and must resolve to "python"');
    });

    test('should_match_extensions_case_insensitively', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguageFromExtension('RS');
      expect(result, equals('rust'), reason: 'extension matching must be case-insensitive per documented behavior');
    });

    test('should_return_null_for_unrecognized_extension', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguageFromExtension(
        'this-extension-does-not-exist-anywhere',
      );
      expect(result, isNull, reason: 'unrecognized extensions must not resolve to any language');
    });

    test('should_detect_rust_from_file_path', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguageFromPath('src/main.rs');
      expect(result, equals('rust'));
    });

    test('should_return_null_for_path_without_extension', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguageFromPath('Makefile');
      expect(result, isNull, reason: 'a path with no extension has nothing to detect from');
    });

    test('should_detect_python_from_env_shebang', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguageFromContent('#!/usr/bin/env python3\npass');
      expect(result, equals('python'));
    });

    test('should_return_null_when_content_has_no_shebang', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguageFromContent('no shebang here');
      expect(result, isNull);
    });

    test('should_alias_detect_language_to_path_extension_lookup', () async {
      final result = await TreeSitterLanguagePackBridge.detectLanguage('README.md');
      expect(result, equals('markdown'), reason: 'detectLanguage is documented as a path/extension detection alias');
    });
  });

  group('bundled queries (pure, no grammar required)', () {
    test('should_return_null_highlights_query_for_unknown_language', () async {
      final result = await TreeSitterLanguagePackBridge.getHighlightsQuery('this-language-does-not-exist');
      expect(result, isNull);
    });
  });

  group('registry (statically compiled "nim", no network required)', () {
    test('should_report_statically_compiled_language_as_available', () async {
      final result = await TreeSitterLanguagePackBridge.hasLanguage('nim');
      expect(result, isTrue, reason: 'nim is compiled in by mise run dart:build (TSLP_LANGUAGES=mojo,nim,norg)');
    });

    test('should_report_unknown_language_as_unavailable', () async {
      final result = await TreeSitterLanguagePackBridge.hasLanguage('totally-bogus-language-name');
      expect(result, isFalse);
    });

    test('should_list_statically_compiled_language_in_available_languages', () async {
      final result = await TreeSitterLanguagePackBridge.availableLanguages();
      expect(result, contains('nim'));
    });

    test('should_keep_language_count_consistent_with_available_languages_list', () async {
      final count = await TreeSitterLanguagePackBridge.languageCount();
      final names = await TreeSitterLanguagePackBridge.availableLanguages();
      expect(
        count,
        equals(names.length),
        reason: 'languageCount() must always equal availableLanguages().length; a mismatch means one of the two '
            'accessors is stale relative to the other',
      );
    });
  });

  group('parsing (statically compiled "nim", no network required)', () {
    // parsers/nim/src/grammar.json names its start rule "module", and
    // node-types.json confirms "module" is a named node type — verified
    // directly against the grammar sources vendored in this repo, not
    // assumed from another language's doc example.
    test('should_parse_nim_source_to_a_module_root_node', () async {
      final parser = await TreeSitterLanguagePackBridge.getParser('nim');
      final tree = await parser.parse(source: 'echo "hello"');
      expect(tree, isNotNull, reason: 'parsing valid nim source must produce a tree');
      final root = await tree!.rootNode();
      final kind = await root.kind();
      expect(kind, equals('module'), reason: 'nim\'s tree-sitter grammar names its root node "module"');
    });

    // fixtures/smoke/nim.json asserts `not_error` for this exact source, so
    // it is known-valid nim, not a guess.
    test('should_report_zero_errors_for_syntactically_valid_nim', () async {
      final config = await createProcessConfigFromJson(json: '{"language":"nim"}');
      final result = await TreeSitterLanguagePackBridge.process('echo "hello"', config: config);
      expect(result.language, equals('nim'));
      expect(result.metrics.errorCount, equals(0));
    });

    // No structure-extraction test: crates/ts-pack-core/src/intel/intelligence.rs
    // `structure_kind_at()` matches an exact, hardcoded set of tree-sitter node
    // kind names (`function_definition`, `function_item`, `struct_item`, ...),
    // and nim's grammar (parsers/nim/src/node-types.json) uses none of them —
    // its declarations are named `declaration` / `declColonEquals`. Structure
    // extraction is therefore unimplemented for nim and would always report an
    // empty list; asserting that would be vacuous, so the test is omitted
    // rather than weakened to a truthiness check.
  });

  group('error paths', () {
    test('should_throw_when_getting_an_unknown_language', () async {
      await expectLater(
        TreeSitterLanguagePackBridge.getLanguage('this-language-does-not-exist-anywhere'),
        throwsA(anything),
      );
    });

    test('should_throw_when_getting_a_parser_for_an_unknown_language', () async {
      await expectLater(
        TreeSitterLanguagePackBridge.getParser('this-language-does-not-exist-anywhere'),
        throwsA(anything),
      );
    });

    test('should_throw_when_processing_with_an_empty_language_name', () async {
      await expectLater(() async {
        final config = await createProcessConfigFromJson(json: '{"language":""}');
        return TreeSitterLanguagePackBridge.process('hello', config: config);
      }(), throwsA(anything));
    });
  });
}
"#;

/// `is_vacuous_dart_placeholder` fires for html-to-markdown's real on-disk shape
/// (1 `expect(`, 1 `test(`) and refuses liter-llm's and tree-sitter-language-pack's
/// real hand-written suites (3/1 and 17/18 respectively) -- pinning the counts this
/// predicate depends on directly against the trees the migration exists to repair,
/// not just against synthetic fixtures.
#[test]
fn vacuity_signature_matches_real_consumer_trees() {
    assert!(is_vacuous_dart_placeholder(h2m_historical_placeholder()));
    assert!(!is_vacuous_dart_placeholder(liter_llm_hand_written_suite()));
    assert!(!is_vacuous_dart_placeholder(
        TREE_SITTER_LANGUAGE_PACK_HAND_WRITTEN_SUITE
    ));
}

/// tree-sitter-language-pack's real 162-line hand-written suite, the largest and
/// structurally most different of the three real trees checked, must never be
/// reported as a migration candidate.
#[test]
fn does_not_touch_the_tree_sitter_language_pack_hand_written_suite() {
    let dir = tempfile::tempdir().expect("tempdir");
    let test_dir = dir.path().join("packages/dart/test");
    std::fs::create_dir_all(&test_dir).expect("create packages/dart/test");
    let hand_written = TREE_SITTER_LANGUAGE_PACK_HAND_WRITTEN_SUITE;
    std::fs::write(test_dir.join("tree_sitter_language_pack_test.dart"), hand_written)
        .expect("write hand-written test");

    let relative_path = std::path::Path::new("packages/dart/test/tree_sitter_language_pack_test.dart");
    let changed = migrate_dart_placeholder_test(dir.path(), relative_path, "anything else entirely")
        .expect("migration must not error");
    assert!(!changed, "a hand-written test must never be reported as changed");

    let on_disk = std::fs::read_to_string(test_dir.join("tree_sitter_language_pack_test.dart")).expect("read file");
    assert_eq!(on_disk, hand_written, "hand-written test must survive byte-for-byte");
}

/// Requirement 1: the *current* generator's own placeholder output -- regenerated
/// here, never hardcoded, since hardcoding this exact string is how the byte-match
/// version of this migration silently stopped matching its own generator's output
/// after the template grew a rationale comment -- still migrates.
#[test]
fn migrates_the_current_generators_placeholder_output() {
    let dir = tempfile::tempdir().expect("tempdir");
    let test_dir = dir.path().join("packages/dart/test");
    std::fs::create_dir_all(&test_dir).expect("create packages/dart/test");
    let current_placeholder = dart_placeholder_test("my_lib", "my_lib/my_lib.dart");
    std::fs::write(test_dir.join("my_lib_test.dart"), &current_placeholder).expect("write current placeholder");

    let replacement = dart_equality_round_trip_test(
        "my_lib",
        "my_lib/my_lib.dart",
        "Widget",
        &[SimpleDartField {
            label: "count".to_string(),
            literal: "1".to_string(),
        }],
    );
    let relative_path = std::path::Path::new("packages/dart/test/my_lib_test.dart");
    let changed =
        migrate_dart_placeholder_test(dir.path(), relative_path, &replacement).expect("migration must not error");
    assert!(
        changed,
        "the current generator's own placeholder must be reported as changed"
    );

    let on_disk = std::fs::read_to_string(test_dir.join("my_lib_test.dart")).expect("read migrated file");
    assert_eq!(on_disk, replacement);
}

/// Requirement 2: the exact marker-less, import-less shape found on disk in
/// html-to-markdown -- the historical placeholder revision this migration exists to
/// reach, and the one a byte-match against only the current template would miss --
/// migrates, and a second pass over the result is a no-op (requirement 4).
#[test]
fn migrates_the_h2m_historical_shape_and_is_idempotent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let test_dir = dir.path().join("packages/dart/test");
    std::fs::create_dir_all(&test_dir).expect("create packages/dart/test");
    std::fs::write(
        test_dir.join("html_to_markdown_rs_test.dart"),
        h2m_historical_placeholder(),
    )
    .expect("write h2m historical placeholder");

    let replacement = dart_equality_round_trip_test(
        "html_to_markdown_rs",
        "html_to_markdown_rs/html_to_markdown_rs.dart",
        "Widget",
        &[SimpleDartField {
            label: "count".to_string(),
            literal: "1".to_string(),
        }],
    );
    let relative_path = std::path::Path::new("packages/dart/test/html_to_markdown_rs_test.dart");
    let changed =
        migrate_dart_placeholder_test(dir.path(), relative_path, &replacement).expect("migration must not error");
    assert!(
        changed,
        "h2m's real historical placeholder shape must be reported as changed"
    );

    let on_disk = std::fs::read_to_string(test_dir.join("html_to_markdown_rs_test.dart")).expect("read migrated file");
    assert_eq!(on_disk, replacement);

    let changed_again =
        migrate_dart_placeholder_test(dir.path(), relative_path, &replacement).expect("second pass must not error");
    assert!(
        !changed_again,
        "second pass over an already-migrated file must be a no-op"
    );
}

/// Requirement 3: liter-llm's real hand-written suite (3 `expect(` calls, a
/// descriptive test name, no `'placeholder'` anywhere) must never be touched, byte
/// for byte -- the same guarantee `migrate_build_zig_test_target` provides for
/// `build.zig`.
#[test]
fn does_not_touch_the_liter_llm_hand_written_suite() {
    let dir = tempfile::tempdir().expect("tempdir");
    let test_dir = dir.path().join("packages/dart/test");
    std::fs::create_dir_all(&test_dir).expect("create packages/dart/test");
    let hand_written = liter_llm_hand_written_suite();
    std::fs::write(test_dir.join("liter_llm_test.dart"), hand_written).expect("write hand-written test");

    let relative_path = std::path::Path::new("packages/dart/test/liter_llm_test.dart");
    let changed = migrate_dart_placeholder_test(dir.path(), relative_path, "anything else entirely")
        .expect("migration must not error");
    assert!(!changed, "a hand-written test must never be reported as changed");

    let on_disk = std::fs::read_to_string(test_dir.join("liter_llm_test.dart")).expect("read file");
    assert_eq!(on_disk, hand_written, "hand-written test must survive byte-for-byte");
}

/// Requirement 5: a `test/*_test.dart` that does not exist yet (nothing scaffolded so
/// far) must not be created or error -- there is nothing to migrate.
#[test]
fn migrate_dart_placeholder_is_a_no_op_when_file_does_not_exist() {
    let dir = tempfile::tempdir().expect("tempdir");
    let relative_path = std::path::Path::new("packages/dart/test/my_lib_test.dart");
    let changed = migrate_dart_placeholder_test(dir.path(), relative_path, "new content").expect("must not error");
    assert!(!changed);
    assert!(!dir.path().join(relative_path).exists());
}

#[test]
fn should_raise_a_pre_existing_alef_pubspec_to_the_central_dart_sdk_floor() {
    let dir = tempfile::tempdir().expect("tempdir");
    let package_dir = dir.path().join("packages/dart");
    std::fs::create_dir_all(&package_dir).expect("create packages/dart");
    let stale = r#"name: my_lib
description: Generated Dart bindings for my-lib
version: 1.0.0
environment:
  sdk: '>=3.11.0 <4.0.0'
executables:
  download_libs:
dependencies:
  http: '^1.6.0'
  crypto: '^3.0.7'
  flutter_rust_bridge: 2.11.1
  freezed_annotation: '^3.1.0'
dev_dependencies:
  freezed: '^4.0.0'
"#;
    std::fs::write(package_dir.join("pubspec.yaml"), stale).expect("write stale pubspec");

    let relative_path = std::path::Path::new("packages/dart/pubspec.yaml");
    let changed = migrate_dart_pubspec_sdk_floor(dir.path(), relative_path).expect("migration must not error");
    assert!(changed, "the stale Alef pubspec must be reported as changed");

    let on_disk = std::fs::read_to_string(package_dir.join("pubspec.yaml")).expect("read migrated pubspec");
    assert!(
        on_disk.contains(&format!(
            "sdk: '{}'",
            crate::core::template_versions::toolchain::DART_SDK_CONSTRAINT
        )),
        "the migrated pubspec must use Alef's central Dart SDK floor:\n{on_disk}"
    );
    assert!(
        !on_disk.contains(">=3.11.0"),
        "the incompatible pre-Freezed-4 floor must be removed:\n{on_disk}"
    );

    let changed_again =
        migrate_dart_pubspec_sdk_floor(dir.path(), relative_path).expect("second migration must not error");
    assert!(!changed_again, "the migration must converge in one pass");
}

#[test]
fn should_raise_a_double_quoted_alef_pubspec_sdk_floor() {
    let dir = tempfile::tempdir().expect("tempdir");
    let package_dir = dir.path().join("packages/dart");
    std::fs::create_dir_all(&package_dir).expect("create packages/dart");
    let stale = r#"name: xberg
environment:
  sdk: ">=3.11.0 <4.0.0"
executables:
  download_libs:
dependencies:
  crypto: "^3.0.6"
dev_dependencies:
  # Required by flutter_rust_bridge_codegen 2.x for sealed classes. Pinned to a
  # stable release: flutter_rust_bridge_codegen 2.12.0 rejects a prerelease
  # (4.0.0-dev.3 gets "InvalidDep: Please update version of freezed... >=1.0.0"
  # from its own version gate, which excludes prereleases from a plain
  # `>=1.0.0` bound) even though pub itself resolves it happily. Stable 4.0.0
  # needs Dart SDK >=3.13.0, ahead of this package's ">=3.11.0 <4.0.0"
  # constraint, so stay on the 3.x line until the SDK floor moves.
  freezed: "^4.0.0"
"#;
    std::fs::write(package_dir.join("pubspec.yaml"), stale).expect("write stale pubspec");

    let relative_path = std::path::Path::new("packages/dart/pubspec.yaml");
    let changed = migrate_dart_pubspec_sdk_floor(dir.path(), relative_path).expect("migration must not error");
    assert!(changed, "the double-quoted Alef pubspec must be reported as changed");

    let on_disk = std::fs::read_to_string(package_dir.join("pubspec.yaml")).expect("read migrated pubspec");
    assert!(
        on_disk.contains(&format!(
            "sdk: \"{}\"",
            crate::core::template_versions::toolchain::DART_SDK_CONSTRAINT
        )),
        "the migration must preserve the manifest's double-quote style:\n{on_disk}"
    );
    assert!(
        !on_disk.contains("stay on the 3.x line until the SDK floor moves"),
        "the migration must retract the now-false SDK-floor comment:\n{on_disk}"
    );
    assert!(
        on_disk.contains("# Required by flutter_rust_bridge_codegen 2.x for sealed classes.\n  freezed:"),
        "the migration must retain the current dependency rationale:\n{on_disk}"
    );
}

#[test]
fn should_not_touch_a_custom_pubspec_with_the_historical_sdk_constraint() {
    let dir = tempfile::tempdir().expect("tempdir");
    let package_dir = dir.path().join("packages/dart");
    std::fs::create_dir_all(&package_dir).expect("create packages/dart");
    let custom = "name: custom_app\nenvironment:\n  sdk: '>=3.11.0 <4.0.0'\ndependencies:\n  path: ^1.9.0\n";
    std::fs::write(package_dir.join("pubspec.yaml"), custom).expect("write custom pubspec");

    let relative_path = std::path::Path::new("packages/dart/pubspec.yaml");
    let changed = migrate_dart_pubspec_sdk_floor(dir.path(), relative_path).expect("migration must not error");
    assert!(!changed, "a custom manifest must not be reported as changed");
    assert_eq!(
        std::fs::read_to_string(package_dir.join("pubspec.yaml")).expect("read custom pubspec"),
        custom,
        "a custom manifest must survive byte-for-byte"
    );
}

#[test]
fn should_replace_stale_pubignore_that_excludes_native_libraries() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pkg_dir = dir.path().join("packages/dart");
    std::fs::create_dir_all(&pkg_dir).expect("create packages/dart");
    std::fs::write(pkg_dir.join(".pubignore"), STALE_PUBIGNORE).expect("write stale .pubignore");

    let replacement = "android/\nios/\nblobs/\nrust/\nexample/\ntest/\n";
    let relative_path = std::path::Path::new("packages/dart/.pubignore");
    let changed = migrate_dart_pubignore(dir.path(), relative_path, replacement).expect("migration must not error");
    assert!(changed, "the known-stale .pubignore must be reported as changed");

    let on_disk = std::fs::read_to_string(pkg_dir.join(".pubignore")).expect("read migrated file");
    assert_eq!(on_disk, replacement);
    assert!(
        !on_disk.contains("lib/src/native/") && !on_disk.contains("*.so"),
        "native FFI libraries must no longer be excluded"
    );

    let changed_again =
        migrate_dart_pubignore(dir.path(), relative_path, replacement).expect("second pass must not error");
    assert!(
        !changed_again,
        "second pass over an already-migrated file must be a no-op"
    );
}

#[test]
fn should_not_touch_a_hand_edited_pubignore() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pkg_dir = dir.path().join("packages/dart");
    std::fs::create_dir_all(&pkg_dir).expect("create packages/dart");
    let hand_written =
        "android/\nios/\nblobs/\nlib/src/native/\nrust/\nexample/\ntest/\n*.so\n*.dylib\n*.dll\ncustom_ignore/\n";
    std::fs::write(pkg_dir.join(".pubignore"), hand_written).expect("write hand-edited .pubignore");

    let relative_path = std::path::Path::new("packages/dart/.pubignore");
    let changed = migrate_dart_pubignore(
        dir.path(),
        relative_path,
        "android/\nios/\nblobs/\nrust/\nexample/\ntest/\n",
    )
    .expect("migration must not error");
    assert!(!changed, "a .pubignore with any consumer edit must never be touched");

    let on_disk = std::fs::read_to_string(pkg_dir.join(".pubignore")).expect("read file");
    assert_eq!(
        on_disk, hand_written,
        "hand-edited .pubignore must survive byte-for-byte"
    );
}

#[test]
fn migrate_dart_pubignore_is_a_no_op_when_file_does_not_exist() {
    let dir = tempfile::tempdir().expect("tempdir");
    let relative_path = std::path::Path::new("packages/dart/.pubignore");
    let changed = migrate_dart_pubignore(dir.path(), relative_path, "new content").expect("must not error");
    assert!(!changed);
    assert!(!dir.path().join(relative_path).exists());
}
