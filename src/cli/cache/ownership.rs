//! Whether alef has ever recorded owning a given path -- the query side of the ownership
//! manifest, split out of `cache.rs` purely to keep that already-oversized file from growing
//! further (see the `file-modularization` rule). The write side
//! ([`super::record_scaffold_owned_path`], [`super::record_scaffold_owned_paths`]) and the
//! records themselves stay in the parent module.
//!
//! Also owns the uncommitted ownership record for gitignored paths. A path git ignores is local
//! machine state and must never enter the committed [`OWNERSHIP_MANIFEST`], or a fresh checkout
//! with the ignored file absent disagrees with the machine that wrote it. The write guard still
//! needs the historical claim on a warm machine, so those paths live under the gitignored
//! `.alef/` cache instead and are reconciled back into the committed record if they later become
//! tracked or unignored (or pruned when absent).

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::{
    CACHE_DIR, note_untracked_required_records, read_committed_owned_paths, read_legacy_owned_paths,
    record_scaffold_owned_paths, scaffold_owned_path_key,
};

const LOCAL_IGNORED_OWNED_PATHS_MANIFEST: &str = "ignored-owned-paths.manifest";

fn local_ignored_owned_paths_path(base_dir: &Path) -> PathBuf {
    base_dir.join(CACHE_DIR).join(LOCAL_IGNORED_OWNED_PATHS_MANIFEST)
}

pub(super) fn read_local_ignored_owned_paths(base_dir: &Path) -> Vec<String> {
    std::fs::read_to_string(local_ignored_owned_paths_path(base_dir))
        .map(|content| {
            content
                .lines()
                .filter(|line| !line.is_empty())
                .map(super::portable_key)
                .collect()
        })
        .unwrap_or_default()
}

/// Keys from `keys` that git ignores and does not track, or `None` when git cannot answer.
///
/// Uses literal ignore classification (`check-ignore --no-index`) and subtracts the exact set of
/// tracked paths from one `git ls-files -z` rather than per-key pathspec lookups, so a bracketed
/// path such as `weird/[id]/a.txt` is neither hidden by nor confused with a tracked lookalike
/// like `weird/i/a.txt`. A force-tracked path matching an ignore pattern is tracked and stays in
/// the committed record.
pub(super) fn gitignored_owned_path_keys(base_dir: &Path, keys: &[String]) -> Option<BTreeSet<String>> {
    if keys.is_empty() {
        return Some(BTreeSet::new());
    }
    let candidates: Vec<PathBuf> = keys.iter().map(|key| base_dir.join(key)).collect();
    let ignored = crate::bin_cli::verify_gitignore::gitignored_paths_literal(base_dir, &candidates)?;
    if ignored.is_empty() {
        return Some(BTreeSet::new());
    }
    let tracked = tracked_relative_paths(base_dir)?;
    Some(
        keys.iter()
            .zip(candidates.iter())
            .filter_map(|(key, candidate)| {
                if !ignored.contains(candidate) {
                    return None;
                }
                let relative = candidate
                    .strip_prefix(base_dir)
                    .unwrap_or(candidate)
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                (!tracked.contains(&relative)).then(|| key.clone())
            })
            .collect(),
    )
}

/// Exact set of paths in git's index, relative to `base_dir`, or `None` when git cannot answer.
fn tracked_relative_paths(base_dir: &Path) -> Option<BTreeSet<String>> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(base_dir)
        .args(["ls-files", "-z"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(
        output
            .stdout
            .split(|&byte| byte == 0)
            .filter(|chunk| !chunk.is_empty())
            .map(|chunk| String::from_utf8_lossy(chunk).into_owned())
            .collect(),
    )
}

/// Apply `keys` to `recorded`, moving gitignored keys to the uncommitted local cache and removing
/// any stale committed copy. Entries already in the local cache that are no longer ignored move
/// into the committed record so a fresh clone inherits them; entries that became tracked or were
/// unignored never linger in local-only state. Returns whether the committed record changed.
pub(super) fn reconcile_ownership_keys(
    base_dir: &Path,
    recorded: &mut BTreeSet<String>,
    keys: &[String],
) -> anyhow::Result<bool> {
    let mut local: BTreeSet<String> = read_local_ignored_owned_paths(base_dir).into_iter().collect();
    let local_before = local.clone();
    let candidates: BTreeSet<String> = local.iter().chain(keys.iter()).cloned().collect();
    let candidates: Vec<String> = candidates.into_iter().collect();
    let ignored_keys = gitignored_owned_path_keys(base_dir, &candidates);

    let mut changed = false;
    for key in keys {
        let is_ignored = ignored_keys.as_ref().is_some_and(|ignored| ignored.contains(key));
        if is_ignored {
            local.insert(key.clone());
            changed |= recorded.remove(key);
        } else {
            local.remove(key);
            changed |= recorded.insert(key.clone());
        }
    }
    if let Some(ignored_keys) = ignored_keys.as_ref() {
        let explicit: BTreeSet<&str> = keys.iter().map(String::as_str).collect();
        let carried: Vec<String> = local_before
            .iter()
            .filter(|key| !explicit.contains(key.as_str()))
            .cloned()
            .collect();
        for key in carried {
            if !ignored_keys.contains(&key) && local.remove(&key) {
                changed |= recorded.insert(key);
            }
        }
    }
    if local != local_before {
        write_local_ignored_owned_paths(base_dir, &local)?;
    }
    Ok(changed)
}

/// Persist the exact local ignored-path ownership set, removing the manifest when empty so a
/// converged cache leaves no stale bookkeeping behind.
pub(super) fn write_local_ignored_owned_paths(base_dir: &Path, recorded: &BTreeSet<String>) -> anyhow::Result<()> {
    let manifest_path = local_ignored_owned_paths_path(base_dir);
    if recorded.is_empty() {
        match std::fs::remove_file(&manifest_path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        return Ok(());
    }
    let cache_root = base_dir.join(CACHE_DIR);
    crate::core::cache_dir::ensure_cache_dir(&cache_root)?;
    let mut content = recorded.iter().cloned().collect::<Vec<_>>().join("\n");
    content.push('\n');
    std::fs::write(manifest_path, content)?;
    Ok(())
}

#[cfg(test)]
mod tests;

/// True only when the committed `.alef-ownership.toml` records `path` for `base_dir`.
///
/// Fresh-render verification uses this narrower query because content verification must be
/// reproducible in a fresh clone. The legacy gitignored record remains accepted by the write
/// guard through [`is_scaffold_owned_path`], but it is local machine state rather than durable
/// evidence that may support a release gate. ~keep
pub(crate) fn is_committed_scaffold_owned_path(base_dir: &Path, path: &Path) -> bool {
    note_untracked_required_records(base_dir);
    let key = scaffold_owned_path_key(base_dir, path);
    read_committed_owned_paths(base_dir).contains(&key)
}

/// True when `path` was previously recorded by [`super::record_scaffold_owned_path`]
/// for this `base_dir`.
///
/// Reads the committed [`super::OWNERSHIP_MANIFEST`] unioned with the legacy
/// gitignored record (see [`super::LEGACY_SCAFFOLD_OWNED_PATHS_MANIFEST`]) and the
/// local ignored-path cache. Once the committed manifest is in the repository this
/// answers identically on a fresh clone and on a warm machine, which is the whole
/// point of moving it; the local halves are only machine-local where a gitignored path
/// legitimately differs across checkouts. When none knows the path the answer is
/// `false` and the write-time guard refuses rather than risk clobbering foreign content.
///
/// Also eagerly promotes any legacy-only entries into the committed manifest (or the
/// local ignored cache when git ignores them) -- see [`migrate_legacy_owned_paths`].
/// That closes the window
/// [`super::LEGACY_SCAFFOLD_OWNED_PATHS_MANIFEST`]'s doc concedes is still open: a path whose
/// ownership predates #80 and has never been rewritten since lives only under the
/// gitignored cache until some future write happens to touch that exact path, which for
/// a static file may never come. Every ownership-gated write and `alef verify`'s
/// frozen-file scan already call this function unconditionally for every unmarkable
/// managed path, so a single ordinary run promotes the whole legacy manifest before the
/// cache can be cleared out from under it -- after which clearing `.alef` is harmless. ~keep
pub fn is_scaffold_owned_path(base_dir: &Path, path: &Path) -> bool {
    note_untracked_required_records(base_dir);
    let key = scaffold_owned_path_key(base_dir, path);
    let committed = read_committed_owned_paths(base_dir);
    let legacy = read_legacy_owned_paths(base_dir);
    let local_ignored = read_local_ignored_owned_paths(base_dir);
    migrate_legacy_owned_paths(base_dir, &legacy, &committed, &local_ignored);
    committed
        .iter()
        .chain(legacy.iter())
        .chain(local_ignored.iter())
        .any(|existing| *existing == key)
}

/// Legacy entries still awaiting promotion: absent from both the committed record and the local
/// ignored-path cache, deduplicated. Treating the local cache as migrated too is what keeps a
/// gitignored legacy entry from re-running the git-state probe on every query -- its destination
/// is the local cache, not the committed record. ~keep
fn legacy_paths_pending_migration(legacy: &[String], committed: &[String], local_ignored: &[String]) -> Vec<String> {
    let migrated: std::collections::HashSet<&str> = committed
        .iter()
        .chain(local_ignored.iter())
        .map(String::as_str)
        .collect();
    let mut pending = BTreeSet::new();
    for path in legacy {
        if !migrated.contains(path.as_str()) {
            pending.insert(path.clone());
        }
    }
    pending.into_iter().collect()
}

/// Promote every entry in `legacy` not already present in `committed` or `local_ignored` into the
/// committed [`super::OWNERSHIP_MANIFEST`] (or, when gitignored, the local cache), so a query
/// answers from durable, committable state from then on rather than depending on the gitignored
/// legacy cache surviving.
///
/// Best-effort and silent on failure: this runs inside a boolean *query*
/// ([`is_scaffold_owned_path`]), which has no channel to report a write failure through
/// and must never turn a read into a hard error. An unreadable committed manifest is left
/// untouched by [`record_scaffold_owned_paths`] itself (it refuses rather than risk
/// dropping paths already recorded there), so the worst outcome of a failed migration is
/// exactly today's behaviour: the entry keeps answering `true` from the legacy cache
/// alone, for as long as that cache survives.
///
/// A no-op, and therefore cheap, once every legacy path has already been migrated once
/// in this repository -- the common case for every query after the first. ~keep
fn migrate_legacy_owned_paths(base_dir: &Path, legacy: &[String], committed: &[String], local_ignored: &[String]) {
    if legacy.is_empty() {
        return;
    }
    let to_migrate = legacy_paths_pending_migration(legacy, committed, local_ignored);
    if to_migrate.is_empty() {
        return;
    }
    let paths: Vec<&Path> = to_migrate.iter().map(|path| Path::new(path.as_str())).collect();
    if let Err(error) = record_scaffold_owned_paths(base_dir, &paths) {
        tracing::warn!(
            reason = %error,
            "failed to migrate legacy ownership record entries into the committed manifest; \
             they remain valid from the legacy cache alone until it is cleared"
        );
    }
}
