//! `go mod tidy` in registry mode.

use std::path::Path;

use super::tests::{e2e_config_for, one_file_in};
use super::*;

fn go_suite(root: &Path, go_mod: &str, source: &str) -> (E2eConfig, Vec<GeneratedFile>) {
    let out = root.join("e2e-out");
    std::fs::create_dir_all(out.join("go")).expect("create go dir");
    std::fs::write(out.join("go/go.mod"), go_mod).expect("write go.mod");
    std::fs::write(out.join("go/smoke_test.go"), source).expect("write source");
    let mut config = e2e_config_for(&out);
    config.registry.output = config.output.clone();
    config.dep_mode = DependencyMode::Registry;
    (config, one_file_in(&out, "go", "smoke_test.go"))
}

/// A pinned version that resolves is tidied in registry mode too (alef#1421).
#[test]
fn registry_mode_tidies_a_go_module_that_resolves() {
    if which::which("go").is_err() {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let (config, files) = go_suite(
        dir.path(),
        "module example.com/e2e\n\ngo 1.22\n\nrequire (\n)\n",
        "package e2e_test\n",
    );

    let deferred = run_formatters(&files, &config, false).expect("formatting succeeds");

    assert!(deferred.is_empty(), "{deferred:?}");
    let go_mod = std::fs::read_to_string(dir.path().join("e2e-out/go/go.mod")).expect("read go.mod");
    assert!(!go_mod.contains("require"), "tidy drops the empty block: {go_mod}");
}

/// Runs the registry-mode tidy against a stand-in `go` whose `env` answers `goproxy` and whose
/// `mod tidy` fails with `stderr`, returning the outcome and the `GOPROXY` the tidy ran with.
#[cfg(unix)]
fn tidy_with_fake_go(goproxy: &str, stderr: &str, strict: bool) -> (anyhow::Result<Vec<DeferredFormatting>>, String) {
    let dir = tempfile::tempdir().expect("tempdir");
    let script = dir.path().join("go.sh");
    std::fs::write(
        &script,
        format!(
            "if [ \"$1\" = env ]; then echo '{goproxy}'; exit 0; fi\n\
             printf '%s' \"$GOPROXY\" > seen\necho '{stderr}' >&2\nexit 1\n"
        ),
    )
    .expect("write fake go");
    let go = || {
        let mut command = std::process::Command::new("sh");
        command.arg(&script).env("GOPROXY", goproxy);
        command
    };
    let mut deferred = Vec::new();
    let outcome = run_published_go_mod_tidy(&go, dir.path(), "go", strict, &mut deferred).map(|()| deferred);
    let seen = std::fs::read_to_string(dir.path().join("seen")).expect("the tidy ran");
    (outcome, seen)
}

#[cfg(unix)]
const DEFAULT_PROXY: &str = "https://proxy.golang.org,direct";

/// A version that does not exist yet waits for its publish, `--strict` included.
#[cfg(unix)]
#[test]
fn registry_tidy_defers_an_unpublished_version() {
    for stderr in [
        "reading example.com/sample/go.mod at revision v9.9.9: unknown revision v9.9.9",
        "reading https://proxy.golang.org/example.com/sample/@v/v9.9.9.info: 404 Not Found",
        "reading https://proxy.example.com/example.com/lookup/@v/v9.9.9.info: 404 Not Found",
    ] {
        for strict in [false, true] {
            let (outcome, _) = tidy_with_fake_go(DEFAULT_PROXY, stderr, strict);
            let deferred = outcome.expect("an unpublished pin is not fatal");
            assert_eq!(deferred.len(), 1, "{deferred:?}");
            assert_eq!(deferred[0].reason, UNPUBLISHED_VERSION_REASON);
        }
    }
}

#[cfg(unix)]
#[test]
fn registry_tidy_fails_on_a_checksum_mismatch() {
    for stderr in [
        "verifying example.com/sample@v1.0.0: checksum mismatch",
        "SECURITY ERROR",
    ] {
        let (outcome, _) = tidy_with_fake_go(DEFAULT_PROXY, stderr, false);
        let error = outcome.expect_err("a checksum failure is never deferred");
        assert!(format!("{error:#}").contains(stderr), "{error:#}");
    }
}

/// The checksum database is only asked about a module `go` has already downloaded, so its lookup
/// failing says nothing about whether the version is published.
#[cfg(unix)]
#[test]
fn registry_tidy_does_not_read_a_checksum_lookup_failure_as_unpublished() {
    let databases = [
        "https://sum.golang.org",
        "https://sum.golang.google.cn",
        "https://sumdb.example.com/private",
    ];
    for (database, status) in databases
        .iter()
        .flat_map(|database| ["404 Not Found", "410 Gone"].map(|status| (database, status)))
    {
        let stderr = format!(
            "verifying module: example.com/sample@v1.0.0: reading \
             {database}/lookup/example.com/sample@v1.0.0: {status}: unknown revision v1.0.0"
        );

        let (outcome, _) = tidy_with_fake_go(DEFAULT_PROXY, &stderr, false);
        let deferred = outcome.expect("not fatal without --strict");
        assert_eq!(deferred.len(), 1, "{deferred:?}");
        assert!(deferred[0].reason.contains(&stderr), "{deferred:?}");

        let (outcome, _) = tidy_with_fake_go(DEFAULT_PROXY, &stderr, true);
        outcome.expect_err("--strict makes it fatal");
    }
}

#[cfg(unix)]
#[test]
fn registry_tidy_reports_any_other_failure_as_itself() {
    let stderr = "dial tcp: lookup example.invalid: no such host";

    let (outcome, _) = tidy_with_fake_go(DEFAULT_PROXY, stderr, false);
    let deferred = outcome.expect("not fatal without --strict");
    assert_eq!(deferred.len(), 1, "{deferred:?}");
    assert!(deferred[0].reason.contains(stderr), "{deferred:?}");

    let (outcome, _) = tidy_with_fake_go(DEFAULT_PROXY, stderr, true);
    let error = outcome.expect_err("--strict makes it fatal");
    assert!(format!("{error:#}").contains(stderr), "{error:#}");
}

#[cfg(unix)]
#[test]
fn registry_tidy_bypasses_only_the_default_proxy() {
    for (configured, used) in [
        (DEFAULT_PROXY, "direct"),
        ("", "direct"),
        ("off", "off"),
        ("https://proxy.example.com", "https://proxy.example.com"),
    ] {
        let (_, seen) = tidy_with_fake_go(configured, "unknown revision", false);
        assert_eq!(seen, used, "configured {configured:?}");
    }
}
