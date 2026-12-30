//! A rerun after an interrupted `alef generate` finds every file already written, so only the
//! in-progress marker says the tree may never have been formatted.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn write_project(root: &Path) {
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"sample\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("write Cargo.toml");
    fs::write(
        root.join("src/lib.rs"),
        "pub fn echo(input: String) -> String { input }\n",
    )
    .expect("write source");
    fs::write(
        root.join("alef.toml"),
        format!(
            "[workspace]\nalef_version = \"{}\"\nlanguages = [\"ffi\", \"zig\"]\n\n[workspace.package_metadata]\nlicense = \"MIT\"\n\n[[crates]]\nname = \"sample\"\n\
             sources = [\"src/lib.rs\"]\nversion_from = \"Cargo.toml\"\n",
            env!("CARGO_PKG_VERSION")
        ),
    )
    .expect("write alef.toml");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");
}

fn write_tool(bin_dir: &Path, name: &str, script: &str) {
    let path = bin_dir.join(name);
    fs::write(&path, format!("#!/bin/sh\n{script}\n")).expect("write fake tool");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("make fake tool executable");
}

/// Run `alef generate` and report how many times it ran `zig fmt`.
fn zig_format_runs(root: &Path, args: &[&str]) -> usize {
    let bin_dir = root.join("tools");
    let log = root.join("zig.log");
    let _ = fs::remove_file(&log);
    let existing = std::env::var_os("PATH").unwrap_or_default();
    let path =
        std::env::join_paths(std::iter::once(bin_dir).chain(std::env::split_paths(&existing))).expect("construct PATH");
    let output = Command::new(env!("CARGO_BIN_EXE_alef"))
        .current_dir(root)
        .env("PATH", path)
        .arg("generate")
        .args(args)
        .output()
        .expect("run alef generate");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    fs::read_to_string(log).map_or(0, |log| log.lines().filter(|line| line.starts_with("fmt")).count())
}

#[test]
fn a_rerun_after_an_interrupted_run_or_with_clean_formats_every_language() {
    let project = tempfile::tempdir().expect("project directory");
    let root = project.path();
    write_project(root);
    fs::create_dir_all(root.join("tools")).expect("create tool directory");
    write_tool(&root.join("tools"), "poly", "exit 0");
    write_tool(
        &root.join("tools"),
        "zig",
        &format!("echo \"$@\" >> '{}'", root.join("zig.log").display()),
    );

    assert!(zig_format_runs(root, &[]) > 0, "the first run formats what it writes");
    assert_eq!(zig_format_runs(root, &[]), 0, "a settled tree is not reformatted");

    fs::write(root.join(".alef/sample/generation-in-progress"), "").expect("mark the run as interrupted");
    assert!(
        zig_format_runs(root, &[]) > 0,
        "the rerun after an interruption formats"
    );

    assert!(zig_format_runs(root, &["--clean"]) > 0, "--clean formats");
}
