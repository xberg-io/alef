//! `alef test --coverage` must leave only the reports its own run wrote. Asserted against the
//! real binary, because the order of removal and commands is what matters.

use std::fs;
use std::path::Path;
use std::process::Command;

const ALEF_TOML: &str = r#"
[workspace]
languages = ["python"]

[[crates]]
name = "lib"
sources = ["src/lib.rs"]

[crates.python]
module_name = "lib"
"#;

const REPORT: &str = "target/coverage/lib/python.lcov";

fn run_coverage(root: &Path, suite: &str) {
    fs::create_dir_all(root.join("src")).expect("create src");
    fs::write(root.join("src/lib.rs"), "pub fn run() {}\n").expect("source");
    fs::write(
        root.join("alef.toml"),
        format!("{ALEF_TOML}\n[crates.test.python]\n{suite}"),
    )
    .expect("config");
    let output = Command::new(env!("CARGO_BIN_EXE_alef"))
        .current_dir(root)
        .args(["test", "--e2e", "--coverage", "--lang", "python"])
        .output()
        .expect("run alef test");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn a_report_written_by_the_unit_coverage_command_survives_the_e2e_phase() {
    let dir = tempfile::tempdir().expect("temporary workspace");
    run_coverage(
        dir.path(),
        r#"precondition = "true"
coverage = "mkdir -p target/coverage/lib && echo TN: > target/coverage/lib/python.lcov"
e2e = "true"
"#,
    );
    assert!(dir.path().join(REPORT).exists(), "the run removed its own report");
}

#[test]
fn a_skipped_e2e_suite_does_not_keep_an_earlier_run_s_report() {
    let dir = tempfile::tempdir().expect("temporary workspace");
    fs::create_dir_all(dir.path().join("target/coverage/lib")).expect("coverage directory");
    fs::write(dir.path().join(REPORT), "TN:\n").expect("stale report");
    run_coverage(
        dir.path(),
        r#"precondition = "true"
command = "true"
e2e_precondition = "false"
e2e = "true"
"#,
    );
    assert!(!dir.path().join(REPORT).exists(), "a stale report survived");
}
