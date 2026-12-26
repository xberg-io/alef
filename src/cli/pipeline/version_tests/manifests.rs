use super::*;

const GRADLE_BUILD_SAMPLE: &str = r#"import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
  `java-library`
  kotlin("jvm") version "2.3.21"
  `maven-publish`
  id("org.jlleitschuh.gradle.ktlint") version "12.1.0"
}

group = "dev.example"
version = "0.15.6-rc.2"

repositories {
  mavenCentral()
}

dependencies {
  api("net.java.dev.jna:jna:5.14.0")
}

ktlint {
  version.set("1.0.1")
}
"#;

#[test]
fn replace_gradle_project_version_bumps_only_project_version() {
    let out = replace_gradle_project_version(GRADLE_BUILD_SAMPLE, "0.15.6-rc.3").expect("project version bumped");
    assert!(
        out.contains("version = \"0.15.6-rc.3\""),
        "project version must be bumped:\n{out}"
    );
    assert!(
        out.contains(r#"kotlin("jvm") version "2.3.21""#),
        "kotlin plugin version must not change:\n{out}"
    );
    assert!(
        out.contains(r#"id("org.jlleitschuh.gradle.ktlint") version "12.1.0""#),
        "ktlint plugin version must not change:\n{out}"
    );
    assert!(
        out.contains(r#"version.set("1.0.1")"#),
        "ktlint extension version must not change:\n{out}"
    );
    assert!(
        out.contains(r#"api("net.java.dev.jna:jna:5.14.0")"#),
        "jna coordinate must not change:\n{out}"
    );
    assert!(!out.contains("0.15.6-rc.2"), "old version must be gone:\n{out}");
}

#[test]
fn replace_gradle_project_version_is_idempotent() {
    let first = replace_gradle_project_version(GRADLE_BUILD_SAMPLE, "0.15.6-rc.3").unwrap();
    assert!(
        replace_gradle_project_version(&first, "0.15.6-rc.3").is_none(),
        "second call with same version must return None"
    );
}

#[test]
fn replace_gradle_project_version_no_project_version_returns_none() {
    let content = "plugins {\n  kotlin(\"jvm\") version \"2.3.21\"\n}\n";
    assert!(replace_gradle_project_version(content, "1.0.0").is_none());
}

use super::elixir_locks::NIF_CARGO_LOCK_SAMPLE;

#[test]
fn sync_docs_version_badges_updates_api_files_only() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path();
    std::fs::write(
        dir.join("api-rust.md"),
        "## Rust API Reference <span class=\"version-badge\">v0.15.6-rc.2</span>\n\nbody\n",
    )
    .expect("write api-rust.md");
    std::fs::write(
        dir.join("api-python.md"),
        "## Python API Reference <span class=\"version-badge\">v0.15.6-rc.2</span>\n",
    )
    .expect("write api-python.md");
    std::fs::write(
        dir.join("configuration.md"),
        "## Configuration <span class=\"version-badge\">v0.15.6-rc.2</span>\n",
    )
    .expect("write configuration.md");

    let updated = sync_docs_version_badges(dir, "0.15.6-rc.3", &crate::cli::git::IgnoreFilter::for_root(dir));
    assert_eq!(
        updated.len(),
        2,
        "only the two api-*.md files must be updated: {updated:?}"
    );

    let rust = std::fs::read_to_string(dir.join("api-rust.md")).unwrap();
    assert!(
        rust.contains("<span class=\"version-badge\">v0.15.6-rc.3</span>"),
        "rust badge must be bumped:\n{rust}"
    );
    let config = std::fs::read_to_string(dir.join("configuration.md")).unwrap();
    assert!(
        config.contains("v0.15.6-rc.2"),
        "non-api doc must not be touched:\n{config}"
    );
}

#[test]
fn sync_docs_version_badges_is_idempotent() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let dir = tmp.path();
    std::fs::write(
        dir.join("api-go.md"),
        "## Go API Reference <span class=\"version-badge\">v1.0.0</span>\n",
    )
    .expect("write api-go.md");
    let writable = crate::cli::git::IgnoreFilter::for_root(dir);
    let _ = sync_docs_version_badges(dir, "1.0.0", &writable);
    let second = sync_docs_version_badges(dir, "1.0.0", &writable);
    assert!(second.is_empty(), "second call with same version must be a no-op");
}

/// End-to-end: a `sync_versions` bump must update the Kotlin package gradle
/// project version, the NIF crate's committed Cargo.lock path entries, and
/// the docs API-reference version badges — the three coverage gaps.
#[test]
fn sync_versions_bumps_kotlin_gradle_nif_lock_and_docs_badges() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.15.6-rc.3\"\n\n[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .expect("write Cargo.toml");

    std::fs::create_dir_all(root.join("packages/kotlin")).expect("mkdir packages/kotlin");
    std::fs::write(root.join("packages/kotlin/build.gradle.kts"), GRADLE_BUILD_SAMPLE).expect("write build.gradle.kts");

    crate::test_support::write_file(
        root,
        "crates/core/Cargo.toml",
        "[package]\nname = \"example_core\"\nversion = \"0.15.6-rc.3\"\n",
    );
    crate::test_support::write_file(
        root,
        "packages/elixir/native/example_nif/Cargo.toml",
        "[package]\nname = \"example_nif\"\nversion = \"0.15.6-rc.3\"\n",
    );
    std::fs::create_dir_all(root.join("packages/elixir/native/example_nif")).expect("mkdir native");
    std::fs::write(
        root.join("packages/elixir/native/example_nif/Cargo.lock"),
        NIF_CARGO_LOCK_SAMPLE,
    )
    .expect("write Cargo.lock");

    std::fs::create_dir_all(root.join("docs/reference")).expect("mkdir docs/reference");
    std::fs::write(
        root.join("docs/reference/api-elixir.md"),
        "## Elixir API Reference <span class=\"version-badge\">v0.15.6-rc.2</span>\n",
    )
    .expect("write api-elixir.md");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"kotlin\", \"elixir\"]\n[[crates]]\nname = \"example\"\nsources = []\nversion_from = \"{}\"\n",
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");

    let cfg: NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let mut resolved = cfg.resolve().expect("resolve config");
    let resolved_cfg = resolved.remove(0);

    std::env::set_current_dir(root).expect("set_current_dir");
    let sync_result = sync_versions(&resolved_cfg, &alef_toml_path, None, true, true, None);
    let _ = std::env::set_current_dir(&original_cwd);
    sync_result.expect("sync_versions ok");

    let gradle = std::fs::read_to_string(root.join("packages/kotlin/build.gradle.kts")).expect("read gradle");
    assert!(
        gradle.contains("version = \"0.15.6-rc.3\""),
        "kotlin gradle project version must be bumped:\n{gradle}"
    );
    assert!(
        gradle.contains(r#"kotlin("jvm") version "2.3.21""#),
        "kotlin plugin version must not change:\n{gradle}"
    );

    let lock = std::fs::read_to_string(root.join("packages/elixir/native/example_nif/Cargo.lock")).expect("read lock");
    assert_eq!(
        lock.matches("version = \"0.15.6-rc.3\"").count(),
        2,
        "both local NIF lock entries must be bumped:\n{lock}"
    );
    assert!(
        lock.contains("version = \"1.0.219\""),
        "registry dep in lock must not change:\n{lock}"
    );

    let badge = std::fs::read_to_string(root.join("docs/reference/api-elixir.md")).expect("read api-elixir.md");
    assert!(
        badge.contains("<span class=\"version-badge\">v0.15.6-rc.3</span>"),
        "docs version badge must be bumped:\n{badge}"
    );
}

/// The badge sync must follow `[docs] reference_output`, not the `docs/reference` default.
///
/// One consumer renders its reference pages into `docs-site/src/content/docs/reference`; because
/// the badge sweep hardcoded the default directory, every release bumped the package READMEs
/// to the new version while the published API-reference pages kept advertising the previous
/// one. ~keep
#[test]
fn sync_versions_bumps_docs_badges_in_configured_reference_output() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    let reference_output = "docs-site/src/content/docs/reference";

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"1.17.1\"\n\n[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .expect("write Cargo.toml");

    std::fs::create_dir_all(root.join(reference_output)).expect("mkdir reference output");
    std::fs::write(
        root.join(reference_output).join("api-c.md"),
        "## C API Reference <span class=\"version-badge\">v1.16.0</span>\n",
    )
    .expect("write api-c.md");
    std::fs::write(
        root.join(reference_output).join("api-python.md"),
        "## Python API Reference <span class=\"version-badge\">v1.16.0</span>\n",
    )
    .expect("write api-python.md");

    let version_from = root.join("Cargo.toml").display().to_string().replace('\\', "/");
    let alef_toml = format!(
        r#"
[workspace]
languages = ["python"]

[workspace.docs]
reference_output = "{reference_output}"

[[crates]]
name = "example"
sources = []
version_from = "{version_from}"
"#
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");

    let cfg: NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let mut resolved = cfg.resolve().expect("resolve config");
    let resolved_cfg = resolved.remove(0);

    std::env::set_current_dir(root).expect("set_current_dir");
    let sync_result = sync_versions(&resolved_cfg, &alef_toml_path, None, true, true, None);
    let _ = std::env::set_current_dir(&original_cwd);
    sync_result.expect("sync_versions ok");

    for page in ["api-c.md", "api-python.md"] {
        let badge = std::fs::read_to_string(root.join(reference_output).join(page)).expect("read reference page");
        assert!(
            badge.contains("<span class=\"version-badge\">v1.17.1</span>"),
            "{page} badge must match the resolved workspace version:\n{badge}"
        );
        assert!(
            !badge.contains("v1.16.0"),
            "{page} must not keep the previous version:\n{badge}"
        );
    }
}

#[test]
fn render_registry_version_python_pep440_rc_prerelease() {
    let result = render_registry_version("python", "0.3.0-rc.28", ">=0.1.0rc9");
    assert_eq!(result, Some(">=0.3.0rc28".to_string()));
}

#[test]
fn render_registry_version_python_pep440_release() {
    let result = render_registry_version("python", "1.0.0", ">=0.9.0");
    assert_eq!(result, Some(">=1.0.0".to_string()));
}

#[test]
fn render_registry_version_python_already_current_is_none() {
    let result = render_registry_version("python", "0.3.0-rc.28", ">=0.3.0rc28");
    assert_eq!(result, None);
}

#[test]
fn render_registry_version_node_semver_rc() {
    let result = render_registry_version("node", "0.3.0-rc.28", "^0.1.0-rc.9");
    assert_eq!(result, Some("^0.3.0-rc.28".to_string()));
}

#[test]
fn render_registry_version_elixir_hex_constraint() {
    let result = render_registry_version("elixir", "0.3.0-rc.28", "~> 0.1.0-rc.9");
    assert_eq!(result, Some("~> 0.3.0-rc.28".to_string()));
}

#[test]
fn render_registry_version_ruby_rubygems_prerelease() {
    let result = render_registry_version("ruby", "0.3.0-rc.28", ">= 0.1.0.pre.rc.9");
    assert_eq!(result, Some(">= 0.3.0.pre.rc.28".to_string()));
}

#[test]
fn render_registry_version_ruby_already_current_is_none() {
    let result = render_registry_version("ruby", "0.3.0-rc.28", ">= 0.3.0.pre.rc.28");
    assert_eq!(result, None);
}

#[test]
fn render_registry_version_go_module_version() {
    let result = render_registry_version("go", "0.3.0-rc.28", "v0.1.0-rc.9");
    assert_eq!(result, Some("v0.3.0-rc.28".to_string()));
}

#[test]
fn render_registry_version_rust_bare_semver() {
    let result = render_registry_version("rust", "0.3.0-rc.28", "0.1.0-rc.9");
    assert_eq!(result, Some("0.3.0-rc.28".to_string()));
}

#[test]
fn render_registry_version_php_composer_range() {
    let result = render_registry_version("php", "0.3.0-rc.28", ">=0.1.0-rc.9");
    assert_eq!(result, Some(">=0.3.0-rc.28".to_string()));
}

#[test]
fn sync_registry_package_versions_rewrites_all_language_entries() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    std::fs::write(
        &alef_toml_path,
        concat!(
            "[workspace]\nalef_version = \"0.19.0\"\nlanguages = []\n\n",
            "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
            "[crates.e2e.registry]\noutput = \"test_apps\"\n\n",
            "[crates.e2e.registry.packages.python]\n",
            "name = \"mylib\"\n",
            "version = \">=0.1.0rc9\"\n\n",
            "[crates.e2e.registry.packages.node]\n",
            "name = \"@myorg/mylib\"\n",
            "version = \"^0.1.0-rc.9\"\n\n",
            "[crates.e2e.registry.packages.elixir]\n",
            "name = \"mylib\"\n",
            "version = \"~> 0.1.0-rc.9\"\n\n",
            "[crates.e2e.registry.packages.ruby]\n",
            "name = \"mylib\"\n",
            "version = \">= 0.1.0.pre.rc.9\"\n",
        ),
    )
    .expect("write alef.toml");

    let changed = sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");
    assert!(changed, "must report at least one change");

    let updated = std::fs::read_to_string(&alef_toml_path).expect("read alef.toml");

    assert!(
        updated.contains("version = \">=0.3.0rc28\""),
        "python version must be PEP 440 formatted: {updated}"
    );
    assert!(
        updated.contains("version = \"^0.3.0-rc.28\""),
        "node version must preserve ^ prefix: {updated}"
    );
    assert!(
        updated.contains("version = \"~> 0.3.0-rc.28\""),
        "elixir version must preserve ~> prefix: {updated}"
    );
    assert!(
        updated.contains("version = \">= 0.3.0.pre.rc.28\""),
        "ruby version must be RubyGems formatted: {updated}"
    );
    assert!(updated.contains("name = \"mylib\""), "package names must be preserved");
    assert!(
        updated.contains("name = \"@myorg/mylib\""),
        "node name must be preserved"
    );
}

#[test]
fn sync_registry_package_versions_skips_entries_without_version_field() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    let original = concat!(
        "[workspace]\nlanguages = []\n\n",
        "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
        "[crates.e2e.registry.packages.go]\n",
        "module = \"github.com/myorg/mylib\"\n",
    );
    std::fs::write(&alef_toml_path, original).expect("write");

    let changed = sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");
    assert!(!changed, "no version field → no change");

    let content = std::fs::read_to_string(&alef_toml_path).expect("read");
    assert!(!content.contains("version"), "version must not be inserted: {content}");
}

#[test]
fn sync_registry_package_versions_is_idempotent() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    std::fs::write(
        &alef_toml_path,
        concat!(
            "[workspace]\nlanguages = []\n\n",
            "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
            "[crates.e2e.registry.packages.python]\n",
            "version = \">=0.3.0rc28\"\n",
        ),
    )
    .expect("write");

    let changed = sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");
    assert!(!changed, "already-current version must be a no-op");
}

#[test]
fn sync_registry_package_versions_preserves_toml_comments_and_order() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    let original = concat!(
        "# Top-level comment\n",
        "[workspace]\nlanguages = []\n\n",
        "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
        "# Registry section comment\n",
        "[crates.e2e.registry.packages.python]\n",
        "name = \"mylib\"\n",
        "version = \">=0.1.0rc9\"\n",
    );
    std::fs::write(&alef_toml_path, original).expect("write");

    sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");

    let updated = std::fs::read_to_string(&alef_toml_path).expect("read");
    assert!(
        updated.contains("# Top-level comment"),
        "top-level comment must be preserved: {updated}"
    );
    assert!(
        updated.contains("# Registry section comment"),
        "registry section comment must be preserved: {updated}"
    );
    let name_pos = updated.find("name = ").expect("name field present");
    let ver_pos = updated.find("version = ").expect("version field present");
    assert!(name_pos < ver_pos, "name must appear before version in output");
}

/// `sync_registry_package_versions` must update all language entries with
/// both a plain prefix-less version and a prefixed constraint in a single call,
/// covering a production alef.toml shape with mixed version constraints.
#[test]
fn sync_registry_package_versions_handles_go_and_bare_semver_langs() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    std::fs::write(
        &alef_toml_path,
        concat!(
            "[workspace]\nlanguages = []\n\n",
            "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
            "[crates.e2e.registry.packages.go]\n",
            "module = \"github.com/myorg/mylib\"\n",
            "version = \"v0.1.0-rc.9\"\n\n",
            "[crates.e2e.registry.packages.rust]\n",
            "name = \"mylib\"\n",
            "version = \"0.1.0-rc.9\"\n\n",
            "[crates.e2e.registry.packages.php]\n",
            "name = \"myorg/mylib\"\n",
            "version = \">=0.1.0-rc.9\"\n",
        ),
    )
    .expect("write alef.toml");

    let changed = sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");
    assert!(changed, "must report at least one change");

    let updated = std::fs::read_to_string(&alef_toml_path).expect("read alef.toml");
    assert!(
        updated.contains("version = \"v0.3.0-rc.28\""),
        "go version must have v prefix: {updated}"
    );
    assert!(
        updated.contains("version = \"0.3.0-rc.28\""),
        "rust bare semver must be updated: {updated}"
    );
    assert!(
        updated.contains("version = \">=0.3.0-rc.28\""),
        "php composer constraint must be updated: {updated}"
    );
}

/// Regression test for #373: `[crates.e2e.packages.<lang>].version` (the base package
/// reference, distinct from the registry-mode override) had no native sync at all, so a
/// consumer's only recourse was a `sync.text_replacements` rule that `catch_all_rewrite_is_permitted`
/// refuses without an alef provenance marker on `alef.toml`.
#[test]
fn sync_registry_package_versions_also_rewrites_base_e2e_packages_block() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    std::fs::write(
        &alef_toml_path,
        concat!(
            "[workspace]\nlanguages = []\n\n",
            "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
            "[crates.e2e.packages.go]\n",
            "module = \"github.com/myorg/mylib\"\n",
            "version = \"v0.1.0-rc.9\"\n",
        ),
    )
    .expect("write alef.toml");

    let changed = sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");
    assert!(changed, "must report at least one change");

    let updated = std::fs::read_to_string(&alef_toml_path).expect("read alef.toml");
    assert!(
        updated.contains("version = \"v0.3.0-rc.28\""),
        "base e2e.packages.go version must be updated, v prefix preserved: {updated}"
    );
}

/// The base `[e2e.packages.<lang>]` block and the registry-mode
/// `[e2e.registry.packages.<lang>]` override must both be rewritten in the same call, and an
/// absent block on either side must be left alone (no field inserted).
#[test]
fn sync_registry_package_versions_updates_base_and_registry_blocks_independently() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    std::fs::write(
        &alef_toml_path,
        concat!(
            "[workspace]\nlanguages = []\n\n",
            "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
            "[crates.e2e.packages.python]\n",
            "name = \"mylib\"\n",
            "version = \">=0.1.0rc9\"\n\n",
            "[crates.e2e.registry.packages.python]\n",
            "name = \"mylib\"\n",
            "version = \">=0.1.0rc9\"\n\n",
            "[crates.e2e.packages.go]\n",
            "module = \"github.com/myorg/mylib\"\n",
        ),
    )
    .expect("write alef.toml");

    let changed = sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");
    assert!(changed, "must report at least one change");

    let updated = std::fs::read_to_string(&alef_toml_path).expect("read alef.toml");
    let base_pos = updated
        .find("[crates.e2e.packages.python]")
        .expect("base block present");
    let registry_pos = updated
        .find("[crates.e2e.registry.packages.python]")
        .expect("registry block present");
    let base_section = &updated[base_pos..registry_pos];
    let registry_section = &updated[registry_pos..];
    assert!(
        base_section.contains("version = \">=0.3.0rc28\""),
        "base e2e.packages.python version must be updated: {updated}"
    );
    assert!(
        registry_section.contains("version = \">=0.3.0rc28\""),
        "registry e2e.registry.packages.python version must still be updated: {updated}"
    );
    assert!(
        !updated.contains("module = \"github.com/myorg/mylib\"\nversion"),
        "an e2e.packages block without a version field must not gain one: {updated}"
    );
}

/// `sync_registry_package_versions` must preserve comments and key order for the base
/// `[e2e.packages.<lang>]` block the same way it already does for the registry block.
#[test]
fn sync_registry_package_versions_preserves_comments_in_base_e2e_packages_block() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let alef_toml_path = tmp.path().join("alef.toml");
    let original = concat!(
        "# Top-level comment\n",
        "[workspace]\nlanguages = []\n\n",
        "[[crates]]\nname = \"mylib\"\nsources = []\n\n",
        "# Base package comment\n",
        "[crates.e2e.packages.python]\n",
        "name = \"mylib\"\n",
        "version = \">=0.1.0rc9\"\n",
    );
    std::fs::write(&alef_toml_path, original).expect("write");

    sync_registry_package_versions(&alef_toml_path, "0.3.0-rc.28").expect("sync ok");

    let updated = std::fs::read_to_string(&alef_toml_path).expect("read");
    assert!(
        updated.contains("# Top-level comment"),
        "top-level comment must be preserved: {updated}"
    );
    assert!(
        updated.contains("# Base package comment"),
        "base package section comment must be preserved: {updated}"
    );
    let name_pos = updated.find("name = ").expect("name field present");
    let ver_pos = updated.find("version = ").expect("version field present");
    assert!(name_pos < ver_pos, "name must appear before version in output");
}

/// `sync_versions` must not stamp the release version onto a generated SDK
/// member whose `[package].publish` is `false` — those are local-only
/// compatibility shims kept only to satisfy a path dependency, and stamping
/// them adds unreviewable churn to every release diff. A member with
/// `publish = ["some-registry"]` is a real, restricted-registry publish and
/// must still be updated, same as a member with no `publish` field at all.
#[test]
fn sync_versions_skips_publish_false_workspace_member_but_updates_others() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        concat!(
            "[workspace.package]\nversion = \"1.0.0\"\n\n",
            "[workspace]\nresolver = \"2\"\n",
            "members = [\"crates/mylib\", \"crates/pub-default\", \"crates/pub-registry\", \"crates/priv-shim\"]\n",
        ),
    )
    .expect("write Cargo.toml");

    let core = root.join("crates/mylib");
    std::fs::create_dir_all(core.join("src")).expect("core source directory");
    std::fs::write(core.join("src/lib.rs"), "pub fn value() -> u32 { 1 }\n").expect("core source");
    std::fs::write(
        core.join("Cargo.toml"),
        "[package]\nname = \"mylib\"\nversion = \"1.0.0\"\nedition = \"2024\"\n",
    )
    .expect("selected core manifest");

    for (dir, manifest) in [
        (
            "crates/pub-default",
            "[package]\nname = \"pub-default\"\nversion = \"0.9.0\"\n",
        ),
        (
            "crates/pub-registry",
            "[package]\nname = \"pub-registry\"\nversion = \"0.9.0\"\npublish = [\"some-registry\"]\n",
        ),
        (
            "crates/priv-shim",
            "[package]\nname = \"priv-shim\"\nversion = \"0.9.0\"\npublish = false\n",
        ),
    ] {
        let dir_path = root.join(dir);
        std::fs::create_dir_all(dir_path.join("src")).expect("mkdir member source");
        std::fs::write(dir_path.join("src/lib.rs"), "").expect("SDK source");
        let manifest = format!(
            "# This file is auto-generated by alef. DO NOT EDIT.\n{manifest}\n[dependencies]\nmylib = {{ path = \"../mylib\", version = \">=0.9.0\" }}\n"
        );
        std::fs::write(dir_path.join("Cargo.toml"), manifest).expect("write member Cargo.toml");
    }

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"mylib\"\nsources = [\"crates/mylib/src/lib.rs\"]\nversion_from = \"{}\"\n",
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");

    let cfg: NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let mut resolved = cfg.resolve().expect("resolve config");
    let resolved_cfg = resolved.remove(0);

    std::env::set_current_dir(root).expect("set_current_dir");
    let sync_result = sync_versions(&resolved_cfg, &alef_toml_path, None, true, true, None);
    let _ = std::env::set_current_dir(&original_cwd);
    sync_result.expect("sync_versions ok");

    let pub_default =
        std::fs::read_to_string(root.join("crates/pub-default/Cargo.toml")).expect("read pub-default Cargo.toml");
    let default_document: toml::Value = toml::from_str(&pub_default).expect("default SDK TOML");
    assert_eq!(
        default_document["package"]["version"].as_str(),
        Some("1.0.0"),
        "default-publishable member (no publish field) must be bumped:\n{pub_default}"
    );

    let pub_registry =
        std::fs::read_to_string(root.join("crates/pub-registry/Cargo.toml")).expect("read pub-registry Cargo.toml");
    let registry_document: toml::Value = toml::from_str(&pub_registry).expect("registry SDK TOML");
    assert_eq!(
        registry_document["package"]["version"].as_str(),
        Some("1.0.0"),
        "publish = [\"registry\"] member must still be bumped:\n{pub_registry}"
    );
    assert!(
        pub_registry.contains(r#"publish = ["some-registry"]"#),
        "publish array itself must be preserved verbatim:\n{pub_registry}"
    );

    let priv_shim =
        std::fs::read_to_string(root.join("crates/priv-shim/Cargo.toml")).expect("read priv-shim Cargo.toml");
    assert!(
        priv_shim.contains("version = \"0.9.0\""),
        "publish = false member must be left at its original version:\n{priv_shim}"
    );
    let private_document: toml::Value = toml::from_str(&priv_shim).expect("private SDK TOML");
    assert_eq!(private_document["package"]["version"].as_str(), Some("0.9.0"));
    assert_eq!(
        private_document["dependencies"]["mylib"]["version"].as_str(),
        Some("1.0.0")
    );
}

#[test]
fn sync_versions_keeps_excluded_crate_version_independent() {
    use crate::core::config::NewAlefConfig;

    let _guard = CWD_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        concat!(
            "[workspace.package]\nversion = \"1.10.3\"\n\n",
            "[workspace]\nresolver = \"2\"\n",
            "members = [\"crates/*\"]\n",
            "exclude = [\"vendor/independent\", \"crates/fork\"]\n",
            "[workspace.dependencies]\n",
            "core_alias = { package = \"core-package\", path = \"crates/core\", version = \">=1.10.0\" }\n",
            "fork_alias = { package = \"core-package\", path = \"crates/fork\", version = \"7.0.0\" }\n",
        ),
    )
    .expect("write root Cargo.toml");

    for (dir, manifest) in [
        (
            "crates/core",
            "[package]\nname = \"core-package\"\nversion = \"1.10.2\"\nedition = \"2024\"\n",
        ),
        (
            "vendor/independent",
            "[package]\nname = \"independent-package\"\nversion = \"0.9.2\"\nedition = \"2024\"\n",
        ),
        (
            "crates/fork",
            "[package]\nname = \"core-package\"\nversion = \"7.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
        ),
    ] {
        let dir_path = root.join(dir);
        std::fs::create_dir_all(dir_path.join("src")).expect("mkdir crate source");
        std::fs::write(dir_path.join("src/lib.rs"), "pub fn value() -> u32 { 1 }\n").expect("crate source");
        std::fs::write(dir_path.join("Cargo.toml"), manifest).expect("write crate Cargo.toml");
    }

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"core-package\"\nsources = []\nversion_from = \"{}\"\n",
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");

    let config: NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let resolved = config.resolve().expect("resolve config").remove(0);

    let metadata = std::process::Command::new("cargo")
        .current_dir(root)
        .args(["metadata", "--offline", "--no-deps", "--format-version", "1"])
        .output()
        .expect("read Cargo membership");
    assert!(
        metadata.status.success(),
        "invalid Cargo fixture: {}",
        String::from_utf8_lossy(&metadata.stderr)
    );
    let metadata: serde_json::Value = serde_json::from_slice(&metadata.stdout).expect("Cargo metadata JSON");
    let members = metadata["workspace_members"].as_array().expect("workspace members");
    assert_eq!(members.len(), 1, "only the local core belongs to the Cargo workspace");
    let package = metadata["packages"]
        .as_array()
        .expect("packages")
        .iter()
        .find(|package| package["id"] == members[0])
        .expect("workspace package");
    assert_eq!(package["name"].as_str(), Some("core-package"));
    assert_eq!(package["version"].as_str(), Some("1.10.2"));
    let fork_before = std::fs::read(root.join("crates/fork/Cargo.toml")).expect("fork before");
    std::env::set_current_dir(root).expect("set cwd");
    let result = sync_versions(&resolved, &alef_toml_path, None, true, true, None);
    let _ = std::env::set_current_dir(original_cwd);
    result.expect("sync versions");

    let member = std::fs::read_to_string(root.join("crates/core/Cargo.toml")).expect("read member manifest");
    assert!(
        member.contains("version = \"1.10.3\""),
        "workspace member must track the workspace version:\n{member}"
    );

    let root_content = std::fs::read_to_string(root.join("Cargo.toml")).expect("root after");
    let root_document: toml::Value = toml::from_str(&root_content).expect("root TOML");
    assert_eq!(
        root_document["workspace"]["dependencies"]["core_alias"]["version"].as_str(),
        Some("1.10.3")
    );
    assert_eq!(
        root_document["workspace"]["dependencies"]["fork_alias"]["version"].as_str(),
        Some("7.0.0")
    );
    assert_eq!(
        std::fs::read(root.join("crates/fork/Cargo.toml")).expect("fork after"),
        fork_before
    );

    let excluded = std::fs::read_to_string(root.join("vendor/independent/Cargo.toml")).expect("read excluded manifest");
    assert!(
        excluded.contains("version = \"0.9.2\""),
        "excluded crate must retain its independent version:\n{excluded}"
    );
    assert!(
        !excluded.contains("1.10.3"),
        "excluded crate must not inherit the workspace release version:\n{excluded}"
    );
}

#[test]
fn sync_versions_bumps_publish_false_rust_registry_test_app_package() {
    use crate::core::config::NewAlefConfig;

    let _guard = CWD_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    let test_app_dir = root.join("verification_apps/rust");
    std::fs::create_dir_all(&test_app_dir).expect("mkdir rust test app");
    std::fs::write(
        root.join("Cargo.toml"),
        concat!(
            "[workspace]\nresolver = \"2\"\nmembers = []\nexclude = [\"verification_apps/rust\"]\n\n",
            "[workspace.package]\nversion = \"1.2.3-rc.4\"\n",
        ),
    )
    .expect("write root Cargo.toml");
    std::fs::write(
        test_app_dir.join("Cargo.toml"),
        concat!(
            "[workspace]\n\n",
            "[package]\nname = \"example-e2e-rust\"\nversion = \"1.2.2\"\nedition = \"2024\"\npublish = false\n\n",
            "[dependencies]\nexample = \"1.2.3-rc.4\"\n",
        ),
    )
    .expect("write rust test-app Cargo.toml");
    let alef_toml = format!(
        concat!(
            "[workspace]\nlanguages = [\"rust\"]\n\n",
            "[[crates]]\nname = \"example\"\nsources = []\nversion_from = \"{}\"\n\n",
            "[crates.e2e]\nfixtures = \"fixtures\"\nlanguages = [\"rust\"]\n\n",
            "[crates.e2e.call]\nmodule = \"example\"\nfunction = \"parse\"\n\n",
            "[crates.e2e.registry]\noutput = \"verification_apps\"\n\n",
            "[crates.e2e.registry.packages.rust]\nname = \"example\"\nversion = \"1.2.3-rc.4\"\n",
        ),
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");
    let config: NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let resolved = config.resolve().expect("resolve config").remove(0);

    std::env::set_current_dir(root).expect("set cwd");
    let result = sync_versions(&resolved, &alef_toml_path, None, true, true, None);
    let _ = std::env::set_current_dir(original_cwd);
    result.expect("sync versions");

    let manifest = std::fs::read_to_string(test_app_dir.join("Cargo.toml")).expect("read test-app manifest");
    assert!(
        manifest.contains("version = \"1.2.3-rc.4\""),
        "registry Rust test-app package version must track the consumer: {manifest}"
    );
    assert!(
        manifest.contains("publish = false"),
        "publish policy must be preserved: {manifest}"
    );
}

/// `[crates.scaffold] publish = false` makes every binding manifest `publish = false`; the
/// version stamp must still reach the ones alef owns, and no hand-written shim.
#[test]
fn sync_versions_stamps_unpublished_binding_crates() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    std::fs::write(
        root.join("Cargo.toml"),
        concat!(
            "[workspace.package]\nversion = \"1.0.0\"\n\n",
            "[workspace]\nresolver = \"2\"\nmembers = [\"crates/mylib\", \"crates/mylib-node\", \"crates/shim\"]\n",
        ),
    )
    .expect("write Cargo.toml");
    let dependency = "\n[dependencies]\nmylib = { path = \"../mylib\", version = \"0.9.0\" }\n";
    for (dir, manifest) in [
        (
            "crates/mylib",
            "[package]\nname = \"mylib\"\nversion = \"1.0.0\"\nedition = \"2024\"\n".to_string(),
        ),
        (
            "crates/mylib-node",
            format!(
                "# This file is auto-generated by alef. DO NOT EDIT.\n[package]\nname = \"mylib-node\"\nversion = \"0.9.0\"\npublish = false\n{dependency}"
            ),
        ),
        (
            "crates/shim",
            format!("[package]\nname = \"shim\"\nversion = \"0.9.0\"\npublish = false\n{dependency}"),
        ),
    ] {
        std::fs::create_dir_all(root.join(dir).join("src")).expect("source directory");
        std::fs::write(root.join(dir).join("src/lib.rs"), "").expect("source");
        std::fs::write(root.join(dir).join("Cargo.toml"), manifest).expect("manifest");
    }
    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"mylib\"\nsources = [\"crates/mylib/src/lib.rs\"]\nversion_from = \"{}\"\n[crates.scaffold]\npublish = false\n",
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");
    let parsed: crate::core::config::NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let config = parsed.resolve().expect("resolve config").remove(0);

    with_cwd(root, || {
        sync_versions(&config, &alef_toml_path, None, true, true, None).expect("sync_versions ok");
    });

    let version = |dir: &str| {
        let manifest = std::fs::read_to_string(root.join(dir).join("Cargo.toml")).expect("read manifest");
        let document: toml::Value = toml::from_str(&manifest).expect("manifest TOML");
        document["package"]["version"].as_str().expect("version").to_string()
    };
    assert_eq!(version("crates/mylib-node"), "1.0.0");
    assert_eq!(version("crates/shim"), "0.9.0");
}
