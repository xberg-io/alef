use std::path::{Path, PathBuf};
use tracing::{debug, warn};

use super::{push_poly_format_excludes, run_poly_formatter};

/// Split `paths` into invocations in which no poly worker can reach a file another one holds.
///
/// poly processes a path once per mention, so naming a file beside the directory that contains it
/// runs two workers on it and one of them fails with "file changed while it was being processed"
/// (alef#1418). Such a file still gets its own later invocation, because naming it can reach what
/// the directory walk skips.
pub(super) fn non_overlapping(paths: &[PathBuf]) -> Vec<Vec<PathBuf>> {
    let resolve = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
    let mut remaining: Vec<(PathBuf, PathBuf)> = paths.iter().map(|path| (resolve(path), path.clone())).collect();
    remaining.sort();
    remaining.dedup_by(|later, earlier| later.0 == earlier.0);

    let mut batches = Vec::new();
    while !remaining.is_empty() {
        let (nested, outer): (Vec<_>, Vec<_>) = remaining.iter().cloned().partition(|(path, _)| {
            remaining
                .iter()
                .any(|(other, _)| path != other && path.starts_with(other))
        });
        batches.push(outer.into_iter().map(|(_, original)| original).collect());
        remaining = nested;
    }
    batches
}

pub(super) fn poly_format_batch(paths: &[PathBuf], config_start: &Path, include_excluded: bool) -> anyhow::Result<()> {
    let mut args: Vec<String> = vec!["fmt".to_owned(), "--fix".to_owned()];
    if include_excluded {
        args.push("--include-excluded".to_owned());
    }
    args.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
    push_poly_format_excludes(&mut args);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    match run_poly_formatter(&arg_refs, config_start)? {
        Some(rule) => warn!(
            "poly fmt did NOT format every path it was given ({}): {rule}",
            paths
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ),
        None => debug!("poly fmt over {} path(s) ok", paths.len()),
    }
    Ok(())
}
