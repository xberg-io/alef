//! Removes orphaned binding files when `.alef/` cannot say what the previous run wrote (#1487).
//!
//! `sweep_manifest_orphans` compares against gitignored manifests, so on a fresh clone a type that
//! left the generation set keeps its files. Committed state stands in for the manifest: a file is
//! removed only when all of these hold.
//!
//! - Before this run wrote anything it was under a language output root, committed with no
//!   pending change, and its `alef:hash:` matched its content: alef wrote it, nobody has edited
//!   it since the last commit, and git can restore it. The commit matters because a run re-stamps
//!   the files it finds, hand edits included.
//! - This run did not emit it.
//! - `alef verify` would call it orphaned: a fresh render of every stage does not contain it, and
//!   it is neither a create-once seed nor declared user-owned.
//!
//! Any incomplete input (crate filter, failed stage) removes nothing. ~keep

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::bin_cli::{helpers, verify_orphans};
use crate::cli::pipeline;
use crate::core::config::ResolvedCrateConfig;

/// The files that were eligible for removal when the run started.
pub(super) struct FreshOrphans {
    pristine: HashSet<PathBuf>,
    emitted: HashSet<PathBuf>,
}

impl FreshOrphans {
    /// Record the eligible files. Must run before the first write: the run re-stamps every alef
    /// file it finds, which would make a hand-edited one look unmodified.
    ///
    /// `all_crates_selected` is false under a crate filter, where another crate's files cannot be
    /// told from orphans.
    pub(super) fn snapshot(
        crates: &[&ResolvedCrateConfig],
        all_crates_selected: bool,
        base_dir: &Path,
    ) -> Result<Self> {
        let mut pristine = HashSet::new();
        if all_crates_selected {
            for config in crates {
                let languages = helpers::resolve_languages(config, None)?;
                for root in pipeline::generate_sweep_roots(&languages, false, config, base_dir) {
                    let (Some(tracked), Some(uncommitted)) = (
                        crate::cli::git::tracked_paths_under(&root),
                        crate::cli::git::uncommitted_paths_under(&root),
                    ) else {
                        continue;
                    };
                    let unmodified = pipeline::collect_alef_headered_paths(&root)
                        .into_iter()
                        .filter(|path| tracked.contains(path) && !uncommitted.contains(path) && is_unmodified(path));
                    pristine.extend(unmodified);
                }
            }
        }
        Ok(Self {
            pristine,
            emitted: HashSet::new(),
        })
    }

    /// Exclude the paths this run wrote or kept.
    pub(super) fn emitted(&mut self, paths: &HashSet<PathBuf>) {
        self.emitted.extend(paths.iter().cloned());
    }

    /// Delete the recorded files that no stage of any crate produces any more.
    pub(super) fn remove(self, crates: &[&ResolvedCrateConfig], config_path: &Path, base_dir: &Path) -> Result<()> {
        let candidates: HashSet<PathBuf> = self
            .pristine
            .difference(&self.emitted)
            .filter(|path| path.is_file())
            .cloned()
            .collect();
        // The fresh render below costs a second generation pass, so only pay it for candidates. ~keep
        if candidates.is_empty() {
            return Ok(());
        }
        let mut managed = HashSet::new();
        for config in crates {
            let languages = helpers::resolve_languages(config, None)?;
            let api = pipeline::extract(config, config_path, false)?;
            let (surface, failures, _) =
                helpers::collect_managed_surface(&languages, &api, config, config_path, base_dir)?;
            if !failures.is_empty() {
                tracing::warn!(
                    "[{}] orphaned files left in place: a generation stage failed, so what is still produced is unknown",
                    config.name
                );
                return Ok(());
            }
            managed.extend(surface.iter().map(|file| base_dir.join(&file.path)));
            managed.extend(verify_orphans::post_build_owned_paths(&languages, config, base_dir));
        }
        // Compared by canonical path: a configured output may reach a live file through `..`. ~keep
        let managed: HashSet<PathBuf> = managed.into_iter().map(canonical).collect();
        let declared = pipeline::declared_user_owned(base_dir)?;
        let orphaned: HashSet<String> = verify_orphans::find_orphaned_generated_files(base_dir, &managed, &declared)
            .into_iter()
            .collect();
        let mut removable: Vec<PathBuf> = candidates
            .into_iter()
            .filter(|path| {
                orphaned.contains(&path.display().to_string()) && !managed.contains(&canonical(path.clone()))
            })
            .collect();
        removable.sort();
        for path in removable {
            std::fs::remove_file(&path).with_context(|| format!("failed to remove orphan {}", path.display()))?;
            tracing::info!("Removed orphaned generated file: {}", path.display());
            if let Some(parent) = path.parent() {
                // Fails on a non-empty directory, which is the intent. ~keep
                let _ = std::fs::remove_dir(parent);
            }
        }
        Ok(())
    }
}

fn canonical(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

fn is_unmodified(path: &Path) -> bool {
    std::fs::read_to_string(path).is_ok_and(|content| {
        crate::core::hash::extract_hash(&content)
            .is_some_and(|hash| hash == crate::core::hash::compute_file_hash(&content))
    })
}
