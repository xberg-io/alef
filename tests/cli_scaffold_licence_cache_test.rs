//! `alef scaffold`'s stage cache must see the files its licence copies are made from.

use std::fs;
use std::path::Path;
use std::process::Command;

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("mkdir");
    fs::write(path, content).expect("write");
}

fn scaffold(root: &Path) {
    let output = Command::new(env!("CARGO_BIN_EXE_alef"))
        .args(["scaffold"])
        .current_dir(root)
        .output()
        .expect("run alef scaffold");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

fn project(root: &Path, languages: &str) {
    write(
        root,
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\n\n\
         [package]\nname = \"demo\"\nversion = \"1.0.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n",
    );
    write(root, "src/lib.rs", "pub fn hello() {}\n");
    write(
        root,
        "alef.toml",
        &format!(
            "[workspace]\nlanguages = [\"{languages}\"]\n\n\
             [[crates]]\nname = \"demo\"\nsources = [\"src/lib.rs\"]\n\n\
             [crates.package_metadata]\ndescription = \"Demo\"\nrepository = \"https://example.com/demo\"\n\
             authors = [\"A <a@example.com>\"]\n"
        ),
    );
}

#[test]
fn a_changed_licence_or_new_notice_misses_the_scaffold_cache() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    project(root, "python");
    write(root, "LICENSE", "old terms\n");
    scaffold(root);

    write(root, "LICENSE", "new terms\n");
    write(root, "NOTICE", "notice\n");
    scaffold(root);

    let read = |path: &str| fs::read_to_string(root.join(path)).expect(path);
    assert_eq!(read("packages/python/LICENSE"), "new terms\n");
    assert_eq!(read("packages/python/NOTICE"), "notice\n");
}

#[test]
fn a_new_workspace_member_misses_the_scaffold_cache() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    project(root, "python");
    write(root, "LICENSE", "terms\n");
    scaffold(root);

    write(
        root,
        "crates/demo-cli/Cargo.toml",
        "[package]\nname = \"demo-cli\"\nversion = \"1.0.0\"\n",
    );
    scaffold(root);

    let copy = fs::read_to_string(root.join("crates/demo-cli/LICENSE")).expect("member copy");
    assert_eq!(copy, "terms\n");
}

#[test]
fn a_packages_node_that_becomes_public_misses_the_scaffold_cache() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    project(root, "node");
    write(root, "LICENSE", "terms\n");
    write(
        root,
        "packages/node/package.json",
        "{\"name\": \"demo-web\", \"private\": true}\n",
    );
    scaffold(root);

    write(root, "packages/node/package.json", "{\"name\": \"demo-web\"}\n");
    scaffold(root);

    let copy = fs::read_to_string(root.join("packages/node/LICENSE")).expect("packages/node copy");
    assert_eq!(copy, "terms\n");
}
