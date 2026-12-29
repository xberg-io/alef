//! The `alef verify` licence check.

use super::manifest::{self, Declared};
use super::{declared_license, license_files_in, text};
use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

/// Every way the tree under `base_dir` fails to carry the declared licence: missing or stale
/// copies, manifests that omit or contradict it or leave the files out of the published
/// package, and a root licence text of another licence. `files` is the scaffold output.
pub(crate) fn verify_license(
    config: &ResolvedCrateConfig,
    languages: &[Language],
    files: &[GeneratedFile],
    base_dir: &Path,
) -> anyhow::Result<Vec<String>> {
    if languages.is_empty() {
        return Ok(Vec::new());
    }
    let root = config.workspace_root.clone().unwrap_or_else(|| base_dir.to_path_buf());
    let sources = match super::require(config, &root) {
        Ok(sources) => sources,
        Err(error) => return Ok(vec![format!("{error:#}")]),
    };
    let license = declared_license(config).unwrap_or_default();
    let names: Vec<String> = license_files_in(config, &root)?.into_keys().collect();
    let declared = crate::cli::pipeline::declared_user_owned(base_dir)?;
    let mut issues = Vec::new();

    let mirrors = super::Mirrors::of(base_dir);
    for file in files.iter().filter(|file| mirrors.contains(file)) {
        let path = base_dir.join(&file.path);
        if declared.matches(base_dir, &path) {
            continue;
        }
        match std::fs::read_to_string(&path) {
            Ok(existing) if same_text(&existing, &file.content) => {}
            Ok(_) => issues.push(format!("{}: differs from the root file", file.path.display())),
            Err(_) => issues.push(format!("{}: missing", file.path.display())),
        }
    }

    let workspace_license = super::cargo_string(&root.join("Cargo.toml"), &["workspace", "package", "license"]);
    for path in manifests(config, languages, files, base_dir) {
        let Ok(content) = std::fs::read_to_string(base_dir.join(&path)) else {
            continue;
        };
        let shown = path.display();
        match manifest::declared(&path, &content, workspace_license.as_deref()) {
            Declared::Missing => issues.push(format!("{shown}: declares no licence, expected `{license}`")),
            Declared::License(found) if manifest::alternatives(&found) != manifest::alternatives(&license) => {
                issues.push(format!("{shown}: declares `{found}`, expected `{license}`"));
            }
            _ => {}
        }
        let unlisted = manifest::unlisted(&path, &content, &names);
        if !unlisted.is_empty() {
            issues.push(format!("{shown}: does not publish {}", unlisted.join(", ")));
        }
    }

    let alternatives = manifest::alternatives(&license);
    for (name, source) in &sources {
        if !super::is_license_name(name) {
            continue;
        }
        let content = std::fs::read_to_string(source)?;
        if let Some(found) = text::identify(&content)
            && !alternatives.iter().any(|id| id.starts_with(found))
        {
            issues.push(format!(
                "{name}: the text is {found}, but the declared licence is `{license}`"
            ));
        }
    }
    Ok(issues)
}

/// Formatters reflow Markdown notices, so only the non-whitespace content has to match.
fn same_text(left: &str, right: &str) -> bool {
    left.split_whitespace().eq(right.split_whitespace())
}

/// The manifests alef knows about: those it generates, and those present, generated or
/// hand-written, in the root and in every package directory.
fn manifests(
    config: &ResolvedCrateConfig,
    languages: &[Language],
    files: &[GeneratedFile],
    base_dir: &Path,
) -> BTreeSet<PathBuf> {
    let mut manifests: BTreeSet<PathBuf> = files
        .iter()
        .map(|file| file.path.clone())
        .filter(|path| manifest::is_package_manifest(path))
        .collect();
    let mut directories = super::package_directories(config, languages, files);
    directories.insert(PathBuf::new());
    if languages.contains(&Language::Node) {
        directories.insert(PathBuf::from("packages/node"));
    }
    for directory in directories {
        let Ok(entries) = std::fs::read_dir(base_dir.join(&directory)) else {
            continue;
        };
        manifests.extend(
            entries
                .flatten()
                .filter(|entry| entry.path().is_file())
                .map(|entry| directory.join(entry.file_name()))
                .filter(|path| manifest::is_package_manifest(path)),
        );
    }
    manifests
}
