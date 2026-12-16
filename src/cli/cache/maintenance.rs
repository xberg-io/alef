//! Cache and ownership-record maintenance: the destructive operations that keep `.alef/` and
//! `.alef-ownership.toml` from growing forever.
//!
//! Split out of `cache.rs` for the file-modularization cap. Nothing here computes a cache key or
//! decides a skip; it only removes entries that can no longer skip or prove anything.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use super::{
    CACHE_DIR, OwnedPathsRecord, PER_FILE_CACHE_NAME, ownership_manifest_path, read_owned_paths_record,
    render_ownership_manifest,
};

/// Clear every cache entry that can skip generation work, without deleting the `.alef/` records
/// that are not caches (`last_synced_version`, snippet sessions).
///
/// `--clean` on `generate`/`all` means "recompute every stage from source". Bypassing the read on
/// this run is not enough: the entries it leaves behind are read by a *different* subcommand
/// afterwards (`alef stubs` right after `alef generate --clean` was the reported case), and a
/// cache written by an older build then answers "up to date" for the new one. Clearing the shared
/// cache here keeps the flag's promise across commands.
pub fn clear_generation_cache() -> anyhow::Result<()> {
    let cache_dir = Path::new(CACHE_DIR);
    if !cache_dir.exists() {
        return Ok(());
    }
    let hashes = cache_dir.join("hashes");
    if hashes.exists() {
        fs::remove_dir_all(&hashes)?;
    }
    let memo = cache_dir.join(PER_FILE_CACHE_NAME);
    if memo.exists() {
        fs::remove_file(&memo)?;
    }
    for entry in fs::read_dir(cache_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            // Per-crate directories hold `ir.json`, `ir.hash`, and the language manifests. ~keep
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

/// Drop ownership entries whose file is gone under `roots`, plus any gitignored entry (which is
/// moved to the uncommitted local cache so the write guard still recognises it on this machine).
///
/// `owned_paths` is a historical claim, but a claim about a path alef no longer emits and that is
/// no longer on disk is stale bookkeeping: nothing reads it except `alef verify` (which could not
/// tell it apart from a live claim) and the write guard (which never needs it for an absent file --
/// creating a missing path needs no historical proof). Removing those entries is what keeps
/// `.alef-ownership.toml` from accumulating dead paths when a fixture or language is dropped and
/// its output sweeps away. The literal `check-ignore` query behind `gitignored_paths` drives the
/// ignore classification, and a gitignored entry is intentionally dropped regardless of `roots`
/// because a committed record must never carry machine-local ignored paths -- only absent
/// non-ignored entries respect `roots`, leaving entries outside every root alone because they
/// were not this run's output to reason about.
///
/// The local ignored-path cache is reconciled against current git state and disk too: present
/// paths that became tracked or were unignored move into the committed record so a fresh clone
/// inherits them, while absent local keys are pruned so stale claims cannot grow unbounded or
/// keep authorising overwrites. When git itself is unanswerable (the query degrades to an
/// unknown answer rather than confirmed non-ignored), ignore-based moves and drops are skipped
/// and only existence-based pruning runs, so an unanswerable probe fails safe rather than
/// discarding ownership.
///
/// `roots` may be absolute or `base_dir`-relative. A missing record is only written when local
/// reconciliation migrates a committable entry; an unreadable committed record is a no-op so a
/// bad hand-edit is never overwritten by bookkeeping. This runs after generation, and a
/// bookkeeping repair must not turn a successful run into a failure. A no-op, byte-for-byte,
/// when nothing is pruned. Returns the number of entries removed from the committed record.
pub fn prune_absent_owned_paths(base_dir: &Path, roots: &[&Path]) -> anyhow::Result<usize> {
    if roots.is_empty() {
        return Ok(0);
    }
    let relative_roots: Vec<&Path> = roots
        .iter()
        .map(|root| root.strip_prefix(base_dir).unwrap_or(root))
        .collect();
    let (mut committed, manifest_existed) = match read_owned_paths_record(base_dir) {
        OwnedPathsRecord::Present(paths) => (paths.into_iter().collect::<BTreeSet<_>>(), true),
        OwnedPathsRecord::Absent => (BTreeSet::new(), false),
        OwnedPathsRecord::Unreadable(_) => return Ok(0),
    };
    let mut local: BTreeSet<String> = super::ownership::read_local_ignored_owned_paths(base_dir)
        .into_iter()
        .collect();
    let local_before = local.clone();
    let committed_before = committed.clone();
    let candidates: BTreeSet<String> = local.iter().chain(committed.iter()).cloned().collect();
    let candidate_keys: Vec<String> = candidates.into_iter().collect();
    let ignored = super::ownership::gitignored_owned_path_keys(base_dir, &candidate_keys);

    reconcile_local_entries(base_dir, &mut local, &mut committed, ignored.as_ref());
    let removed = reconcile_committed_entries(base_dir, &mut committed, &mut local, ignored.as_ref(), &relative_roots);

    if local != local_before {
        super::ownership::write_local_ignored_owned_paths(base_dir, &local)?;
    }
    if committed != committed_before && (manifest_existed || !committed.is_empty()) {
        static WRITE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = WRITE_LOCK.lock().unwrap_or_else(|error| error.into_inner());
        let ordered: Vec<String> = committed.into_iter().collect();
        fs::write(ownership_manifest_path(base_dir), render_ownership_manifest(&ordered))?;
    }
    Ok(removed)
}

fn reconcile_local_entries(
    base_dir: &Path,
    local: &mut BTreeSet<String>,
    committed: &mut BTreeSet<String>,
    ignored: Option<&BTreeSet<String>>,
) {
    let snapshot: Vec<String> = local.iter().cloned().collect();
    for key in snapshot {
        if !base_dir.join(&key).exists() {
            local.remove(&key);
            continue;
        }
        if ignored.is_some_and(|ignored| !ignored.contains(&key)) {
            local.remove(&key);
            committed.insert(key);
        }
    }
}

fn reconcile_committed_entries(
    base_dir: &Path,
    committed: &mut BTreeSet<String>,
    local: &mut BTreeSet<String>,
    ignored: Option<&BTreeSet<String>>,
    relative_roots: &[&Path],
) -> usize {
    let snapshot: Vec<String> = committed.iter().cloned().collect();
    let mut removed = 0;
    for entry in snapshot {
        let path = Path::new(&entry);
        let exists = base_dir.join(path).exists();
        if ignored.is_some_and(|ignored| ignored.contains(&entry)) {
            committed.remove(&entry);
            removed += 1;
            if exists {
                local.insert(entry);
            }
            continue;
        }
        let under_root = relative_roots.iter().any(|root| path.starts_with(root));
        if under_root && !exists {
            committed.remove(&entry);
            removed += 1;
        }
    }
    removed
}
