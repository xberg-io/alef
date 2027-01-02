//! Manifests seeded once or only backfilled keep an Intel macOS entry until the owner deletes it.

use crate::core::config::extras::Language;
use crate::core::config::intel_macos::{INTEL_MACOS_TRIPLE, UNSUPPORTED};
use std::path::{Path, PathBuf};

#[cfg(test)]
#[path = "validate_intel_macos_tests.rs"]
mod tests;

pub(super) fn validate_intel_macos_leftovers(lang: Language, pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    match lang {
        Language::Node => node_leftovers(pkg_dir, pkg_path, issues),
        Language::Ruby => {
            for file in files_matching(pkg_path, |name| name == "Rakefile" || name.ends_with(".gemspec")) {
                mention(pkg_dir, pkg_path, &file, "x86_64-darwin", issues);
            }
        }
        Language::Csharp => {
            for file in files_matching(pkg_path, |name| name.ends_with(".csproj")) {
                mention(pkg_dir, pkg_path, &file, "osx-x64", issues);
            }
        }
        _ => {}
    }
}

fn node_leftovers(pkg_dir: &str, pkg_path: &Path, issues: &mut Vec<String>) {
    let mut report = |what: String| issues.push(format!("node: {what}: {UNSUPPORTED}; delete it"));
    if pkg_path.join("npm/darwin-x64").is_dir() {
        report(format!("{pkg_dir}/npm/darwin-x64 still exists"));
    }
    let Ok(content) = std::fs::read_to_string(pkg_path.join("package.json")) else {
        return;
    };
    let Ok(manifest) = serde_json::from_str::<serde_json::Value>(&content) else {
        return;
    };
    let targets = manifest.pointer("/napi/targets").and_then(serde_json::Value::as_array);
    if targets.is_some_and(|targets| targets.iter().any(|target| target == INTEL_MACOS_TRIPLE)) {
        report(format!(
            "{pkg_dir}/package.json napi.targets lists {INTEL_MACOS_TRIPLE}"
        ));
    }
    let optional = manifest
        .get("optionalDependencies")
        .and_then(serde_json::Value::as_object);
    for name in optional.into_iter().flat_map(|dependencies| dependencies.keys()) {
        if name.ends_with("-darwin-x64") {
            report(format!("{pkg_dir}/package.json lists optionalDependencies.{name}"));
        }
    }
}

/// Files in the package directory and its immediate subdirectories whose name `wanted` accepts.
fn files_matching(pkg_path: &Path, wanted: impl Fn(&str) -> bool) -> Vec<PathBuf> {
    let entries = |dir: &Path| -> Vec<PathBuf> {
        std::fs::read_dir(dir)
            .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
            .unwrap_or_default()
    };
    let top = entries(pkg_path);
    let nested: Vec<PathBuf> = top
        .iter()
        .filter(|path| path.is_dir())
        .flat_map(|dir| entries(dir))
        .collect();
    let mut files: Vec<PathBuf> = top
        .into_iter()
        .chain(nested)
        .filter(|path| path.is_file() && path.file_name().and_then(|name| name.to_str()).is_some_and(&wanted))
        .collect();
    files.sort();
    files
}

fn mention(pkg_dir: &str, pkg_path: &Path, file: &Path, label: &str, issues: &mut Vec<String>) {
    if std::fs::read_to_string(file).is_ok_and(|content| content.contains(label)) {
        let relative = file.strip_prefix(pkg_path).unwrap_or(file).to_string_lossy();
        let relative = relative.replace('\\', "/");
        issues.push(format!(
            "{pkg_dir}/{relative} still lists {label}: {UNSUPPORTED}; delete it"
        ));
    }
}
