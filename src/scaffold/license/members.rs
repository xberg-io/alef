//! The Cargo workspace members that get published, such as CLI and proxy crates alef does not
//! generate.

use super::manifest;
use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};

fn read_toml(path: &Path) -> Option<toml::Value> {
    toml::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn strings(value: Option<&toml::Value>) -> impl Iterator<Item = &str> {
    value
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
}

/// The member directories, relative to `root`, whose package is published under `license`.
/// A member with `publish = false` ships nothing, and one that spells out another licence is
/// licensed separately: the project's text must not be copied into it.
pub(super) fn publishable(root: &Path, license: Option<&str>) -> BTreeSet<PathBuf> {
    // The default root is `.`, which glob results are not prefixed with. ~keep
    let root = &super::root_key(root);
    let Some(document) = read_toml(&root.join("Cargo.toml")) else {
        return BTreeSet::new();
    };
    let Some(workspace) = document.get("workspace") else {
        return BTreeSet::new();
    };
    let excluded: Vec<PathBuf> = strings(workspace.get("exclude")).map(PathBuf::from).collect();
    let workspace_publish = workspace.get("package").and_then(|package| package.get("publish"));
    let escaped_root = PathBuf::from(glob::Pattern::escape(&root.to_string_lossy()));
    strings(workspace.get("members"))
        .filter(|pattern| {
            Path::new(pattern)
                .components()
                .all(|part| matches!(part, Component::Normal(_)))
        })
        .filter_map(|pattern| glob::glob(&escaped_root.join(pattern).to_string_lossy()).ok())
        .flat_map(|paths| paths.flatten())
        .filter_map(|path| path.strip_prefix(root).ok().map(Path::to_path_buf))
        .filter(|member| !excluded.iter().any(|prefix| member.starts_with(prefix)))
        .filter(|member| {
            let Some(manifest) = read_toml(&root.join(member).join("Cargo.toml")) else {
                return false;
            };
            let Some(package) = manifest.get("package") else {
                return false;
            };
            let publish = match package.get("publish") {
                Some(value) if value.get("workspace").is_some() => workspace_publish,
                value => value,
            };
            let private = match publish {
                Some(toml::Value::Boolean(publish)) => !publish,
                Some(toml::Value::Array(registries)) => registries.is_empty(),
                _ => false,
            };
            let separately_licensed = license.is_some_and(|license| {
                package
                    .get("license")
                    .and_then(toml::Value::as_str)
                    .is_some_and(|own| manifest::alternatives(own) != manifest::alternatives(license))
            });
            !private && !separately_licensed
        })
        .collect()
}
