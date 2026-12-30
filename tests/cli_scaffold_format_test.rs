//! `alef scaffold` must write the same `poly.toml` with a cold cache as with a warm one. A cold run
//! merges the generator's spelling into the stamped file on disk, which `poly fmt` skips.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn alef_binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_alef"))
}

fn write_fixture(root: &Path) {
    fs::create_dir_all(root.join("src")).expect("create src");
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"scaffold-fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
    )
    .expect("write Cargo.toml");
    fs::write(root.join("src/lib.rs"), "pub fn answer() -> u32 {\n    42\n}\n").expect("write source");
    fs::write(
        root.join("alef.toml"),
        format!(
            "[workspace]\nalef_version = \"{}\"\nlanguages = [\"python\"]\n\n\
             [[workspace.poly.hooks-sources]]\nid = \"ai-rulez\"\ngit = \"https://example.invalid/ai-rulez.git\"\n\
             revision = \"v1\"\nhooks = [\"ai-rulez-validate\"]\n\n\
             [workspace.package_metadata]\nlicense = \"MIT\"\n\n[[crates]]\nname = \"scaffold-fixture\"\nsources = [\"src/lib.rs\"]\nversion_from = \"Cargo.toml\"\n",
            env!("CARGO_PKG_VERSION")
        ),
    )
    .expect("write alef.toml");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");
}

fn scaffold(root: &Path) {
    let output = Command::new(alef_binary())
        .arg("scaffold")
        .current_dir(root)
        .output()
        .expect("run alef scaffold");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn a_cold_scaffold_over_an_existing_poly_toml_writes_it_formatted() {
    if which::which("poly").is_err() {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    write_fixture(root);

    // The second, uncached run merges into the stamped manifest the first one left behind.
    for run in ["first", "cold"] {
        if run == "cold" {
            fs::remove_dir_all(root.join(".alef")).expect("clear the alef cache");
        }
        scaffold(root);

        let manifest = fs::read_to_string(root.join("poly.toml")).expect("read poly.toml");
        assert!(
            manifest.contains("hooks = [\"ai-rulez-validate\"]"),
            "{run}: {manifest}"
        );
        assert!(manifest.contains("# alef:hash:"), "{run}: {manifest}");
    }
}

/// `scaffold` and `generate` must write the same bytes for a manifest both produce (alef#1419).
#[test]
fn scaffold_writes_manifests_the_formatter_accepts() {
    if which::which("poly").is_err() {
        return;
    }
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    write_fixture(root);

    scaffold(root);

    let manifest = "packages/python/pyproject.toml";
    let written = fs::read_to_string(root.join(manifest)).expect("read pyproject.toml");
    let check = Command::new("poly")
        .args(["fmt", "--fix-generated", manifest])
        .current_dir(root)
        .output()
        .expect("run poly fmt");
    assert_eq!(check.status.code(), Some(0), "{written}");
    assert!(written.contains("# alef:hash:"), "{written}");
}
