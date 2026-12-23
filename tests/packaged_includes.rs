//! Every file a packaged source pulls in with `include!` must ship in the published crate.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

fn normalize(path: &Path) -> String {
    let mut parts = PathBuf::new();
    for component in path.components() {
        match component {
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir => {}
            other => parts.push(other),
        }
    }
    parts.to_string_lossy().replace('\\', "/")
}

#[test]
fn packaged_sources_include_only_packaged_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let output = Command::new(env!("CARGO"))
        .args(["package", "--list", "--allow-dirty", "--offline", "--package", "alef"])
        .current_dir(root)
        .output()
        .expect("cargo package --list runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let packaged: BTreeSet<String> = String::from_utf8(output.stdout)
        .expect("utf-8 file list")
        .lines()
        .map(|line| line.replace('\\', "/"))
        .collect();

    let mut checked = 0usize;
    let mut missing = Vec::new();
    for source in packaged
        .iter()
        .filter(|path| path.starts_with("src/") && path.ends_with(".rs"))
    {
        let text = std::fs::read_to_string(root.join(source)).expect("packaged source is readable");
        for line in text.lines() {
            let Some(rest) = line.trim_start().strip_prefix("include!(\"") else {
                continue;
            };
            let Some(included) = rest.split('"').next() else {
                continue;
            };
            let parent = Path::new(source).parent().expect("source has a parent");
            let target = normalize(&parent.join(included));
            checked += 1;
            if !packaged.contains(&target) {
                missing.push(format!("{source} includes {target}"));
            }
        }
    }

    assert!(checked > 0, "no include! directives were examined");
    assert!(
        missing.is_empty(),
        "files missing from the package:\n{}",
        missing.join("\n")
    );
}
