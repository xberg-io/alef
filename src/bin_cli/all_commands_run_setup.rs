//! Pre-flight and cross-cutting helper functions for `alef all`'s `handle`, split out of
//! `all_commands.rs` for the file-modularization cap: version resolution/sync before the run,
//! deferred-formatting reporting, snippet-validation refusal correlation, and the
//! create-once overwrite policy.

use anyhow::{Context as _, Result};
use std::path::PathBuf;

use crate::cli::pipeline;

/// Surface formatting steps that did not run: registry-mode dependency resolution deferred
/// to a post-publish pass, and formatters whose executable is absent.
///
/// Deliberately not an error, and deliberately routed through the same reporter the
/// standalone stage commands use (`e2e::format::warn_deferred`) rather than classifying the
/// entries a second time here -- this copy used to blame every entry, including a missing
/// formatter, on an unpublished version. Registry-mode manifests pin the version the current
/// run produces, so those steps cannot succeed until that version is published; failing here
/// would mean every release run fails on a precondition required to be false at that moment.
/// Local-mode e2e, which is what actually gates correctness, still hard-fails on any
/// formatter error. ~keep
pub(crate) fn report_deferred_formatting(crate_name: &str, deferred: &[crate::e2e::format::DeferredFormatting]) {
    crate::e2e::format::warn_deferred_for_crate(crate_name, deferred);
}

/// Honour `--skip-frb` by adding the codegen to `ALEF_SKIP_COMMANDS`.
pub(crate) fn skip_frb_codegen(skip_frb: bool) {
    if !skip_frb {
        return;
    }
    let existing = std::env::var("ALEF_SKIP_COMMANDS").unwrap_or_default();
    let updated = if existing.is_empty() {
        "flutter_rust_bridge_codegen".to_string()
    } else {
        format!("{existing},flutter_rust_bridge_codegen")
    };
    // SAFETY: single-threaded CLI dispatch; no concurrent env access here.
    unsafe { std::env::set_var("ALEF_SKIP_COMMANDS", updated) };
}

/// Paths this run's ownership guard refused to write that fall inside the crate's
/// configured `docs.snippets` roots (`dirs`, `inline_dirs`, minus `exclude`).
///
/// Mirrors the directory-level inclusion/exclusion `docs::build_snippet_context` applies
/// before `discover_snippets` walks disk -- not a re-implementation of snippet discovery
/// itself, just enough to tell whether a refusal earlier in this run landed inside the
/// tree that `generate_docs_stage`'s snippet validation later reads back off disk. A
/// non-empty result means that validation -- pass or fail -- was graded against bytes
/// this run never wrote, which is invisible unless something correlates the two. ~keep
pub(crate) fn refused_snippet_dir_paths(
    refused_paths: &std::collections::BTreeSet<PathBuf>,
    config: &crate::core::config::ResolvedCrateConfig,
    base_dir: &std::path::Path,
) -> Vec<PathBuf> {
    let Some(snippet_cfg) = config.docs.as_ref().and_then(|docs| docs.snippets.as_ref()) else {
        return Vec::new();
    };
    let snippet_dirs: Vec<PathBuf> = snippet_cfg
        .dirs
        .iter()
        .chain(&snippet_cfg.inline_dirs)
        .map(|dir| base_dir.join(dir))
        .collect();
    if snippet_dirs.is_empty() {
        return Vec::new();
    }
    let excluded: Vec<PathBuf> = snippet_cfg.exclude.iter().map(|dir| base_dir.join(dir)).collect();
    refused_paths
        .iter()
        .filter(|path| snippet_dirs.iter().any(|dir| path.starts_with(dir)))
        .filter(|path| !excluded.iter().any(|prefix| path.starts_with(prefix)))
        .cloned()
        .collect()
}

pub(crate) fn sync_registry_versions_before_all(
    config_path: &std::path::Path,
    configs: &[&crate::core::config::ResolvedCrateConfig],
) -> Result<bool> {
    let mut versions = std::collections::BTreeSet::new();
    for config in configs {
        let version = config.resolved_version().with_context(|| {
            format!(
                "could not resolve version for crate `{}` from {}",
                config.name, config.version_from
            )
        })?;
        versions.insert(version);
    }
    anyhow::ensure!(
        versions.len() <= 1,
        "alef all cannot synchronize one registry config from multiple crate versions: {}",
        versions.iter().cloned().collect::<Vec<_>>().join(", ")
    );
    let Some(version) = versions.into_iter().next() else {
        return Ok(false);
    };
    pipeline::sync_registry_package_versions(config_path, &version)
}

/// The `overwrite` argument `alef all`'s create-once-bearing write stages hand to
/// [`pipeline::write_scaffold_files_report`].
///
/// `clean` is taken and deliberately does not participate. Until this function existed the
/// scaffold and docs stages passed `clean` straight through, which made one flag mean two
/// unrelated things: "ignore cached IR" and "disable the create-only branch that leaves a
/// pre-existing unmarked file alone". Only the second one destroys work — a hand-grown
/// `composer.json` becomes alef's placeholder — and nothing about wanting a cache-cold rerun
/// implies wanting that. The parameter stays in the signature so the separation is an
/// executable fact with a test behind it rather than an absence a later edit can silently
/// undo by reaching for the `clean` that is already in scope at both call sites. ~keep
pub(crate) fn create_once_overwrite(clean: bool, clobber_create_once_seeds: bool) -> bool {
    let _ = clean;
    clobber_create_once_seeds
}

/// Last run's per-language binding ownership, read from the dedicated `all-bindings-{lang}
/// -ownership` stage manifest -- extracted out of `handle`'s main loop purely for the
/// file-modularization cap on `all_commands.rs` (alef #465), no behaviour change.
///
/// See the call site in `handle` for why this has to be read from that specific manifest and
/// not from `<lang>.manifest`: `pipeline::generate` unconditionally overwrites the latter for
/// every language it regenerates, so a "previous" read of it after that call would already be
/// reading this run's own output. ~keep
pub(crate) fn previous_binding_ownership(
    languages: &[crate::core::config::Language],
    crate_name: &str,
) -> std::collections::HashMap<crate::core::config::Language, Vec<PathBuf>> {
    languages
        .iter()
        .map(|language| {
            (
                *language,
                crate::cli::cache::read_stage_paths(crate_name, &format!("all-bindings-{language}-ownership")),
            )
        })
        .collect()
}

/// Drop ownership entries whose file is gone under `roots` (plus the crate's e2e output roots).
///
/// alef#885: a dropped fixture or language has its output swept, but its `.alef-ownership.toml`
/// entry survived every later generate and verify. Kept here so `all_commands.rs` stays under the
/// file-modularization cap and the identical repair can be called from more than one stage.
pub(crate) fn prune_stale_ownership(
    resolved_cfg: &crate::core::config::ResolvedCrateConfig,
    base_dir: &std::path::Path,
    roots: &[PathBuf],
) {
    let mut prune_roots = roots.to_vec();
    if let Some(e2e) = &resolved_cfg.e2e {
        prune_roots.push(base_dir.join(e2e.effective_output()));
        prune_roots.push(base_dir.join(&e2e.registry.output));
        if let Some(snippets) = &e2e.snippets {
            prune_roots.push(base_dir.join(&snippets.output));
        }
    }
    let refs: Vec<&std::path::Path> = prune_roots.iter().map(PathBuf::as_path).collect();
    match crate::cli::cache::prune_absent_owned_paths(base_dir, &refs) {
        Ok(0) => {}
        Ok(pruned) => tracing::info!(
            "Pruned {pruned} stale entr{} from the alef ownership record",
            if pruned == 1 { "y" } else { "ies" }
        ),
        Err(error) => tracing::warn!("Could not prune stale ownership entries: {error}"),
    }
}

/// Honor `alef all --clean`'s promise across commands by clearing the shared generation cache.
///
/// Bypassing this run's cache reads was never enough: the entries it leaves behind are read by
/// the next subcommand (`alef stubs` after `alef generate --clean` was the reported case), and an
/// entry written by an older build then answers "up to date" for the new one.
pub(crate) fn clear_cache_on_clean(clean: bool) -> Result<()> {
    if clean {
        crate::cli::cache::clear_generation_cache()?;
    }
    Ok(())
}
