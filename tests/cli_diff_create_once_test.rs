//! `alef diff` previews a regeneration, which never rewrites a create-once file that exists.

use std::fs;
use std::path::Path;
use std::process::Command;

fn alef(root: &Path, command: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_alef"))
        .current_dir(root)
        .arg(command)
        .output()
        .expect("run alef");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn an_edited_create_once_file_is_not_reported_as_a_pending_change() {
    let project = tempfile::tempdir().expect("project directory");
    let root = project.path();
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
            "[workspace]\nalef_version = \"{}\"\nlanguages = [\"node\"]\n\n[workspace.package_metadata]\nlicense = \"MIT\"\n\n[[crates]]\nname = \"sample\"\n\
             sources = [\"src/lib.rs\"]\nversion_from = \"Cargo.toml\"\n",
            env!("CARGO_PKG_VERSION")
        ),
    )
    .expect("write alef.toml");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");
    alef(root, "scaffold");
    let seed = root.join("crates/sample-node/package.json");
    let edited = fs::read_to_string(&seed)
        .expect("scaffold writes the package manifest")
        .replacen('{', "{\n  \"author\": \"someone\",", 1);
    fs::write(&seed, edited).expect("edit the package manifest");

    let report = alef(root, "diff");

    assert!(!report.contains("crates/sample-node/package.json"), "{report}");
}
