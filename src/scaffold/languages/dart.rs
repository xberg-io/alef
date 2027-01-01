use crate::backends::dart::ident::dart_safe_ident;
use crate::backends::dart::naming::{dart_frb_version, dart_style};
use crate::codegen::shared::binding_fields;
use crate::core::backend::GeneratedFile;
use crate::core::config::{DartStyle, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, PrimitiveType, TypeDef, TypeRef};
use crate::core::template_versions::{pub_dev, toolchain};
use crate::scaffold::{readme_language_configured, scaffold_meta};
use anyhow::Context as _;
use heck::ToLowerCamelCase;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The pubspec `topics` list for the configured keywords. pub.dev accepts at most five topics of
/// 2 to 32 lowercase letters, digits and single hyphens, starting with a letter and not ending with
/// a hyphen, and rejects the publish otherwise, so a keyword is rewritten into that form or dropped.
fn pub_topics_block(keywords: &[String]) -> String {
    let mut topics: Vec<String> = Vec::new();
    for keyword in keywords {
        let words: Vec<String> = keyword
            .split([' ', '_', '-'])
            .filter(|word| !word.is_empty())
            .map(str::to_ascii_lowercase)
            .collect();
        let topic = words.join("-");
        let accepted = (2..=32).contains(&topic.len())
            && topic.starts_with(|first: char| first.is_ascii_lowercase())
            && topic
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        if accepted && !topics.contains(&topic) && topics.len() < 5 {
            topics.push(topic);
        }
    }
    if topics.is_empty() {
        return String::new();
    }
    let items: String = topics.iter().map(|topic| format!("  - {topic}\n")).collect();
    format!("topics:\n{items}")
}

pub(crate) fn scaffold_dart(api: &ApiSurface, config: &ResolvedCrateConfig) -> anyhow::Result<Vec<GeneratedFile>> {
    let meta = scaffold_meta(config);
    let version = &api.version;
    let pubspec_name = config.dart_pubspec_name();
    let module_name = api.crate_name.replace('-', "_");

    let flutter_rust_bridge = dart_frb_version(config);
    let dart_sdk = toolchain::DART_SDK_CONSTRAINT;
    let test_package = pub_dev::TEST_PACKAGE;
    let lints = pub_dev::LINTS;
    let ffi_package = pub_dev::FFI_PACKAGE;
    let freezed_annotation = pub_dev::FREEZED_ANNOTATION;
    let json_annotation = pub_dev::JSON_ANNOTATION;
    let freezed = pub_dev::FREEZED;
    let build_runner = pub_dev::BUILD_RUNNER;
    let json_serializable = pub_dev::JSON_SERIALIZABLE;
    let hooks = pub_dev::HOOKS;
    let code_assets = pub_dev::CODE_ASSETS;
    let http_package = pub_dev::HTTP_PACKAGE;
    let crypto_package = pub_dev::CRYPTO;
    let style = dart_style(config);

    let dependency_block = match style {
        DartStyle::Frb => format!(
            r#"  # FRB runtime is pure-Dart; works in both Flutter and server-Dart contexts.
  # Pinned exactly, not with a caret: flutter_rust_bridge asserts at RustLib.init() that the
  # Dart runtime version equals the version its codegen ran as, and the sibling Rust crate
  # carries an `=` pin on the same constant. A caret lets `dart pub get` satisfy a stale
  # pubspec.lock with an older minor and hand the app a "codegen version (X) should be the same
  # as runtime version (Y)" Bad state at first call -- a range on one side of an equality
  # requirement is drift waiting to happen. ~keep
  flutter_rust_bridge: {flutter_rust_bridge}
  # FRB codegen-2.x emits `@freezed` sealed classes annotated with these.
  freezed_annotation: '{freezed_annotation}'
  json_annotation: '{json_annotation}'
"#,
            flutter_rust_bridge = flutter_rust_bridge,
            freezed_annotation = freezed_annotation,
            json_annotation = json_annotation,
        ),
        DartStyle::Ffi => format!(
            r#"  # Raw dart:ffi bindings use package:ffi for native memory helpers.
  ffi: '{ffi_package}'
  # Native-assets build hook resolves the FFI shared library at consumer build time (Dart 3.0+).
  hooks: '{hooks}'
  code_assets: '{code_assets}'
  # Product-type DTOs use @freezed annotation for code generation.
  freezed_annotation: '{freezed_annotation}'
  json_annotation: '{json_annotation}'
"#,
            ffi_package = ffi_package,
            hooks = hooks,
            code_assets = code_assets,
            freezed_annotation = freezed_annotation,
            json_annotation = json_annotation,
        ),
    };
    let dev_dependency_block = match style {
        DartStyle::Frb => format!(
            r#"  # Required by flutter_rust_bridge_codegen 2.x for sealed classes.
  freezed: '{freezed}'
  build_runner: '{build_runner}'
  json_serializable: '{json_serializable}'
"#,
            freezed = freezed,
            build_runner = build_runner,
            json_serializable = json_serializable,
        ),
        DartStyle::Ffi => format!(
            r#"  # Required for product-type DTO code generation (@freezed annotation).
  freezed: '{freezed}'
  build_runner: '{build_runner}'
  json_serializable: '{json_serializable}'
"#,
            freezed = freezed,
            build_runner = build_runner,
            json_serializable = json_serializable,
        ),
    };

    let repository_line = meta
        .configured_repository
        .as_deref()
        .map(|repository| format!("repository: {repository}\n"))
        .unwrap_or_default();
    let homepage_line = if meta.homepage.is_empty() {
        String::new()
    } else {
        format!("homepage: {}\n", meta.homepage)
    };

    let issue_tracker_line = if meta.issues.is_empty() {
        String::new()
    } else {
        format!("issue_tracker: {}\n", meta.issues)
    };
    let documentation_line = if meta.documentation.is_empty() {
        String::new()
    } else {
        format!("documentation: {}\n", meta.documentation)
    };
    let topics_block = pub_topics_block(&meta.keywords);

    let capsule_dependency_lines: String = {
        let mut deps: Vec<(String, String)> = config
            .dart
            .as_ref()
            .map(|c| {
                c.capsule_types
                    .values()
                    .filter(|cap| !cap.package.is_empty())
                    .map(|cap| {
                        let ver = if cap.package_version.is_empty() {
                            "any".to_string()
                        } else {
                            cap.package_version.clone()
                        };
                        (cap.package.clone(), ver)
                    })
                    .collect()
            })
            .unwrap_or_default();
        deps.sort();
        deps.dedup();
        deps.iter().map(|(pkg, ver)| format!("  {pkg}: '{ver}'\n")).collect()
    };

    let pubspec_yaml = format!(
        r#"name: {name}
description: {description}
version: {version}
{repository_line}{homepage_line}{issue_tracker_line}{documentation_line}{topics_block}environment:
  sdk: '{dart_sdk}'
executables:
  download_libs:
dependencies:
  http: '{http_package}'
  # SHA-256 verification of downloaded native-library release assets.
  crypto: '{crypto_package}'
{capsule_dependency_lines}{dependency_block}dev_dependencies:
  test: '{test_package}'
  lints: '{lints}'
{dev_dependency_block}"#,
        name = pubspec_name,
        description = meta.description,
        version = version,
        repository_line = repository_line,
        homepage_line = homepage_line,
        issue_tracker_line = issue_tracker_line,
        documentation_line = documentation_line,
        topics_block = topics_block,
        capsule_dependency_lines = capsule_dependency_lines,
        http_package = http_package,
        crypto_package = crypto_package,
    );

    let generated_dir = format!("lib/src/{module_name}_bridge_generated/**");

    let analysis_options_yaml = format!(
        r#"include: package:lints/recommended.yaml

analyzer:
  exclude:
    - lib/src/frb/**
    - {generated_dir}
    - example/**
    - lib/src/traits.dart

linter:
  rules:
    - avoid_empty_else
    - avoid_print
    - avoid_relative_lib_imports
    - avoid_returning_this
    - avoid_slow_async_io
    - cancel_subscriptions
    - close_sinks
    - comment_references
    - control_flow_in_finally
    - empty_statements
    - hash_and_equals
    - literal_only_boolean_expressions
    - no_adjacent_strings_in_list
    - no_duplicate_case_values
    - prefer_void_to_null
    - throw_in_finally
    - unnecessary_statements
    - unrelated_type_equality_checks
"#
    );

    let gitignore = ".dart_tool/\nbuild/\npubspec.lock\n.alef-frb-*.yaml\n";

    // NOTE: do NOT exclude lib/src/native/ or *.so/*.dylib/*.dll here. Native FFI
    // libraries are staged into lib/src/native/<rid>/ at publish time and MUST ship in
    // the pub.dev tarball; .pubignore fully replaces git-based file listing, so excluding
    // them silently strips the natives and consumers cannot load the FFI library.
    let pubignore = "android/\nios/\nblobs/\nrust/\nexample/\ntest/\n";

    // `package:` URIs require at least one path segment after the package name.
    // FRB style exports the public API through the default barrel file at
    // `lib/{module_name}.dart` (see `barrel_name` in gen_bindings::generate_bindings,
    // which defaults to the same crate-derived module name used here). FFI style has
    // no barrel — the re-export wrapper lives at `lib/src/{module_name}.dart`
    // (see gen_ffi::emit). ~keep
    let package_import_path = match style {
        DartStyle::Frb => format!("{pubspec_name}/{module_name}.dart"),
        DartStyle::Ffi => format!("{pubspec_name}/src/{module_name}.dart"),
    };

    let test_dart = scaffold_dart_test(api, config, &module_name, &package_import_path);

    let crate_name = &api.crate_name;
    let build_commands = match style {
        DartStyle::Frb => r#"cargo build --manifest-path rust/Cargo.toml
flutter_rust_bridge_codegen generate
dart pub get
dart analyze
dart test"#
            .to_string(),
        DartStyle::Ffi => r#"cargo build --release -p {crate_name}-ffi
dart pub get
dart analyze
dart test"#
            .replace("{crate_name}", crate_name),
    };
    let license_section = meta
        .license
        .as_deref()
        .map(|license| format!("\n## License\n\n{license}\n"))
        .unwrap_or_default();

    // The bridge loads its native library in `RustLib.init()`; every call before it throws a
    // `StateError`. The barrel exports `RustLib`, so the package import is enough. ~keep
    let usage_section = match style {
        DartStyle::Frb => format!(
            r#"
## Usage

Load the native library once, before the first call:

```dart
import 'package:{package_import_path}';

Future<void> main() async {{
  await RustLib.init();
  // Call the generated API here.
}}
```
"#
        ),
        DartStyle::Ffi => String::new(),
    };

    let readme = format!(
        r#"# {pubspec_name}

{description}

## Installation

Add to your `pubspec.yaml`:

```yaml
dependencies:
  {pubspec_name}: ^{version}
```

Then run:

```sh
dart pub get
```
{usage_section}
## Building

From the repository root:

```sh
{build_commands}
```
"#,
        pubspec_name = pubspec_name,
        description = meta.description,
        version = version,
        usage_section = usage_section,
    ) + &license_section;

    let editorconfig = "[*]\ncharset = utf-8\nend_of_line = lf\ninsert_final_newline = true\n\n[*.dart]\nindent_style = space\nindent_size = 2\n";

    let changelog = format!(
        "# Changelog\n\nAll notable changes to this package will be documented in this file.\n\n## {version}\n\n- Initial release.\n",
        version = version,
    );

    let example_init = match style {
        DartStyle::Frb => format!(
            "  // Load the native library once, before the first call.\n  await {module_name}.RustLib.init();\n"
        ),
        DartStyle::Ffi => String::new(),
    };
    let example_dart = format!(
        r#"import 'package:{package_import_path}' as {module_name};

Future<void> main() async {{
{example_init}  print('Example: {pubspec_name} loaded successfully');
  // Add your API calls here after code generation
}}
"#,
        package_import_path = package_import_path,
        pubspec_name = pubspec_name,
        module_name = module_name,
        example_init = example_init,
    );

    let mut files = vec![
        GeneratedFile {
            path: PathBuf::from("packages/dart/pubspec.yaml"),
            content: pubspec_yaml,
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from("packages/dart/analysis_options.yaml"),
            content: analysis_options_yaml,
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from("packages/dart/.gitignore"),
            content: gitignore.to_string(),
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from("packages/dart/.pubignore"),
            content: pubignore.to_string(),
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from(format!("packages/dart/test/{module_name}_test.dart")),
            content: test_dart,
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from("packages/dart/.editorconfig"),
            content: editorconfig.to_string(),
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from(format!("packages/dart/example/{module_name}_example.dart")),
            content: example_dart,
            generated_header: false,
        },
        GeneratedFile {
            path: PathBuf::from("packages/dart/CHANGELOG.md"),
            content: changelog,
            generated_header: false,
        },
    ];
    // See the matching comment in `scaffold_swift`: once `[crates.readme.languages.dart]`
    // is configured, the README module owns this path end-to-end, and scaffold must not
    // compete with it as a second writer (#555). Inserted at its original position
    // (after `.editorconfig`, before the example) rather than appended, so file order
    // is unchanged for languages that still rely on this placeholder. ~keep
    if !readme_language_configured(config, "dart") {
        files.insert(
            6,
            GeneratedFile {
                path: PathBuf::from("packages/dart/README.md"),
                content: readme,
                generated_header: false,
            },
        );
    }

    if matches!(style, DartStyle::Ffi) {
        let build_dart = format!(
            r#"// Dart 3.0+ native-assets build hook.
// Resolves the FFI shared library produced by `cargo build --release -p {crate_name}-ffi`
// and bundles it into the consumer's Dart application at build time.
// See: https://dart.dev/interop/c-interop#native-assets

import 'dart:io' as io;
import 'package:code_assets/code_assets.dart';
import 'package:hooks/hooks.dart';

const _crateName = '{crate_name}';
const _packageName = '{pubspec_name}';

Future<void> main(List<String> args) async {{
  await build(args, (input, output) async {{
    if (!input.config.buildCodeAssets) {{
      return;
    }}
    final libFile = input.config.code.targetOS.dylibFileName(_crateName);
    final repoRoot = _findRepoRoot(io.Directory.current);
    final candidates = <io.File>[
      io.File('${{repoRoot.path}}/target/release/$libFile'),
      io.File('${{repoRoot.path}}/crates/${{_crateName}}-ffi/target/release/$libFile'),
      io.File('${{repoRoot.path}}/packages/dart/rust/target/release/$libFile'),
    ];
    for (final candidate in candidates) {{
      if (candidate.existsSync()) {{
        output.assets.code.add(CodeAsset(
          package: _packageName,
          name: '${{_packageName}}.dart',
          file: candidate.uri,
          linkMode: DynamicLoadingBundled(),
        ));
        return;
      }}
    }}
    throw StateError(
      'Native library $libFile not found. '
      'Build it with: cargo build --release -p ${{_crateName}}-ffi',
    );
  }});
}}

io.Directory _findRepoRoot(io.Directory start) {{
  io.Directory current = start;
  while (current.path != current.parent.path) {{
    if (io.File('${{current.path}}/Cargo.toml').existsSync() &&
        io.Directory('${{current.path}}/.git').existsSync()) {{
      return current;
    }}
    current = current.parent;
  }}
  return start;
}}
"#,
            crate_name = crate_name,
            pubspec_name = pubspec_name,
        );
        files.push(GeneratedFile {
            path: PathBuf::from("packages/dart/hook/build.dart"),
            content: build_dart,
            generated_header: false,
        });
    }

    Ok(files)
}

/// Build the seed content for `test/{module_name}_test.dart`.
///
/// `write_scaffold_files_report` treats `generated_header: false` as create-only, so once
/// a real suite exists at this path alef never overwrites it; this only ever seeds a fresh
/// project. The seed must not be vacuous — `expect(1 + 1, equals(2))` compiles and passes
/// no matter what the generated API looks like, exactly the "0 assertions, silently green"
/// defect the zig test-module fix (`scaffold_zig_test`) and the Swift seed
/// (`scaffold_swift_test`) already closed one layer down. So, mirroring `scaffold_swift_test`'s
/// approach, this asserts against the *real*, currently-generated API surface (`api`), in
/// order of how strong a check is safely synthesizable without duplicating the Dart binding
/// emitter's full type-mapping surface:
///
/// 1. A visible, non-opaque DTO (`has_serde`, struct, all fields plain primitives/`String`,
///    no optional/cfg-gated fields) is literal-constructed twice with identical field values
///    and compared for equality — it fails to compile if the generated constructor drops or
///    renames a field, and fails at runtime if the generated (freezed) value-equality stops
///    being field-based, not just on a missing symbol.
/// 2. Otherwise, any other visible type or enum is referenced bare (`{module}.Name`), forcing
///    the analyzer to resolve it — weaker than the round trip (construction/field shape isn't
///    checked) but still a real, falsifiable fact about the generated output.
/// 3. Only when the API surface is genuinely empty (e.g. scaffolding before any Rust code
///    exists) does this fall back to the harmless `1 + 1 == 2` placeholder that merely forces
///    the package import to resolve — there is nothing else to assert against yet, and once
///    real items exist this file is never regenerated over. ~keep
fn scaffold_dart_test(
    api: &ApiSurface,
    config: &ResolvedCrateConfig,
    module_name: &str,
    package_import_path: &str,
) -> String {
    let exclude_types = dart_binding_exclusions(config);

    let round_trip_candidate = api
        .types
        .iter()
        .filter(|t| dart_type_is_visible(t, &exclude_types))
        .filter(|t| !t.is_opaque && t.has_serde && !t.has_stripped_cfg_fields)
        .find_map(|t| simple_dart_fields(t).map(|fields| (t, fields)));
    if let Some((ty, fields)) = round_trip_candidate {
        return dart_equality_round_trip_test(module_name, package_import_path, &ty.name, &fields);
    }

    let visible_type_name = api
        .types
        .iter()
        .filter(|t| dart_type_is_visible(t, &exclude_types))
        .map(|t| t.name.clone())
        .next();
    let visible_enum_name = || {
        api.enums
            .iter()
            .filter(|e| !e.binding_excluded && !exclude_types.contains(&e.name))
            .map(|e| e.name.clone())
            .next()
    };
    if let Some(name) = visible_type_name.or_else(visible_enum_name) {
        return dart_type_reference_test(module_name, package_import_path, &name);
    }

    dart_placeholder_test(module_name, package_import_path)
}

/// Repair a pre-existing `test/{module}_test.dart` that is still the vacuous
/// `expect(1 + 1, equals(2))` placeholder this scaffold used to emit, now that
/// [`scaffold_dart_test`] can generate a real assertion against the actual API surface.
///
/// Mirrors `migrate_build_zig_test_target`'s strategy (`src/scaffold/languages/zig.rs`) in
/// spirit and for the same reason: `test/*_test.dart` is `generated_header: false`
/// (create-only) on a markable `.dart` extension, so a fresh clone can never have this
/// content fix reach it through the normal write path at all, no matter what flag is
/// passed.
///
/// Detection is a *vacuity signature*, not a byte-for-byte template match, because the
/// placeholder's exact bytes have already drifted across the repos this exists to fix: the
/// current generator (`dart_placeholder_test`) wraps the assertion in a three-line rationale
/// comment, while the oldest shape actually found on disk (consumer A's
/// `packages/dart/test/{module}_test.dart`) has neither that comment nor a
/// `package:` import at all — just `import 'package:test/test.dart';` and the bare
/// `test('placeholder', ...) { expect(1 + 1, equals(2)); }`. A byte-match constant validated
/// only against the current generator's own output, as an earlier revision of this function
/// did, matches none of the historical shapes it exists to repair. So instead this fires
/// only when the file's *sole* assertion is the tautology: it contains
/// `expect(1 + 1, equals(2))`, contains `test('placeholder'`, and contains **exactly one**
/// `expect(` and **exactly one** `test(` in the whole file — i.e. there is nothing else in
/// it to lose. Any hand-written suite (more assertions, more tests, a renamed test) fails
/// that count and is left completely untouched, verified against all three real consumer
/// trees (consumer A: 1/1, fires; consumer B: 3 `expect(`/1 `test(`, hand-written,
/// does not fire; consumer C: 17 `expect(`/18 `test(`, hand-written, does not
/// fire). Idempotent: the freshly generated replacement itself never matches this signature
/// once real API surface exists, and even when the surface is still empty (replacement is
/// itself the placeholder), the byte-equality check below makes the second pass a no-op. ~keep
pub(crate) fn migrate_dart_placeholder_test(
    base_dir: &Path,
    relative_path: &Path,
    replacement: &str,
) -> anyhow::Result<bool> {
    let path = crate::cli::pipeline::generate::write::contained_output_path(base_dir, relative_path)?;
    let Ok(existing) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    if !is_vacuous_dart_placeholder(&existing) {
        return Ok(false);
    }
    if existing == replacement {
        return Ok(false);
    }

    let parent = path.parent().context("dart test path has no parent directory")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("failed to create temporary file in {}", parent.display()))?;
    std::io::Write::write_all(&mut temporary, replacement.as_bytes())
        .with_context(|| format!("failed to write temporary file for {}", path.display()))?;
    temporary
        .persist(&path)
        .map_err(|error| error.error)
        .with_context(|| format!("failed to replace {}", path.display()))?;
    // Fires only after the replace above already succeeded: a completed self-heal, not an
    // outstanding problem. ~keep
    tracing::info!(
        path = %path.display(),
        "repaired pre-existing test/*_test.dart: replaced the vacuous 1 + 1 == 2 placeholder \
         with a real assertion against the generated API"
    );
    Ok(true)
}

/// The vacuity signature behind [`migrate_dart_placeholder_test`]: true when `content`'s
/// only assertion is the `1 + 1 == 2` tautology, regardless of which placeholder-template
/// revision emitted it (see that function's doc for why a byte-match template comparison
/// does not survive template drift across the real repos this targets).
fn is_vacuous_dart_placeholder(content: &str) -> bool {
    content.contains("expect(1 + 1, equals(2))")
        && content.contains("test('placeholder'")
        && content.matches("expect(").count() == 1
        && content.matches("test(").count() == 1
}

/// The exact `.pubignore` body [`scaffold_dart`] emitted before the fix that stopped excluding
/// native FFI libraries from the published pub.dev tarball.
const STALE_PUBIGNORE: &str = "android/\nios/\nblobs/\nlib/src/native/\nrust/\nexample/\ntest/\n*.so\n*.dylib\n*.dll\n";

const STALE_DART_SDK_LINES: [&str; 2] = ["  sdk: '>=3.11.0 <4.0.0'", "  sdk: \">=3.11.0 <4.0.0\""];
const STALE_FREEZED_SDK_COMMENT: &str = r#"  # Required by flutter_rust_bridge_codegen 2.x for sealed classes. Pinned to a
  # stable release: flutter_rust_bridge_codegen 2.12.0 rejects a prerelease
  # (4.0.0-dev.3 gets "InvalidDep: Please update version of freezed... >=1.0.0"
  # from its own version gate, which excludes prereleases from a plain
  # `>=1.0.0` bound) even though pub itself resolves it happily. Stable 4.0.0
  # needs Dart SDK >=3.13.0, ahead of this package's ">=3.11.0 <4.0.0"
  # constraint, so stay on the 3.x line until the SDK floor moves.
"#;
const CURRENT_FREEZED_COMMENT: &str = "  # Required by flutter_rust_bridge_codegen 2.x for sealed classes.\n";

/// Raise the SDK constraint in an Alef-seeded, create-once Dart manifest to the current
/// central floor.
///
/// `pubspec.yaml` is intentionally create-once because consumers may add package metadata
/// and dependencies. That also means a package scaffolded with the former Dart 3.11 floor
/// never receives the Dart 3.13 floor required by Freezed 4. This repair changes only the
/// exact historical SDK line and requires the distinctive Alef download executable and
/// dependency set before it will touch a marker-less manifest. The same pass retracts the
/// exact historical comment that said Freezed 4 could not be used until this floor moved. ~keep
pub(crate) fn migrate_dart_pubspec_sdk_floor(base_dir: &Path, relative_path: &Path) -> anyhow::Result<bool> {
    let path = crate::cli::pipeline::generate::write::contained_output_path(base_dir, relative_path)?;
    let Ok(existing) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    if !existing.contains("executables:\n  download_libs:")
        || !existing.contains("  crypto:")
        || !existing.contains("  freezed:")
    {
        return Ok(false);
    }

    let mut migrated = existing.clone();
    if let Some(stale_sdk_line) = STALE_DART_SDK_LINES.iter().find(|line| existing.contains(**line)) {
        let quote = if stale_sdk_line.contains('"') { '"' } else { '\'' };
        let current_sdk_line = format!(
            "  sdk: {quote}{}{quote}",
            crate::core::template_versions::toolchain::DART_SDK_CONSTRAINT
        );
        migrated = migrated.replacen(stale_sdk_line, &current_sdk_line, 1);
    }
    migrated = migrated.replacen(STALE_FREEZED_SDK_COMMENT, CURRENT_FREEZED_COMMENT, 1);
    if migrated == existing {
        return Ok(false);
    }

    let parent = path.parent().context("pubspec.yaml path has no parent directory")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("failed to create temporary file in {}", parent.display()))?;
    std::io::Write::write_all(&mut temporary, migrated.as_bytes())
        .with_context(|| format!("failed to write temporary file for {}", path.display()))?;
    temporary
        .persist(&path)
        .map_err(|error| error.error)
        .with_context(|| format!("failed to replace {}", path.display()))?;
    tracing::info!(
        path = %path.display(),
        sdk = crate::core::template_versions::toolchain::DART_SDK_CONSTRAINT,
        "raised pre-existing Alef Dart pubspec to the current SDK floor"
    );
    Ok(true)
}

/// Repair a pre-existing `packages/dart/.pubignore` that still excludes `lib/src/native/` and
/// `*.so`/`*.dylib`/`*.dll` — the exact defect fixed in [`scaffold_dart`]'s `pubignore` literal.
///
/// `.pubignore` is `generated_header: false` (create-only), so a repo scaffolded before that fix
/// keeps excluding its own native FFI libraries from the published pub.dev tarball forever:
/// `.pubignore` fully replaces git-based file listing, so those entries silently strip the
/// CI-staged natives from every release, leaving consumers unable to load the FFI library at
/// all — not a degraded build, a completely broken one. Unlike the placeholder-test migrators,
/// `.pubignore` carries no per-project variables at all (no crate name, no module name — every
/// scaffolded Dart package gets the identical literal), so an exact byte match against the one
/// known-bad constant is both sufficient and maximally conservative: any consumer edit at all —
/// adding an entry, reordering lines, even trailing-whitespace drift — fails the match and is
/// left completely untouched, exactly like `migrate_swift_placeholder_test`'s "hand-written
/// suite must survive byte for byte" guarantee. ~keep
pub(crate) fn migrate_dart_pubignore(base_dir: &Path, relative_path: &Path, replacement: &str) -> anyhow::Result<bool> {
    let path = crate::cli::pipeline::generate::write::contained_output_path(base_dir, relative_path)?;
    let Ok(existing) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    if existing != STALE_PUBIGNORE {
        return Ok(false);
    }
    if existing == replacement {
        return Ok(false);
    }

    let parent = path.parent().context(".pubignore path has no parent directory")?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)
        .with_context(|| format!("failed to create temporary file in {}", parent.display()))?;
    std::io::Write::write_all(&mut temporary, replacement.as_bytes())
        .with_context(|| format!("failed to write temporary file for {}", path.display()))?;
    temporary
        .persist(&path)
        .map_err(|error| error.error)
        .with_context(|| format!("failed to replace {}", path.display()))?;
    // Fires only after the replace above already succeeded: a completed self-heal, not an
    // outstanding problem. ~keep
    tracing::info!(
        path = %path.display(),
        "repaired pre-existing packages/dart/.pubignore: stopped excluding native FFI \
         libraries (lib/src/native/, *.so/*.dylib/*.dll) from the published package"
    );
    Ok(true)
}

/// Names excluded from Dart binding generation, mirroring `[crates.dart] exclude_types` plus
/// `[crates.ffi] exclude_types` that the real Dart binding emitter honors. Kept in sync
/// deliberately rather than shared, since this seed-picker only needs *a* safe, visible name,
/// not the emitter's exhaustive filtered set. Unlike the Swift seed's equivalent, there is no
/// `[crates.dart] exclude_fields` knob to fold in — Dart has no per-field exclusion config.
fn dart_binding_exclusions(config: &ResolvedCrateConfig) -> HashSet<String> {
    let mut exclude_types: HashSet<String> = config
        .dart
        .as_ref()
        .map(|c| c.exclude_types.iter().cloned().collect())
        .unwrap_or_default();
    if let Some(ffi) = &config.ffi {
        exclude_types.extend(ffi.exclude_types.iter().cloned());
    }
    exclude_types
}

/// A visible (non-trait, non-`binding_excluded`, not config-excluded) candidate type for the
/// scaffold seed to reference.
fn dart_type_is_visible(ty: &TypeDef, exclude_types: &HashSet<String>) -> bool {
    !ty.is_trait && !ty.binding_excluded && !exclude_types.contains(&ty.name)
}

/// A field simple enough to synthesize a literal Dart value for: a primitive or `String`,
/// never optional, never `#[cfg(...)]`-gated (whether it exists depends on active features,
/// which this scaffold-time seed cannot know).
struct SimpleDartField {
    label: String,
    literal: String,
}

/// Compute a literal-constructible field list for `ty`, or `None` when any visible field
/// falls outside the safely synthesizable subset (optional, cfg-gated, or a type other than
/// a primitive/`String` — `Named`/`Vec`/`Map`/etc. would need recursive construction this
/// seed does not attempt). Bails on the *whole type* rather than partially constructing it,
/// since the real generated constructor requires every non-optional named parameter.
fn simple_dart_fields(ty: &TypeDef) -> Option<Vec<SimpleDartField>> {
    let mut fields = Vec::new();
    for field in binding_fields(&ty.fields) {
        if field.optional || field.cfg.is_some() {
            return None;
        }
        let literal = match &field.ty {
            TypeRef::Primitive(primitive) => dart_primitive_literal(primitive),
            TypeRef::String => "'alef-scaffold'".to_string(),
            _ => return None,
        };
        fields.push(SimpleDartField {
            label: dart_safe_ident(&field.name.to_lower_camel_case()),
            literal,
        });
    }
    if fields.is_empty() { None } else { Some(fields) }
}

/// A literal Dart value for a primitive type. `bool` gets a non-default `true` and floats a
/// non-integral `1.5` so a constructor that silently drops or zeroes a field is still caught
/// by the equality check.
fn dart_primitive_literal(primitive: &PrimitiveType) -> String {
    match primitive {
        PrimitiveType::Bool => "true".to_string(),
        PrimitiveType::F32 | PrimitiveType::F64 => "1.5".to_string(),
        _ => "1".to_string(),
    }
}

/// The strongest safe check: literal-construct a visible DTO twice with identical field
/// values and assert the two instances are equal, so a generated constructor that drops or
/// renames a field, or a value-equality (`==`) implementation that stops being field-based,
/// fails `dart test` immediately instead of shipping green with a suite that asserts nothing.
fn dart_equality_round_trip_test(
    module_name: &str,
    package_import_path: &str,
    type_name: &str,
    fields: &[SimpleDartField],
) -> String {
    let init_args = fields
        .iter()
        .map(|f| format!("{}: {}", f.label, f.literal))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        r#"import 'package:test/test.dart';
import 'package:{package_import_path}' as {module_name};

void main() {{
  test('{type_name} equality holds for identical field values', () {{
    // Literal-constructs the generated `{type_name}` DTO twice with identical field
    // values and compares them for equality, so a constructor that drops/renames a
    // field, or generated equality that stops being field-based, fails `dart test`
    // immediately instead of shipping green with a suite that asserts nothing about
    // the generated API. Create-only scaffold seed. ~keep
    final a = {module_name}.{type_name}({init_args});
    final b = {module_name}.{type_name}({init_args});
    expect(a, equals(b));
  }});
}}
"#,
        package_import_path = package_import_path,
        module_name = module_name,
        type_name = type_name,
        init_args = init_args,
    )
}

/// `name` isn't a literal-constructible DTO this seed can safely construct generically, so
/// this checks the generated type or enum exists and is referenceable at compile time
/// instead.
fn dart_type_reference_test(module_name: &str, package_import_path: &str, name: &str) -> String {
    format!(
        r#"import 'package:test/test.dart';
import 'package:{package_import_path}' as {module_name};

void main() {{
  test('{module_name} exposes `{name}`', () {{
    // `{name}` isn't a literal-constructible DTO this seed can safely construct
    // generically, so this checks the generated type exists and is referenceable at
    // compile time instead. Create-only scaffold seed. ~keep
    expect({module_name}.{name}, isNotNull);
  }});
}}
"#,
        package_import_path = package_import_path,
        module_name = module_name,
        name = name,
    )
}

/// No generated API surface exists yet for this crate, so there is nothing to assert against
/// beyond the package import resolving. Once real types exist, alef never regenerates over
/// this file — it is a create-only scaffold seed.
fn dart_placeholder_test(module_name: &str, package_import_path: &str) -> String {
    format!(
        r#"import 'package:test/test.dart';
// ignore: unused_import
import 'package:{package_import_path}' as {module_name};

void main() {{
  test('placeholder', () {{
    // No generated API surface exists yet for this crate, so there is nothing to assert
    // against beyond the module resolving. Once real types exist, alef never regenerates
    // over this file -- it is a create-only scaffold seed. ~keep
    expect(1 + 1, equals(2));
  }});
}}
"#,
        package_import_path = package_import_path,
        module_name = module_name,
    )
}

#[cfg(test)]
mod tests;
