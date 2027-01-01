//! Add registry metadata that an existing create-once package manifest does not have yet.
//!
//! The freshly generated manifest is the only source of the added values, and a key the file
//! already has is never changed. A file naming another package than the generated one is left
//! alone.

use crate::core::backend::GeneratedFile;
use anyhow::Context as _;
use std::path::Path;

const NPM_KEYS: [&str; 4] = ["description", "homepage", "bugs", "keywords"];
const PUBSPEC_KEYS: [&str; 3] = ["issue_tracker", "documentation", "topics"];
const CSPROJ_PROPERTIES: [&str; 3] = ["PackageReadmeFile", "PackageProjectUrl", "PackageTags"];

/// Backfill `file`'s manifest on disk. Returns `true` when the file changed.
pub(crate) fn backfill_publish_metadata(base_dir: &Path, file: &GeneratedFile) -> anyhow::Result<bool> {
    let name = file.path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
    let backfill: fn(&str, &str) -> Option<String> = if name == "package.json" {
        backfill_package_json
    } else if name == "pubspec.yaml" {
        backfill_pubspec
    } else if name.ends_with(".csproj") {
        backfill_csproj
    } else {
        return Ok(false);
    };
    let path = crate::cli::pipeline::generate::write::contained_output_path(base_dir, &file.path)?;
    let Ok(existing) = std::fs::read_to_string(&path) else {
        return Ok(false);
    };
    let Some(migrated) = backfill(&existing, &file.content) else {
        return Ok(false);
    };
    crate::cli::pipeline::generate::write::atomic_write(&path, migrated.as_bytes())
        .with_context(|| format!("failed to add package metadata to {}", path.display()))?;
    tracing::info!(path = %path.display(), "added missing package registry metadata");
    Ok(true)
}

fn backfill_package_json(existing: &str, generated: &str) -> Option<String> {
    let current: serde_json::Value = serde_json::from_str(existing).ok()?;
    let fresh: serde_json::Value = serde_json::from_str(generated).ok()?;
    if current.get("name")? != fresh.get("name")? {
        return None;
    }
    let mut added = String::new();
    for key in NPM_KEYS {
        if current.get(key).is_none()
            && let Some(value) = fresh.get(key)
        {
            let value = serde_json::to_string_pretty(value).ok()?.replace('\n', "\n  ");
            added.push_str(&format!("  \"{key}\": {value},\n"));
        }
    }
    if added.is_empty() {
        return None;
    }
    let mut lines: Vec<&str> = existing.split_inclusive('\n').collect();
    let after_version = lines
        .iter()
        .position(|line| line.starts_with("  \"version\":") && line.trim_end().ends_with(','));
    let at = match after_version {
        Some(index) => index + 1,
        None if lines.first().is_some_and(|line| line.trim_end() == "{") => 1,
        None => return None,
    };
    lines.insert(at, &added);
    Some(lines.concat())
}

fn backfill_pubspec(existing: &str, generated: &str) -> Option<String> {
    let name_line = generated.lines().find(|line| line.starts_with("name:"))?;
    if !existing.lines().any(|line| line.trim_end() == name_line) {
        return None;
    }
    let mut added = String::new();
    for key in PUBSPEC_KEYS {
        let prefix = format!("{key}:");
        if existing.lines().any(|line| line.starts_with(&prefix)) {
            continue;
        }
        let mut lines = generated.lines().skip_while(|line| !line.starts_with(&prefix));
        let Some(first) = lines.next() else {
            continue;
        };
        added.push_str(first);
        added.push('\n');
        for item in lines.take_while(|line| line.starts_with(' ')) {
            added.push_str(item);
            added.push('\n');
        }
    }
    if added.is_empty() {
        return None;
    }
    let mut lines: Vec<&str> = existing.split_inclusive('\n').collect();
    let at = lines.iter().position(|line| line.trim_end() == "environment:")?;
    lines.insert(at, &added);
    Some(lines.concat())
}

fn backfill_csproj(existing: &str, generated: &str) -> Option<String> {
    let package_id = generated.lines().find(|line| line.contains("<PackageId>"))?.trim();
    if !existing.lines().any(|line| line.trim() == package_id) {
        return None;
    }
    let mut lines: Vec<String> = existing.split_inclusive('\n').map(str::to_string).collect();
    let mut changed = false;

    for property in CSPROJ_PROPERTIES {
        let tag = format!("<{property}>");
        if existing.contains(&tag) {
            continue;
        }
        let Some(value) = generated.lines().find(|line| line.contains(&tag)) else {
            continue;
        };
        let at = lines.iter().position(|line| line.trim() == "</PropertyGroup>")?;
        lines.insert(at, format!("{value}\n"));
        changed = true;
    }

    if let Some(item) = generated
        .lines()
        .find(|line| line.contains("README.md\" Pack=\"true\""))
        && !existing.contains("README.md")
    {
        let at = lines.iter().position(|line| line.trim() == "<ItemGroup>")?;
        lines.insert(at + 1, format!("{item}\n"));
        changed = true;
    }

    changed.then(|| lines.concat())
}
