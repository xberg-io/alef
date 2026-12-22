use super::*;

#[test]
fn run_optional_succeeds_for_simple_command() {
    crate::cli::pipeline::helpers::run_optional("echo", &["test"]);
}

/// `sync_versions` must stamp the `--release-date` override into the
/// `date-released:` line of CITATION.cff verbatim, taking precedence over
/// any `[workspace.citation].date-released` configured in alef.toml.
///
/// Regression test for bug #327: release engineers had to hand-edit
/// alef.toml before every release. With the override, CI can pass
/// `--release-date $(date +%F)` and the stamped date wins.
#[test]
fn sync_versions_release_date_override_wins_over_configured_date() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"2.0.0\"\nlicense = \"MIT\"\n\n[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .expect("write Cargo.toml");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n\n[workspace.citation]\ntitle = \"Tiny\"\nabstract = \"x.\"\nrepository-code = \"https://example.com/tiny\"\ndate-released = \"2020-01-01\"\n[[workspace.citation.authors]]\nname = \"Acme, Inc.\"\n\n[[crates]]\nname = \"mylib\"\nsources = []\nversion_from = \"{}\"\n",
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");

    let cfg: NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let mut resolved = cfg.resolve().expect("resolve config");
    let resolved_cfg = resolved.remove(0);

    std::env::set_current_dir(root).expect("set_current_dir");
    let sync_result = sync_versions(&resolved_cfg, &alef_toml_path, None, true, true, Some("2099-12-31"));
    let _ = std::env::set_current_dir(&original_cwd);
    sync_result.expect("sync_versions ok");

    let citation = std::fs::read_to_string(root.join("CITATION.cff")).expect("CITATION.cff written");
    assert!(
        citation.contains("date-released: 2099-12-31\n"),
        "override date must win over configured date, got:\n{citation}"
    );
    assert!(
        !citation.contains("date-released: 2020-01-01"),
        "configured date must be suppressed by override, got:\n{citation}"
    );
}

/// When no `--release-date` flag is supplied, `sync_versions` must preserve
/// the pre-flag behaviour: configured `[workspace.citation].date-released`
/// wins, falling back to the system date when unset. This guards against
/// accidental regression of the override plumbing.
#[test]
fn sync_versions_without_release_date_override_preserves_configured_date() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"2.0.0\"\nlicense = \"MIT\"\n\n[workspace]\nresolver = \"2\"\nmembers = []\n",
    )
    .expect("write Cargo.toml");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n\n[workspace.citation]\ntitle = \"Tiny\"\nabstract = \"x.\"\nrepository-code = \"https://example.com/tiny\"\ndate-released = \"2020-01-01\"\n[[workspace.citation.authors]]\nname = \"Acme, Inc.\"\n\n[[crates]]\nname = \"mylib\"\nsources = []\nversion_from = \"{}\"\n",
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

    let citation = std::fs::read_to_string(root.join("CITATION.cff")).expect("CITATION.cff written");
    assert!(
        citation.contains("date-released: 2020-01-01\n"),
        "configured date must be preserved when no override is supplied, got:\n{citation}"
    );
}

/// `sync_versions` must update the `version =` pin inside a `[patch.crates-io]`
/// entry when the entry's key matches the configured crate name.
///
/// Regression test for a release where the workspace version moved forward but
/// the patch block stayed on an older prerelease, breaking binding CI.
#[test]
fn sync_versions_patches_crates_io_patch_block_version() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"3.6.3\"\n\n[workspace]\nresolver = \"2\"\nmembers = [\"crates/my-lib\"]\n\n[patch.crates-io]\nmy-lib-rs = { path = \"crates/my-lib\", version = \"3.6.0-rc.14\" }\n",
    )
    .expect("write Cargo.toml");

    let core = root.join("crates/my-lib");
    std::fs::create_dir_all(core.join("src")).expect("core source directory");
    std::fs::write(core.join("src/lib.rs"), "pub fn value() -> u32 { 1 }\n").expect("core source");
    std::fs::write(
        core.join("Cargo.toml"),
        "[package]\nname = \"my-lib-rs\"\nversion = \"3.6.3\"\nedition = \"2024\"\n",
    )
    .expect("selected core manifest");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"my-lib-rs\"\nsources = [\"crates/my-lib/src/lib.rs\"]\nversion_from = \"{}\"\n",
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

    let cargo_toml = std::fs::read_to_string(root.join("Cargo.toml")).expect("read Cargo.toml");
    assert!(
        cargo_toml.contains(r#"my-lib-rs = { path = "crates/my-lib", version = "3.6.3" }"#),
        "[patch.crates-io] version must be bumped to workspace version, got:\n{cargo_toml}"
    );
    assert!(
        !cargo_toml.contains("3.6.0-rc.14"),
        "stale patch version must be gone, got:\n{cargo_toml}"
    );
}

/// `sync_versions` must leave path-only `[patch.crates-io]` entries untouched —
/// entries without a `version =` key have no pin to drift.
#[test]
fn sync_versions_skips_path_only_crates_io_patch_entries() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();

    let cargo_toml_content = "[workspace.package]\nversion = \"2.0.0\"\n\n[workspace]\nresolver = \"2\"\nmembers = [\"crates/path-only\"]\n\n[patch.crates-io]\npath-only-lib = { path = \"crates/path-only\" }\n";
    std::fs::write(root.join("Cargo.toml"), cargo_toml_content).expect("write Cargo.toml");

    let core = root.join("crates/path-only");
    std::fs::create_dir_all(core.join("src")).expect("core source directory");
    std::fs::write(core.join("src/lib.rs"), "pub fn value() -> u32 { 1 }\n").expect("core source");
    std::fs::write(
        core.join("Cargo.toml"),
        "[package]\nname = \"path-only-lib\"\nversion = \"2.0.0\"\nedition = \"2024\"\n",
    )
    .expect("selected core manifest");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"path-only-lib\"\nsources = [\"crates/path-only/src/lib.rs\"]\nversion_from = \"{}\"\n",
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

    let cargo_toml = std::fs::read_to_string(root.join("Cargo.toml")).expect("read Cargo.toml");
    assert!(
        cargo_toml.contains(r#"path-only-lib = { path = "crates/path-only" }"#),
        "path-only patch entry must be untouched, got:\n{cargo_toml}"
    );
    assert!(
        !cargo_toml.contains(r#"version = "2.0.0""#)
            || cargo_toml
                .lines()
                .all(|l| !l.contains("path-only-lib") || !l.contains("version")),
        "no version key must be inserted into path-only entry, got:\n{cargo_toml}"
    );
}

#[test]
fn sync_versions_preserves_manifest_without_patch_block() {
    assert_version_sync_preserves_patch_manifest("");
}

#[test]
fn sync_versions_preserves_override_of_another_package() {
    assert_version_sync_preserves_patch_manifest(
        "\n[patch.crates-io]\nother-crate = { path = \"crates/other\", version = \"0.9.0\" }\n",
    );
}

#[test]
fn sync_versions_preserves_already_current_local_override() {
    assert_version_sync_preserves_patch_manifest(
        "\n[patch.crates-io]\nmy-lib = { path = \".\", version = \"1.0.0\" }\n",
    );
}

/// alef#890: a hand-written crate's pin on a *non-core* workspace member must move with the
/// bump when that member inherits `[workspace.package] version`. Only the core's name used to
/// enter the version family, so a `cli` crate's pin on its `proxy` sibling kept the old release.
#[test]
fn sync_versions_bumps_path_pins_on_inherited_workspace_members() {
    use crate::core::config::NewAlefConfig;
    let _guard = CWD_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let original_cwd = std::env::current_dir().expect("cwd");

    let tmp = tempfile::tempdir().expect("tempdir");
    let root = tmp.path();
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"1.0.0\"\n\n[workspace]\nresolver = \"2\"\nmembers = [\"crates/core\", \"crates/proxy\", \"crates/cli\"]\n",
    )
    .expect("write root Cargo.toml");
    for (name, version) in [
        ("core", "version = \"1.0.0\""),
        ("proxy", "version.workspace = true"),
        ("cli", "version = \"1.0.0\""),
    ] {
        std::fs::create_dir_all(root.join("crates").join(name)).expect("mkdir member");
        std::fs::write(
            root.join("crates").join(name).join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\n{version}\nedition = \"2021\"\n"),
        )
        .expect("write member manifest");
    }
    std::fs::write(
        root.join("crates/cli/Cargo.toml"),
        "[package]\nname = \"cli\"\nversion = \"1.0.0\"\nedition = \"2021\"\n\n\
         [dependencies]\ncore = { path = \"../core\", version = \"1.0.0\" }\n\
         proxy = { path = \"../proxy\", version = \"1.0.0\" }\n",
    )
    .expect("write cli manifest");

    let alef_toml = format!(
        "[workspace]\nlanguages = [\"node\"]\n[[crates]]\nname = \"core\"\nsources = []\nversion_from = \"{}\"\n",
        root.join("Cargo.toml").display().to_string().replace('\\', "/")
    );
    let alef_toml_path = root.join("alef.toml");
    std::fs::write(&alef_toml_path, &alef_toml).expect("write alef.toml");
    let cfg: NewAlefConfig = toml::from_str(&alef_toml).expect("parse alef.toml");
    let mut resolved = cfg.resolve().expect("resolve config");
    let resolved_cfg = resolved.remove(0);

    std::env::set_current_dir(root).expect("set_current_dir");
    let sync_result = sync_versions(&resolved_cfg, &alef_toml_path, Some("minor"), true, true, None);
    let cli = std::fs::read_to_string(root.join("crates/cli/Cargo.toml")).ok();
    let root_manifest = std::fs::read_to_string(root.join("Cargo.toml")).ok();
    let _ = std::env::set_current_dir(&original_cwd);
    sync_result.expect("sync_versions ok");

    let root_manifest = root_manifest.expect("read root manifest");
    assert!(
        root_manifest.contains("version = \"1.1.0\""),
        "workspace version must bump:\n{root_manifest}"
    );
    let cli = cli.expect("read cli manifest");
    assert!(
        cli.contains("core = { path = \"../core\", version = \"1.1.0\" }"),
        "the core pin must bump:\n{cli}"
    );
    assert!(
        cli.contains("proxy = { path = \"../proxy\", version = \"1.1.0\" }"),
        "the pin on an inherited workspace member must bump too:\n{cli}"
    );
}
