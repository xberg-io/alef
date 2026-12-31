//! Removes orphaned binding files when `.alef/` cannot say what the previous run wrote (#1487).
//!
//! `sweep_manifest_orphans` compares against gitignored manifests, so on a fresh clone a type that
//! left the generation set keeps its files. The committed output record stands in for them
//! (ADR 0042): a file is removed only when all of these hold.
//!
//! - The record lists its path: alef wrote a file there. A copy elsewhere is never listed.
//! - Before this run wrote anything it was under a configured language's output root, committed
//!   with no pending change, and byte-for-byte what the record says alef left there.
//! - This run did not emit it, and `alef verify` would call it orphaned: a fresh render of every
//!   stage does not contain it, and it is neither a create-once seed nor declared user-owned.
//!
//! Any incomplete input removes nothing: a crate filter, a failed stage, or a recorded extension
//! this binary has not registered. ~keep

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result};

use crate::bin_cli::{helpers, verify_orphans};
use crate::cli::cache::outputs_record::{self, OutputRecord};
use crate::cli::pipeline;
use crate::core::config::{Language, ResolvedCrateConfig};

/// The record and the removable files as they stood when the run started.
pub(super) struct FreshOrphans {
    record: OutputRecord,
    roots: Vec<PathBuf>,
    before: HashMap<PathBuf, Before>,
    pristine: HashSet<PathBuf>,
    emitted: HashSet<PathBuf>,
    edited: HashSet<PathBuf>,
    all_crates_selected: bool,
}

/// An alef file as it stood when the run started.
struct Before {
    content: String,
    body: String,
    stamp_valid: bool,
}

impl FreshOrphans {
    /// Must run before the first write, so that "unmodified" describes the checkout.
    ///
    /// `all_crates_selected` is false under a crate filter, where another crate's files cannot be
    /// told from orphans.
    pub(super) fn snapshot(
        crates: &[&ResolvedCrateConfig],
        all_crates_selected: bool,
        base_dir: &Path,
    ) -> Result<Self> {
        let record = outputs_record::read(base_dir)?;
        let mut roots = BTreeSet::new();
        let mut edited = HashSet::new();
        for config in crates {
            roots.extend(output_roots(config, base_dir)?);
            let languages = helpers::resolve_languages(config, None)?;
            let stamped = pipeline::generate_sweep_roots(&languages, false, config, base_dir);
            edited.extend(pipeline::edited_since_stamped(&stamped));
        }
        let mut before = HashMap::new();
        let mut pristine = HashSet::new();
        for root in &roots {
            let files = pipeline::collect_alef_headered_paths(root);
            before.extend(
                files
                    .iter()
                    .filter_map(|path| Some((path.clone(), Before::read(path)?))),
            );
            let (Some(tracked), Some(uncommitted)) = (
                crate::cli::git::tracked_paths_under(root),
                crate::cli::git::uncommitted_paths_under(root),
            ) else {
                continue;
            };
            let removable = files.into_iter().filter(|path| {
                let recorded = relative_key(base_dir, path).and_then(|key| record.outputs.get(&key));
                tracked.contains(path)
                    && !uncommitted.contains(path)
                    && recorded.is_some_and(|hash| before.get(path).is_some_and(|file| &file.content == hash))
            });
            pristine.extend(removable);
        }
        Ok(Self {
            record,
            roots: roots.into_iter().collect(),
            before,
            pristine,
            emitted: HashSet::new(),
            edited,
            all_crates_selected,
        })
    }

    /// The files that were already edited, which the terminal stamp must leave alone.
    pub(super) fn edited(&self) -> &HashSet<PathBuf> {
        &self.edited
    }

    /// Note the paths this run wrote or kept.
    pub(super) fn emitted(&mut self, paths: &HashSet<PathBuf>) {
        self.emitted.extend(paths.iter().cloned());
    }

    /// Delete the recorded files that nothing produces any more, then update the record.
    pub(super) fn finish(
        self,
        crates: &[&ResolvedCrateConfig],
        config_path: &Path,
        base_dir: &Path,
        refused: &BTreeSet<PathBuf>,
        stages_succeeded: bool,
    ) -> Result<()> {
        let registered: BTreeSet<String> = crate::with_extensions(|extensions| {
            extensions
                .iter()
                .map(|extension| extension.name().to_string())
                .collect()
        });
        if stages_succeeded && self.all_crates_selected {
            let missing: Vec<&str> = self
                .record
                .extensions
                .difference(&registered)
                .map(String::as_str)
                .collect();
            if missing.is_empty() {
                self.remove(crates, config_path, base_dir)?;
            } else {
                tracing::warn!(
                    "orphaned files left in place: {} lists extension(s) this binary has not registered: {}",
                    outputs_record::OUTPUT_RECORD,
                    missing.join(", ")
                );
            }
        }
        self.update_record(base_dir, registered, refused)
    }

    fn remove(&self, crates: &[&ResolvedCrateConfig], config_path: &Path, base_dir: &Path) -> Result<()> {
        let candidates: Vec<&PathBuf> = self
            .pristine
            .difference(&self.emitted)
            .filter(|path| path.is_file())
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
        let mut removable: Vec<&PathBuf> = candidates
            .into_iter()
            .filter(|path| orphaned.contains(&path.display().to_string()))
            .filter(|path| !managed.contains(&canonical((*path).clone())))
            .collect();
        removable.sort();
        for path in removable {
            std::fs::remove_file(path).with_context(|| format!("failed to remove orphan {}", path.display()))?;
            tracing::info!("Removed orphaned generated file: {}", path.display());
            if let Some(parent) = path.parent() {
                // Fails on a non-empty directory, which is the intent. ~keep
                let _ = std::fs::remove_dir(parent);
            }
        }
        Ok(())
    }

    /// Hash this run's marked outputs, and forget the ones that are gone. A path an ownership guard
    /// refused was not written by alef, and a git-ignored one is absent from other checkouts. Every
    /// other entry keeps its hash, so an edited file stays unlike it.
    fn update_record(
        mut self,
        base_dir: &Path,
        registered: BTreeSet<String>,
        refused: &BTreeSet<PathBuf>,
    ) -> Result<()> {
        let refused: HashSet<PathBuf> = refused.iter().map(|path| base_dir.join(path)).collect();
        let visible = crate::cli::git::IgnoreFilter::for_root(base_dir);
        for path in &self.emitted {
            if !self.roots.iter().any(|root| path.starts_with(root)) || refused.contains(path) || !visible.allows(path)
            {
                continue;
            }
            let (Some(key), Ok(content)) = (relative_key(base_dir, path), std::fs::read_to_string(path)) else {
                continue;
            };
            if crate::core::hash::content_has_alef_marker(&content) && self.is_alef_content(path, &key, &content) {
                let hash = outputs_record::content_hash(content.as_bytes());
                self.record.outputs.insert(key, hash);
            }
        }
        self.record.outputs.retain(|key, _| base_dir.join(key).is_file());
        self.record.extensions.extend(registered);
        outputs_record::write(base_dir, &self.record)
    }

    /// Whether an emitted file's content is alef's to record. A run keeps some files without
    /// writing them (a cached language, a create-once seed), and those may hold a hand edit: one
    /// this run left unchanged counts only if it matched its entry, or, having none, its stamp.
    fn is_alef_content(&self, path: &Path, key: &str, content: &str) -> bool {
        self.before.get(path).is_none_or(|before| {
            before.body != crate::core::hash::compute_file_hash(content)
                || self
                    .record
                    .outputs
                    .get(key)
                    .map_or(before.stamp_valid, |recorded| recorded == &before.content)
        })
    }
}

impl Before {
    fn read(path: &Path) -> Option<Self> {
        let text = std::fs::read_to_string(path).ok()?;
        let body = crate::core::hash::compute_file_hash(&text);
        Some(Self {
            content: outputs_record::content_hash(text.as_bytes()),
            stamp_valid: crate::core::hash::extract_hash(&text).is_some_and(|hash| hash == body),
            body,
        })
    }
}

/// The output roots of the crate's configured languages only. `generate_sweep_roots` adds the
/// wasm and TypeScript package roots whatever is configured.
fn output_roots(config: &ResolvedCrateConfig, base_dir: &Path) -> Result<Vec<PathBuf>> {
    let languages = helpers::resolve_languages(config, None)?;
    let mut roots = pipeline::generate_sweep_roots(&languages, true, config, base_dir);
    if languages.contains(&Language::Wasm) {
        roots.push(base_dir.join("packages/wasm"));
    }
    if languages.contains(&Language::Wasm) || languages.contains(&Language::Node) {
        roots.push(base_dir.join("packages/typescript"));
    }
    Ok(roots)
}

fn relative_key(base_dir: &Path, path: &Path) -> Option<String> {
    let relative = path.strip_prefix(base_dir).ok()?;
    let parts: Option<Vec<&str>> = relative.components().map(|part| part.as_os_str().to_str()).collect();
    Some(parts?.join("/"))
}

fn canonical(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}
