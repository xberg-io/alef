use super::*;

/// `sync_versions` must bump BOTH the consumer pyproject
/// (`packages/python/pyproject.toml`) and the source-template pyproject that
/// lives alongside the PyO3 crate (`crates/{lib}-py/src/pyproject.toml`,
/// selected via `[crates.output] python`) to the PEP 440 normalised
/// prerelease form. Regression test for the source-template version drift
/// that made `alef validate versions` fail on a tagged prerelease.
#[test]
fn sync_versions_bumps_both_python_pyprojects_to_pep440_prerelease() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.15.6-rc.2\"\n\n[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .expect("write Cargo.toml");

    std::fs::create_dir_all(root.join("packages/python")).expect("mkdir packages/python");
    std::fs::write(
        root.join("packages/python/pyproject.toml"),
        "[project]\nname = \"mylib\"\nversion = \"0.15.5\"\n",
    )
    .expect("write packages/python/pyproject.toml");

    std::fs::create_dir_all(root.join("crates/mylib-py/src")).expect("mkdir crates/mylib-py/src");
    std::fs::write(
        root.join("crates/mylib-py/src/pyproject.toml"),
        "[project]\nname = \"mylib\"\nversion = \"0.15.5\"\n",
    )
    .expect("write crates/mylib-py/src/pyproject.toml");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"python\"]\n[[crates]]\nname = \"mylib\"\nsources = []\nversion_from = \"{}\"\n[crates.output]\npython = \"crates/mylib-py/src/\"\n",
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

    let consumer =
        std::fs::read_to_string(root.join("packages/python/pyproject.toml")).expect("read consumer pyproject");
    assert!(
        consumer.contains(r#"version = "0.15.6rc2""#),
        "consumer pyproject must be PEP 440 normalised, got:\n{consumer}"
    );

    let source = std::fs::read_to_string(root.join("crates/mylib-py/src/pyproject.toml"))
        .expect("read source-template pyproject");
    assert!(
        source.contains(r#"version = "0.15.6rc2""#),
        "source-template pyproject must be PEP 440 normalised, got:\n{source}"
    );
    assert!(
        !source.contains("0.15.5") && !source.contains("0.15.6-rc.2"),
        "source-template must hold only the normalised version, got:\n{source}"
    );
}

/// patch_workspace_dep_versions updates aliased deps whose `package = "..."` field
/// names a workspace member, even when the dep key itself is an underscore alias.
///
/// Regression test for generated binding crates where
/// `sample_core = { version = "1.7.0", path = "...", package = "sample-core" }`
/// was skipped because the key `sample_core` was not in workspace_members
/// (which held `sample-core` with a hyphen). After the fix, `patch_dep_table`
/// also consults the `package = "..."` field.
#[test]
fn patch_workspace_dep_versions_updates_package_alias_dep() {
    use std::collections::HashSet;

    let dir = tempfile::tempdir().expect("tempdir");

    let cargo_toml = r#"[package]
name = "mylib-swift"
version = "1.7.0"

[dependencies]
mylib_core = { version = "1.7.0", path = "../../../crates/mylib", features = ["full"], package = "mylib-core" }
serde = "1"
"#;

    let path = dir.path().join("Cargo.toml");
    std::fs::write(&path, cargo_toml).expect("write");

    let members: HashSet<String> = std::iter::once("mylib-core".to_string()).collect();

    let changed = patch_workspace_dep_versions(path.to_str().unwrap(), "1.7.1", &members).expect("patch ok");
    assert!(changed, "aliased dep version must be updated");

    let result = std::fs::read_to_string(&path).expect("read");

    assert!(
        result.contains(r#"mylib_core = { version = "1.7.1""#),
        "aliased dep version must be bumped to 1.7.1:\n{result}"
    );
    assert!(
        result.contains(r#"package = "mylib-core""#),
        "package rename key must be preserved:\n{result}"
    );
    assert!(
        result.contains(r#"features = ["full"]"#),
        "features must be preserved:\n{result}"
    );
    assert!(
        result.contains(r#"serde = "1""#),
        "serde must not be touched:\n{result}"
    );
    assert!(
        result.contains("version = \"1.7.0\""),
        "[package] version must remain at 1.7.0:\n{result}"
    );
}

/// Regression test: an empty `[workspace]` section with a sibling top-level
/// `[package]` (no `[workspace.package]`) must NOT gain a spurious `package = {}`
/// line. `Item::get_mut("package")` on the workspace item auto-vivifies an empty
/// table; the fix descends via `as_table_like_mut()` + `TableLike::get_mut`, which
/// return `None` instead of inserting. Reproduces the e2e/rust and elixir NIF
/// manifest corruption seen during the rc.19 bump.
#[test]
fn write_version_to_cargo_toml_does_not_vivify_workspace_package() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("Cargo.toml");

    let cargo_toml = r#"[workspace]

[package]
name = "demo-e2e-rust"
version = "1.0.0-rc.18"
edition = "2021"
"#;
    std::fs::write(&path, cargo_toml).expect("write");

    write_version_to_cargo_toml(path.to_str().unwrap(), "1.0.0-rc.19").expect("write ok");

    let after = std::fs::read_to_string(&path).expect("read");
    assert!(
        after.contains(r#"version = "1.0.0-rc.19""#),
        "[package] version must be bumped:\n{after}"
    );
    assert!(
        !after.contains("package = {}"),
        "empty [workspace] must not gain a spurious `package = {{}}`:\n{after}"
    );
    assert!(
        after.contains("[workspace]\n\n[package]"),
        "[workspace] section must stay empty:\n{after}"
    );
}

/// `sync_versions` must bump the core-crate dependency pin in the Ruby native
/// (Magnus) crate manifest at `packages/ruby/ext/<gem>_rb/native/Cargo.toml`.
/// That crate is not a workspace member, so the workspace dep-pin pass never
/// touched it and the `<core> = { version = "..." }` pin drifted every release.
#[test]
fn sync_versions_bumps_ruby_native_core_dep_pin() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"1.0.0-rc.3\"\n\n[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .expect("write Cargo.toml");

    let native_dir = root.join("packages/ruby/ext/demolib_rb/native");
    std::fs::create_dir_all(&native_dir).expect("mkdir ruby native");
    std::fs::write(
        native_dir.join("Cargo.toml"),
        concat!(
            "[package]\n",
            "name = \"demolib-rb\"\n",
            "version = \"1.0.0-rc.2\"\n",
            "edition = \"2024\"\n",
            "\n",
            "[dependencies]\n",
            "magnus = \"0.7\"\n",
            "demolib = { version = \"1.0.0-rc.2\", path = \"../../../../../crates/demolib\", features = [\"full\"] }\n",
        ),
    )
    .expect("write ruby native Cargo.toml");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"ruby\"]\n[[crates]]\nname = \"demolib\"\nsources = []\nversion_from = \"{}\"\n",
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

    let out = std::fs::read_to_string(native_dir.join("Cargo.toml")).expect("read ruby native Cargo.toml");
    assert!(
        out.contains(r#"demolib = { version = "1.0.0-rc.3""#),
        "core dep pin must be bumped to the workspace version, got:\n{out}"
    );
    assert!(
        out.contains(r#"path = "../../../../../crates/demolib""#),
        "path field must be preserved, got:\n{out}"
    );
    assert!(
        out.contains(r#"features = ["full"]"#),
        "features must be preserved, got:\n{out}"
    );
    assert!(
        out.contains(r#"magnus = "0.7""#),
        "external magnus dep must not be touched, got:\n{out}"
    );
}

fn assert_version_sync_preserves_patch_manifest(patch: &str) {
    let _guard = CWD_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");
    let temporary = tempfile::tempdir().expect("tempdir");
    let root = temporary.path();
    std::fs::create_dir(root.join("src")).expect("source directory");
    std::fs::write(root.join("src/lib.rs"), "pub fn value() -> u32 { 1 }\n").expect("core source");
    let manifest = format!(
        "[package]\nname = \"my-lib\"\nversion = \"1.0.0\"\nedition = \"2024\"\n\n[workspace]\nmembers = []\n{patch}"
    );
    std::fs::write(root.join("Cargo.toml"), &manifest).expect("selected core manifest");
    let other = root.join("crates/other");
    std::fs::create_dir_all(other.join("src")).expect("other crate source directory");
    std::fs::write(other.join("src/lib.rs"), "pub fn other() {}\n").expect("other source");
    std::fs::write(
        other.join("Cargo.toml"),
        "[package]\nname = \"other-crate\"\nversion = \"0.9.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .expect("other standalone manifest");
    assert_ne!(
        other
            .join("Cargo.toml")
            .canonicalize()
            .expect("resolved other manifest"),
        root.join("Cargo.toml")
            .canonicalize()
            .expect("resolved selected manifest")
    );

    let config_text = format!(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"my-lib\"\nsources = [\"src/lib.rs\"]\nversion_from = \"{}\"\n",
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let config_path = root.join("alef.toml");
    std::fs::write(&config_path, &config_text).expect("config");
    let config: crate::core::config::NewAlefConfig = toml::from_str(&config_text).expect("parse config");
    let config = config.resolve().expect("resolve config").remove(0);
    std::env::set_current_dir(root).expect("fixture cwd");
    let result = sync_versions(&config, &config_path, None, true, true, None);
    std::env::set_current_dir(original_cwd).expect("restore cwd");
    result.expect("sync versions");
    assert_eq!(
        std::fs::read(root.join("Cargo.toml")).expect("manifest after"),
        manifest.as_bytes()
    );
}

#[path = "sync_versions/cases_1.rs"]
mod cases_1;

#[path = "sync_versions/cases_2.rs"]
mod cases_2;
