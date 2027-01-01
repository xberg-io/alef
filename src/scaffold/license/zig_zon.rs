//! Repair of a `build.zig.zon` that an earlier release stamped.

use super::manifest;
use crate::core::backend::GeneratedFile;
use crate::core::hash;
use anyhow::Context as _;
use std::path::Path;

/// The entries of the rendered `.paths` that are not bundled licence or notice files.
const SOURCE_PATHS: [&str; 3] = ["build.zig", "build.zig.zon", "src"];

/// Add the licence files `rendered` publishes to the marked manifest on disk and re-stamp it,
/// which also accepts entries added by hand. An unmarked manifest is the consumer's to edit.
pub(crate) fn migrate_zig_zon_license_paths(base_dir: &Path, rendered: &GeneratedFile) -> anyhow::Result<()> {
    let path = crate::cli::pipeline::generate::write::contained_output_path(base_dir, &rendered.path)?;
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).with_context(|| format!("reading {}", path.display())),
    };
    if !hash::content_has_alef_marker(&content) {
        return Ok(());
    }
    // The rendered manifest lists the bundled files, so its `.paths` minus the sources. ~keep
    let names: Vec<String> = manifest::zig_paths(&rendered.content)
        .into_iter()
        .filter(|entry| !SOURCE_PATHS.contains(&entry.as_str()))
        .collect();
    if names.is_empty() {
        return Ok(());
    }
    let missing = manifest::unlisted(&path, &content, &names);
    let stripped = hash::strip_hash_line(&add_paths(&content, &missing));
    let stamped = hash::inject_hash_line(&stripped, &hash::compute_file_hash(&stripped));
    if stamped != content {
        crate::cli::pipeline::generate::write::atomic_write(&path, stamped.as_bytes())?;
    }
    Ok(())
}

/// Insert `names` at the start of `.paths`, where no trailing comment or comma can interfere.
fn add_paths(content: &str, names: &[String]) -> String {
    let opening = regex::Regex::new(r"(?m)^[ \t]*\.paths\s*=\s*\.\{").expect("valid pattern");
    let Some(at) = opening.find(content).map(|found| found.end()) else {
        return content.to_string();
    };
    let (head, tail) = content.split_at(at);
    let separator = match tail.strip_prefix('\n') {
        Some(rest) => format!("\n{}", &rest[..rest.len() - rest.trim_start_matches(' ').len()]),
        None => " ".to_string(),
    };
    let added: String = names.iter().map(|name| format!("{separator}\"{name}\",")).collect();
    format!("{head}{added}{tail}")
}
