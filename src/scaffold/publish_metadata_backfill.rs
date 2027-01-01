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
const CSPROJ_PROPERTIES: [&str; 2] = ["PackageProjectUrl", "PackageTags"];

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
    let body = existing.trim_start_matches('\u{feff}');
    let bom = existing.len() - body.len();
    let current = roxmltree::Document::parse(body).ok()?;
    let fresh = roxmltree::Document::parse(generated).ok()?;
    let package_id = element(&fresh, "PackageId")?;
    let current_id = element(&current, "PackageId")?;
    if current_id.text() != package_id.text() {
        return None;
    }

    let mut properties = String::new();
    for property in CSPROJ_PROPERTIES {
        if element(&current, property).is_none()
            && let Some(node) = element(&fresh, property)
        {
            properties.push_str(&format!("    {}\n", &generated[node.range()]));
        }
    }
    let mut item_group = String::new();
    if element(&current, "PackageReadmeFile").is_none()
        && let Some(property) = element(&fresh, "PackageReadmeFile")
        && let Some(file_name) = property.text()
        && let Some(item) = fresh.descendants().find(|node| {
            node.attribute("Include")
                .is_some_and(|path| base_name(path) == file_name)
        })
    {
        let packed = packed_readme(&current, file_name);
        if packed != PackedFile::Unknown {
            properties.push_str(&format!("    {}\n", &generated[property.range()]));
        }
        if packed == PackedFile::Absent {
            item_group = format!("  <ItemGroup>\n    {}\n  </ItemGroup>\n", &generated[item.range()]);
        }
    }
    if properties.is_empty() && item_group.is_empty() {
        return None;
    }

    let project_end = closing_tag_line(body, current.root_element())?;
    let group_end = closing_tag_line(body, current_id.parent_element()?)?;
    let mut migrated = existing.to_string();
    migrated.insert_str(bom + project_end, &item_group);
    migrated.insert_str(bom + group_end, &properties);
    Some(migrated)
}

fn element<'a, 'input>(document: &'a roxmltree::Document<'input>, name: &str) -> Option<roxmltree::Node<'a, 'input>> {
    document.descendants().find(|node| node.tag_name().name() == name)
}

/// The byte offset at which the line holding `node`'s closing tag starts.
fn closing_tag_line(text: &str, node: roxmltree::Node<'_, '_>) -> Option<usize> {
    let close = text[..node.range().end].rfind("</")?;
    let line_start = text[..close].rfind('\n').map_or(0, |newline| newline + 1);
    Some(if text[line_start..close].trim().is_empty() {
        line_start
    } else {
        close
    })
}

fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Whether a project already packs `file_name` at the package root.
#[derive(Debug, PartialEq, Eq)]
enum PackedFile {
    Provided,
    Absent,
    /// An item might pack it: it is conditional, or uses a wildcard or an MSBuild expression.
    Unknown,
}

fn packed_readme(project: &roxmltree::Document<'_>, file_name: &str) -> PackedFile {
    let mut result = PackedFile::Absent;
    for item in project.descendants().filter(roxmltree::Node::is_element) {
        let metadata = |name: &str| {
            item.attribute(name).or_else(|| {
                item.children()
                    .find(|child| child.tag_name().name() == name)
                    .and_then(|child| child.text())
            })
        };
        let Some(sources) = item.attribute("Include").or_else(|| item.attribute("Update")) else {
            continue;
        };
        if !metadata("Pack").is_some_and(|pack| pack.trim().eq_ignore_ascii_case("true")) {
            continue;
        }
        // With no `PackagePath` an item lands under `content/`, never at the root. ~keep
        let Some(package_path) = metadata("PackagePath") else {
            continue;
        };
        let destination = package_path.trim().trim_start_matches(['/', '\\']);
        let at_root = matches!(destination, "" | ".");
        let conditional = item.ancestors().any(|node| node.attribute("Condition").is_some());
        for source in sources.split(';').map(str::trim) {
            let name = base_name(source);
            // NuGet paths are case-sensitive, so another casing may or may not resolve. ~keep
            let same = at_root && name.eq_ignore_ascii_case(file_name);
            let opaque = name.contains(['*', '?']) || name.contains("$(") || name.contains("@(");
            if (same && name == file_name) || destination == file_name {
                if !conditional {
                    return PackedFile::Provided;
                }
                result = PackedFile::Unknown;
            } else if same || (opaque && at_root) || destination.contains("$(") {
                result = PackedFile::Unknown;
            }
        }
    }
    result
}
