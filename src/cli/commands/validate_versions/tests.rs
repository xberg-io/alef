use super::*;
use std::fs;
use tempfile::TempDir;

fn make_workspace(canonical: &str) -> TempDir {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();

    fs::write(
        root.join("Cargo.toml"),
        format!("[workspace.package]\nversion = \"{canonical}\"\n\n[workspace]\nresolver = \"2\"\n"),
    )
    .unwrap();

    fs::create_dir_all(root.join("packages/python")).unwrap();
    fs::write(
        root.join("packages/python/pyproject.toml"),
        format!("[project]\nname = \"mylib\"\nversion = \"{canonical}\"\n"),
    )
    .unwrap();

    fs::create_dir_all(root.join("crates/mylib-node")).unwrap();
    fs::write(
        root.join("crates/mylib-node/package.json"),
        format!("{{\"name\":\"mylib\",\"version\":\"{canonical}\"}}\n"),
    )
    .unwrap();

    tmp
}

fn minimal_config(root: &Path) -> ResolvedCrateConfig {
    let root_str = root.display().to_string().replace('\\', "/");
    let content = format!(
        r#"
[workspace]
languages = ["python", "node"]
[[crates]]
name = "mylib"
sources = ["src/lib.rs"]
version_from = "{root_str}/Cargo.toml"
"#,
    );
    let cfg: crate::core::config::NewAlefConfig = toml::from_str(&content).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn found(version: &str) -> ReadOutcome {
    ReadOutcome::Found(version.to_string())
}

#[test]
fn read_pyproject_version_ok() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("pyproject.toml");
    fs::write(&path, "[project]\nversion = \"1.2.3\"\n").unwrap();
    assert_eq!(read_pyproject_version(&path), found("1.2.3"));
}

#[test]
fn read_package_json_version_ok() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("package.json");
    fs::write(&path, r#"{"name":"foo","version":"2.0.0"}"#).unwrap();
    assert_eq!(read_package_json_version(&path), found("2.0.0"));
}

#[test]
fn read_ruby_version_ok() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("version.rb");
    fs::write(&path, "  VERSION = \"1.0.0-rc.1\"\n").unwrap();
    assert_eq!(read_ruby_version(&path), found("1.0.0-rc.1"));
}

#[test]
fn read_mix_exs_version_ok() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("mix.exs");
    fs::write(&path, "  @version \"3.0.0\"\n").unwrap();
    assert_eq!(read_mix_exs_version(&path), found("3.0.0"));
}

#[test]
fn read_pom_xml_version_ok() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("pom.xml");
    fs::write(&path, "<project><version>1.5.0</version></project>").unwrap();
    assert_eq!(read_pom_xml_version(&path), found("1.5.0"));
}

#[test]
fn read_description_version_ok() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("DESCRIPTION");
    fs::write(&path, "Package: mylib\nVersion: 0.9.1\nTitle: My Lib\n").unwrap();
    assert_eq!(read_description_version(&path), found("0.9.1"));
}

#[test]
fn read_package_json_version_distinguishes_broken_from_versionless() {
    let tmp = TempDir::new().unwrap();
    let broken = tmp.path().join("broken.json");
    fs::write(&broken, r#"{"name":"foo","version":"#).unwrap();
    assert!(
        matches!(read_package_json_version(&broken), ReadOutcome::Unreadable(_)),
        "truncated JSON must report a failed read, not an absent field"
    );

    let versionless = tmp.path().join("versionless.json");
    fs::write(&versionless, r#"{"name":"foo","private":true}"#).unwrap();
    assert_eq!(
        read_package_json_version(&versionless),
        ReadOutcome::NoVersionField,
        "a well-formed manifest with no version field is unmanaged, not broken"
    );
}

/// ~keep The load-bearing assertion is the last one: `checks.iter().any(|c| !c.matches)`
/// is verbatim the predicate `bin_cli::release_commands` uses to decide
/// `process::exit(1)` for `validate versions --exit-code`. Asserting only on the
/// printed message would still pass if the exit status never changed — which is
/// exactly the defect this test exists to pin.
#[test]
fn unparseable_manifest_fails_validation_rather_than_being_skipped() {
    let tmp = make_workspace("1.0.0");
    fs::write(
        tmp.path().join("crates/mylib-node/package.json"),
        "{\"name\":\"mylib\",\"version\":",
    )
    .unwrap();
    let config = minimal_config(tmp.path());
    let checks = run(&config, tmp.path(), false).unwrap();

    let broken = checks
        .iter()
        .find(|c| c.label == "crates/mylib-node/package.json")
        .expect("an existing but unparseable manifest must still produce a check");
    assert!(!broken.matches, "unparseable manifest must not count as matching");
    assert_eq!(broken.found, None, "no version can be reported for a failed read");
    assert!(
        checks.iter().any(|c| !c.matches),
        "the --exit-code verdict predicate must see the failure"
    );
}

#[test]
fn manifest_without_version_field_is_skipped_not_failed() {
    let tmp = make_workspace("1.0.0");
    fs::write(
        tmp.path().join("package.json"),
        "{\"name\":\"root\",\"private\":true}\n",
    )
    .unwrap();
    let config = minimal_config(tmp.path());
    let checks = run(&config, tmp.path(), false).unwrap();
    assert!(
        checks.iter().all(|c| c.label != "package.json"),
        "a versionless manifest is unmanaged (sync-versions skips it too), so it must not be checked"
    );
    assert!(
        checks.iter().all(|c| c.matches),
        "no failing check expected: {:?}",
        checks.iter().filter(|c| !c.matches).collect::<Vec<_>>()
    );
}

#[test]
fn zero_checks_is_an_error_not_a_vacuous_pass() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"1.0.0\"\n\n[workspace]\nresolver = \"2\"\n",
    )
    .unwrap();
    let config = minimal_config(root);
    let error = run(&config, root, false)
        .expect_err("examining zero manifests must fail; it used to print 'All 0 manifests consistent'");
    assert!(
        error.to_string().contains("0 manifests"),
        "error should name the empty examination: {error}"
    );
}

#[test]
fn read_cargo_version_workspace() {
    let tmp = TempDir::new().unwrap();
    let cargo_toml = tmp.path().join("Cargo.toml");
    fs::write(&cargo_toml, "[workspace.package]\nversion = \"5.0.0\"\n").unwrap();
    assert_eq!(read_cargo_version(&cargo_toml), Some("5.0.0".to_string()));
}

#[test]
fn all_consistent_reports_ok() {
    let tmp = make_workspace("1.0.0");
    let config = minimal_config(tmp.path());
    let checks = run(&config, tmp.path(), false).unwrap();
    let mismatches: Vec<_> = checks.iter().filter(|c| !c.matches).collect();
    let py = checks.iter().find(|c| c.label.contains("pyproject")).unwrap();
    assert!(py.matches, "pyproject.toml should match: {:?}", py);
    let node = checks
        .iter()
        .find(|c| c.label.contains("package.json") && c.label.contains("node"))
        .unwrap();
    assert!(node.matches, "package.json should match: {:?}", node);
    let _ = mismatches;
}

#[test]
fn mismatch_detected() {
    let tmp = make_workspace("1.0.0");
    std::fs::write(
        tmp.path().join("packages/python/pyproject.toml"),
        "[project]\nversion = \"9.9.9\"\n",
    )
    .unwrap();
    let config = minimal_config(tmp.path());
    let checks = run(&config, tmp.path(), false).unwrap();
    let py = checks.iter().find(|c| c.label.contains("pyproject")).unwrap();
    assert!(!py.matches, "pyproject.toml should mismatch");
    assert_eq!(py.found.as_deref(), Some("9.9.9"));
}

/// Build a config whose Python output path is an explicit `[crates.output]`
/// directory — used to exercise the source-template layout where the
/// publish-adjacent pyproject lives under `crates/{lib}-py/src/`.
fn config_with_python_output(root: &Path, python_output: &str) -> ResolvedCrateConfig {
    let root_str = root.display().to_string().replace('\\', "/");
    let content = format!(
        r#"
[workspace]
languages = ["python"]
[[crates]]
name = "mylib"
sources = ["src/lib.rs"]
version_from = "{root_str}/Cargo.toml"
[crates.output]
python = "{python_output}"
"#,
    );
    let cfg: crate::core::config::NewAlefConfig = toml::from_str(&content).unwrap();
    cfg.resolve().unwrap().remove(0)
}

#[test]
fn join_manifest_strips_trailing_separator() {
    assert_eq!(
        join_manifest("crates/mylib-py/src/", "pyproject.toml"),
        "crates/mylib-py/src/pyproject.toml"
    );
    assert_eq!(
        join_manifest("crates/mylib-py/src", "pyproject.toml"),
        "crates/mylib-py/src/pyproject.toml"
    );
    assert_eq!(join_manifest("", "pyproject.toml"), "pyproject.toml");
}

#[test]
fn pep440_canonical_and_normalized_prerelease_compare_equal() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.15.6-rc.2\"\n\n[workspace]\nresolver = \"2\"\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("packages/python")).unwrap();
    fs::write(
        root.join("packages/python/pyproject.toml"),
        "[project]\nname = \"mylib\"\nversion = \"0.15.6rc2\"\n",
    )
    .unwrap();

    let config = minimal_config(root);
    let checks = run(&config, root, false).unwrap();
    let py = checks.iter().find(|c| c.label.contains("pyproject")).unwrap();
    assert!(py.matches, "normalized rc form should match canonical: {py:?}");
    assert_eq!(py.found.as_deref(), Some("0.15.6rc2"));
}

#[test]
fn pep440_manifest_in_canonical_prerelease_form_also_matches() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.15.6-rc.2\"\n\n[workspace]\nresolver = \"2\"\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("packages/python")).unwrap();
    fs::write(
        root.join("packages/python/pyproject.toml"),
        "[project]\nname = \"mylib\"\nversion = \"0.15.6-rc.2\"\n",
    )
    .unwrap();

    let config = minimal_config(root);
    let checks = run(&config, root, false).unwrap();
    let py = checks.iter().find(|c| c.label.contains("pyproject")).unwrap();
    assert!(py.matches, "canonical rc form in manifest should match: {py:?}");
}

#[test]
fn source_template_pyproject_with_trailing_slash_output_has_no_doubled_slash() {
    let tmp = TempDir::new().unwrap();
    let root = tmp.path();
    fs::write(
        root.join("Cargo.toml"),
        "[workspace.package]\nversion = \"0.15.6-rc.2\"\n\n[workspace]\nresolver = \"2\"\n",
    )
    .unwrap();
    fs::create_dir_all(root.join("crates/mylib-py/src")).unwrap();
    fs::write(
        root.join("crates/mylib-py/src/pyproject.toml"),
        "[project]\nname = \"mylib\"\nversion = \"0.15.6rc2\"\n",
    )
    .unwrap();

    let config = config_with_python_output(root, "crates/mylib-py/src/");
    let checks = run(&config, root, false).unwrap();
    let py = checks.iter().find(|c| c.label.contains("pyproject")).unwrap();
    assert_eq!(
        py.label, "crates/mylib-py/src/pyproject.toml",
        "label must not contain a doubled slash"
    );
    assert!(
        !py.label.contains("//"),
        "label must not contain a doubled slash: {}",
        py.label
    );
    assert!(py.matches, "source-template pyproject should match: {py:?}");
}
fn check(label: &str, found: Option<&str>, matches: bool, blocked_on_publish: Option<&str>) -> VersionCheck {
    VersionCheck {
        label: label.to_string(),
        found: found.map(str::to_string),
        matches,
        blocked_on_publish: blocked_on_publish.map(str::to_string),
    }
}

/// The crates.io leg of a release used to be blocked by a check that could only pass after
/// that same release: a test app's lockfile pins the crate at the version being published and
/// resolves it from the registry, so cargo cannot refresh it until the version is live.
#[test]
fn a_check_blocked_on_publish_does_not_fail_the_gate() {
    let checks = vec![
        check("packages/ruby/Cargo.toml", Some("3.11.2"), true, None),
        check(
            "test_apps/rust/Cargo.lock#app",
            Some("3.6.18"),
            false,
            Some("sample-crate-rs@3.11.2"),
        ),
    ];
    assert!(
        checks_pass(&checks),
        "a lockfile entry unresolvable until the pending release is published must not fail the gate"
    );
}

/// The other half: blocking must not become a blanket amnesty. A genuine mismatch the author
/// can fix right now still fails, even when a blocked check sits beside it.
#[test]
fn a_real_mismatch_still_fails_even_alongside_a_blocked_check() {
    let checks = vec![
        check(
            "test_apps/rust/Cargo.lock#app",
            Some("3.6.18"),
            false,
            Some("sample-crate-rs@3.11.2"),
        ),
        check("packages/ruby/Cargo.toml", Some("3.11.1"), false, None),
    ];
    assert!(
        !checks_pass(&checks),
        "an actionable mismatch must still fail the gate regardless of any blocked check"
    );
}

/// A run that examined nothing verified nothing.
#[test]
fn an_empty_check_set_is_not_a_pass() {
    assert!(!checks_pass(&[]), "zero checks is a failure, not a vacuous pass");
}

/// The three failure modes have to be distinguishable in the report body, because they call
/// for three different actions: fix the manifest, fix the file that cannot be read, or ship
/// the release the lockfile is waiting on.
#[test]
fn status_label_separates_drift_from_a_publish_blocker() {
    assert_eq!(status_label(&check("a", Some("1.0.0"), true, None)), "ok");
    assert_eq!(status_label(&check("a", Some("0.9.0"), false, None)), "MISMATCH");
    assert_eq!(
        status_label(&check("a", Some("0.9.0"), false, Some("sample@1.0.0"))),
        "UNPUBLISHED"
    );
    assert_eq!(status_label(&check("a", None, false, None)), "UNREADABLE");
}

#[test]
fn failure_line_names_the_release_a_blocked_row_is_waiting_on() {
    let blocked = failure_line(&check(
        "test_apps/rust/Cargo.lock#app",
        Some("1.14.3"),
        false,
        Some("sample@1.15.1"),
    ));
    assert!(
        blocked.contains("unresolvable until sample@1.15.1 is published"),
        "a blocked row must say what it waits on: {blocked}"
    );
    let drift = failure_line(&check("packages/python/pyproject.toml", Some("1.14.3"), false, None));
    assert!(
        !drift.contains("unresolvable"),
        "plain drift must not claim to be blocked: {drift}"
    );
    assert!(drift.contains("FAIL"), "plain drift keeps the FAIL prefix: {drift}");
}
