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

#[test]
fn a_changed_licence_or_new_notice_misses_the_scaffold_cache() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    write(
        root,
        "Cargo.toml",
        "[package]\nname = \"demo\"\nversion = \"1.0.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n",
    );
    write(root, "src/lib.rs", "pub fn hello() {}\n");
    write(
        root,
        "alef.toml",
        "[workspace]\nlanguages = [\"python\"]\n\n[[crates]]\nname = \"demo\"\nsources = [\"src/lib.rs\"]\n\n\
         [crates.package_metadata]\ndescription = \"Demo\"\nrepository = \"https://example.com/demo\"\n\
         authors = [\"A <a@example.com>\"]\n",
    );
    write(root, "LICENSE", "old terms\n");
    scaffold(root);

    write(root, "LICENSE", "new terms\n");
    write(root, "NOTICE", "notice\n");
    scaffold(root);

    let read = |path: &str| fs::read_to_string(root.join(path)).expect(path);
    assert_eq!(read("packages/python/LICENSE"), "new terms\n");
    assert_eq!(read("packages/python/NOTICE"), "notice\n");
}
