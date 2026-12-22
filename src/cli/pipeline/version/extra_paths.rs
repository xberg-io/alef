use super::super::version_core::to_pep440;
use super::super::version_text::{
    SEMVER_RE, TextReplacementOutcome, apply_text_replacement_to_content, catch_all_rewrite_is_permitted,
    replace_version_pattern, restore_gleam_dep_ranges, warn_sync_target_not_updated,
    warn_sync_target_pattern_matched_nothing,
};
use super::super::version_workspace::sync_extra_cargo_manifest_version;
use crate::core::version::to_rubygems_prerelease;
use tracing::{debug, warn};

/// Report, once per consumer-supplied pattern, that its expansion reached files git ignores.
///
/// `sync.extra_paths` and `sync.text_replacements` are the only rewrite surfaces whose pattern
/// alef does not author, so a refusal here means the consumer's pattern is wider than they meant
/// — worth a warning, unlike alef's own globs whose refusals are routine and logged at `debug`.
/// Counted per pattern rather than per path because a `**` that reaches a staging tree reaches
/// every file in it at once, and a line per file would bury the one fact that matters. ~keep
fn warn_refused_matches(surface: &str, pattern: &str, refused: usize) {
    if refused == 0 {
        return;
    }
    warn!(
        "version-sync: {surface} pattern '{pattern}' matched {refused} git-ignored file(s), which were not \
         rewritten. Narrow the pattern if that is a surprise"
    );
}

fn write_extra_path_rewrite(path: &std::path::Path, new_content: Option<String>, updated: &mut Vec<String>) {
    let Some(new_content) = new_content else {
        return;
    };
    if let Err(e) = std::fs::write(path, &new_content) {
        debug!("Could not write {}: {e}", path.display());
    } else {
        updated.push(path.to_string_lossy().to_string());
    }
}

/// Apply a single `sync.extra_paths` glob match. The writability check happens in the caller
/// (glob entries are filtered before this runs); this dispatches on the well-known filenames
/// (contract, unguarded) before falling back to the marker-gated catch-all. ~keep
pub(super) fn apply_extra_path_rewrite(
    path: &std::path::Path,
    version: &str,
    crate_name: &str,
    updated: &mut Vec<String>,
) -> anyhow::Result<()> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Ok(());
    };
    let file_name = path.file_name().and_then(|f| f.to_str()).unwrap_or("");
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");

    if file_name == "package.json" {
        let new_content = replace_version_pattern(&content, r#""version":\s*"[^"]*""#, version);
        write_extra_path_rewrite(path, new_content, updated);
        return Ok(());
    }
    if file_name == "Cargo.toml" {
        let path_str = path.to_string_lossy().to_string();
        if sync_extra_cargo_manifest_version(&path_str, &content, version, crate_name)? {
            updated.push(path_str);
        }
        return Ok(());
    }
    if file_name == "pyproject.toml" {
        let py_ver = to_pep440(version);
        let new_content = replace_version_pattern(&content, r#"version = "[^"]*""#, &py_ver);
        write_extra_path_rewrite(path, new_content, updated);
        return Ok(());
    }
    if file_name == "version.rb" {
        let rb_ver = to_rubygems_prerelease(version);
        let new_content = replace_version_pattern(&content, r#"VERSION\s*=\s*['"][^'"]*['"]"#, &rb_ver);
        write_extra_path_rewrite(path, new_content, updated);
        return Ok(());
    }
    if extension == "gemspec" {
        let rb_ver = to_rubygems_prerelease(version);
        let new_content = replace_version_pattern(&content, r#"spec\.version\s*=\s*['"][^'"]*['"]"#, &rb_ver);
        write_extra_path_rewrite(path, new_content, updated);
        return Ok(());
    }
    if file_name == "gleam.toml" {
        let mut new_content = content.clone();
        if let Some(updated_version) = replace_version_pattern(&new_content, r#"version = "[^"]*""#, version) {
            new_content = updated_version;
        }
        new_content = restore_gleam_dep_ranges(&new_content);
        write_extra_path_rewrite(path, (new_content != content).then_some(new_content), updated);
        return Ok(());
    }
    if catch_all_rewrite_is_permitted(path, &content) {
        let new_content = SEMVER_RE.replace_all(&content, version).to_string();
        write_extra_path_rewrite(path, (new_content != content).then_some(new_content), updated);
    }
    Ok(())
}

pub(super) fn apply_sync_extra_paths(
    extra_paths: &[String],
    version: &str,
    crate_name: &str,
    writable: &crate::cli::git::IgnoreFilter,
    updated: &mut Vec<String>,
) -> anyhow::Result<()> {
    for pattern in extra_paths {
        let paths = match glob::glob(pattern) {
            Ok(paths) => paths,
            Err(e) => {
                debug!("Invalid glob pattern '{pattern}': {e}");
                continue;
            }
        };
        let mut refused = 0usize;
        for entry in paths {
            let path = match entry {
                Ok(path) => path,
                Err(e) => {
                    debug!("Glob entry error for pattern '{pattern}': {e}");
                    continue;
                }
            };
            if !writable.allows(&path) {
                refused += 1;
                continue;
            }
            apply_extra_path_rewrite(&path, version, crate_name, updated)?;
        }
        warn_refused_matches("sync.extra_paths", pattern, refused);
    }
    Ok(())
}

/// Apply one declared `sync.text_replacements` rule to a single glob-matched path. Writability
/// is checked by the caller before this runs. ~keep
fn apply_text_replacement_to_path(
    path: &std::path::Path,
    replacement: &crate::core::config::TextReplacement,
    version: &str,
    updated: &mut Vec<String>,
) {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) => {
            warn_sync_target_not_updated(path, version, &format!("could not read file: {e}"));
            return;
        }
    };

    let new_content = match apply_text_replacement_to_content(&content, replacement, version) {
        Ok(TextReplacementOutcome::NotFound) => {
            warn_sync_target_pattern_matched_nothing(path, &replacement.search);
            return;
        }
        Ok(TextReplacementOutcome::AlreadyCurrent) => {
            // Matched, but the file already holds the target text -- nothing to write.
            return;
        }
        Ok(TextReplacementOutcome::Rewritten(new_content)) => new_content,
        Err(e) => {
            warn_sync_target_not_updated(path, version, &format!("the configured search regex is invalid: {e}"));
            return;
        }
    };

    if !catch_all_rewrite_is_permitted(path, &content) {
        warn_sync_target_not_updated(
            path,
            version,
            "alef's ownership guard refused the write (no alef marker on a stampable file, so it reads as \
             hand-written)",
        );
        return;
    }
    if let Err(e) = std::fs::write(path, &new_content) {
        warn_sync_target_not_updated(path, version, &format!("the write failed: {e}"));
        return;
    }
    updated.push(path.to_string_lossy().to_string());
}

pub(super) fn apply_sync_text_replacements(
    text_replacements: &[crate::core::config::TextReplacement],
    version: &str,
    writable: &crate::cli::git::IgnoreFilter,
    updated: &mut Vec<String>,
    text_replacement_paths: &mut std::collections::HashSet<std::path::PathBuf>,
) {
    for replacement in text_replacements {
        let paths = match glob::glob(&replacement.path) {
            Ok(paths) => paths,
            Err(e) => {
                debug!("Invalid glob pattern '{}': {e}", replacement.path);
                continue;
            }
        };
        let mut refused = 0usize;
        for entry in paths {
            let path = match entry {
                Ok(path) => path,
                Err(e) => {
                    debug!("Glob entry error for pattern '{}': {e}", replacement.path);
                    continue;
                }
            };
            if !writable.allows(&path) {
                refused += 1;
                warn_sync_target_not_updated(
                    &path,
                    version,
                    "the path is git-ignored (build staging or another disposable copy)",
                );
                continue;
            }
            text_replacement_paths.insert(path.clone());
            apply_text_replacement_to_path(&path, replacement, version, updated);
        }
        warn_refused_matches("sync.text_replacements", &replacement.path, refused);
    }
}
