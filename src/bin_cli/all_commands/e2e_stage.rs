//! `[e2e]` (and registry-mode test-apps) stage dispatch for `alef all`, split out of
//! `all_commands.rs` so the task #362 fix -- deferring a hard e2e codegen abort instead of
//! propagating it with `?` -- does not push that file over the 1,000-line
//! file-modularization cap.
//!
//! Both sub-stages below run inside their own immediately-invoked closure, so a fatal error
//! anywhere in either one (a malformed `[e2e.call(s)]` config, a bad fixtures directory, a
//! write or formatter failure) is captured here instead of propagating out of `handle` with
//! `?`. Bindings, stubs, public API and scaffold output for this crate are already written to
//! disk by the time this stage runs, and are stamped exactly once, at the very end of the
//! crate's iteration in `all_commands.rs`, by `finalize_hashes_sweeping` -- a `?` in this
//! stage that reached `handle`'s own `Result` used to skip that final stamp entirely, leaving
//! already-written, already-formatted binding output on disk with no `alef:hash:` line at
//! all: present, but invisible to `alef verify` and indistinguishable from hand-authored
//! content. See `E2eStageOutcome::error`'s doc comment for how the caller must fold this back
//! in. ~keep

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::cli::{cache, pipeline};
use crate::core::config::{E2eConfig, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use crate::e2e::codegen::rust::test_file::{resolve_function_name_for_call, resolve_module_for_call};
use crate::e2e::format::DeferredFormatting;

/// What this stage produced for one crate, folded back into `all_commands.rs`'s own
/// per-crate accumulators by its caller.
pub(crate) struct E2eStageOutcome {
    /// Files the `e2e` and `test-apps` sub-stages actually wrote this run (0 when both were
    /// cache hits or both failed before writing anything).
    pub e2e_count: usize,
    /// Whether either sub-stage wrote anything, for the caller's own `any_output_changed` gate.
    pub any_output_changed: bool,
    /// The first fatal error either sub-stage hit, if any -- a bad `[e2e.call(s)]` config, or
    /// a `?` out of either sub-stage's own closure (a malformed fixtures directory, a write or
    /// formatter failure). Distinct from a `generator_error` a single backend reports through
    /// its own `Result` tuple, which this function already survives internally the way it did
    /// before this wrapping existed.
    ///
    /// The caller must defer this into its own run-wide `e2e_stage_error`, exactly like it
    /// already defers `generator_error` -- never `?`/`return` it directly, or the whole point
    /// of this module (reaching the terminal format+stamp pass regardless) is lost again one
    /// call frame up. ~keep
    pub error: Option<anyhow::Error>,
}

/// Runs the `[e2e]` block's call validation, the `e2e` sub-stage and the registry-mode
/// `test-apps` sub-stage for one crate, deferring every fatal error into the returned
/// [`E2eStageOutcome::error`] instead of returning it with `?`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    resolved_cfg: &ResolvedCrateConfig,
    api: &ApiSurface,
    base_dir: &Path,
    config_path: &Path,
    config_toml: &str,
    sources_hash: &str,
    alef_toml_bytes: &[u8],
    clean: bool,
    strict: bool,
    refusals: &mut pipeline::WriteReport,
    current_gen_paths: &mut HashSet<PathBuf>,
    deferred_formatting: &mut Vec<DeferredFormatting>,
) -> E2eStageOutcome {
    let mut outcome = E2eStageOutcome {
        e2e_count: 0,
        any_output_changed: false,
        error: None,
    };
    let Some(e2e_config) = &resolved_cfg.e2e else {
        return outcome;
    };

    // A bad `[e2e.call(s)]` config used to `bail!` straight out of this crate's whole
    // iteration -- before either sub-stage below, and before this crate's terminal
    // format+stamp pass, ever ran -- same hazard as an e2e codegen or write failure. Deferred
    // and gated behind `calls_valid` instead, so an already-written, already-formatted
    // binding tree still gets stamped even when this crate's e2e config is broken. ~keep
    let calls_valid = validate_calls(resolved_cfg, api, e2e_config, &mut outcome.error);

    if !calls_valid {
        return outcome;
    }

    let fixtures_dir = std::path::Path::new(&e2e_config.fixtures);
    let fixture_hash = cache::hash_directory(fixtures_dir).unwrap_or_default();
    let ir_json = match serde_json::to_string(api) {
        Ok(json) => json,
        Err(error) => {
            record_error(resolved_cfg, &mut outcome.error, "e2e codegen", error.into());
            return outcome;
        }
    };

    // Both substages below render the same crate's fixtures, differing only in `dep_mode`,
    // which no e2e validator reads -- so the second recomputes a bit-identical diagnostic set.
    // One log between them reports each finding once per crate. ~keep
    let diagnostic_log = crate::e2e::diagnostic_log::DiagnosticLog::new();

    run_e2e_substage(
        resolved_cfg,
        api,
        e2e_config,
        base_dir,
        config_path,
        &ir_json,
        config_toml,
        sources_hash,
        alef_toml_bytes,
        &fixture_hash,
        clean,
        strict,
        refusals,
        current_gen_paths,
        deferred_formatting,
        &diagnostic_log,
        &mut outcome,
    );
    run_test_apps_substage(
        resolved_cfg,
        api,
        e2e_config,
        base_dir,
        config_path,
        &ir_json,
        config_toml,
        sources_hash,
        alef_toml_bytes,
        &fixture_hash,
        clean,
        strict,
        refusals,
        current_gen_paths,
        deferred_formatting,
        &diagnostic_log,
        &mut outcome,
    );

    outcome
}

/// Checks every configured call against the extracted API surface, recording each mismatch in
/// `slot`. `false` when any call failed.
fn validate_calls(
    resolved_cfg: &ResolvedCrateConfig,
    api: &ApiSurface,
    e2e_config: &E2eConfig,
    slot: &mut Option<anyhow::Error>,
) -> bool {
    let mut calls_valid = true;
    let all_calls =
        std::iter::once(("_default", &e2e_config.call)).chain(e2e_config.calls.iter().map(|(k, v)| (k.as_str(), v)));
    let owned_module = resolved_cfg.name.replace('-', "_");
    for (call_name, call_config) in all_calls {
        // Validate the import the Rust emitter writes, which a Rust override moves away from the
        // binding-facing `module`/`function`.
        let rust = call_config.overrides.get("rust");
        let has_rust_module = rust.is_some_and(|rust| rust.crate_name.is_some() || rust.module.is_some());
        let function_name = resolve_function_name_for_call(call_config);
        if function_name.is_empty() || (!has_rust_module && call_config.module.is_empty()) {
            continue;
        }
        let module = if has_rust_module {
            resolve_module_for_call(call_config, &owned_module)
        } else {
            call_config.module.clone()
        };
        let module_path = module.replace('-', "_");
        // Calls may deliberately target a binding-side fixture helper (for example
        // `native_merge_fixture`) rather than the extracted Rust crate. Only the crate's own
        // module tree is represented by `ApiSurface`; validating an external helper against it
        // rejects valid e2e configurations before generation starts.
        if module_path.split("::").next() != Some(owned_module.as_str()) {
            continue;
        }
        // Without a Rust override a submodule `module` is a binding path the emitter ignores.
        if !has_rust_module && module_path != owned_module {
            continue;
        }
        let function_name = &function_name;
        match crate::extract::validate_call_export(api, &module_path, function_name) {
            crate::extract::ExportValidation::Ok => {}
            crate::extract::ExportValidation::NotFound { function } => {
                calls_valid = false;
                record_error(
                    resolved_cfg,
                    slot,
                    "e2e call validation",
                    anyhow::anyhow!(
                        "e2e call '{call_name}': function '{function}' is not in the extracted API \
                         surface. Fix: declare it `pub` and list its source file in [[crate.sources]] \
                         or [[crate.source_crates]]."
                    ),
                );
            }
            crate::extract::ExportValidation::WrongPath {
                function,
                declared_module,
                actual_paths,
            } => {
                calls_valid = false;
                let paths = actual_paths.join(", ");
                record_error(
                    resolved_cfg,
                    slot,
                    "e2e call validation",
                    anyhow::anyhow!(
                        "e2e call '{call_name}': function '{function}' is not exported at module path \
                         '{declared_module}' -- codegen would emit `use {declared_module}::{function};`. \
                         Actual rust_path(s): {paths}. \
                         Fix: add `pub use <path>::{function};` at the crate root, or point `module` \
                         in [e2e.calls.{call_name}] at one of those paths."
                    ),
                );
            }
        }
    }
    calls_valid
}

/// Records `error` into `slot` if it is the first one this crate's e2e stage has hit, and logs
/// every later one under `label` so a second (or later) failure in the same run is never
/// silently dropped -- mirrors the run-wide `e2e_stage_error`/`docs_stage_error` pattern in
/// `all_commands.rs` at the per-crate scope this module owns. ~keep
fn record_error(
    resolved_cfg: &ResolvedCrateConfig,
    slot: &mut Option<anyhow::Error>,
    label: &str,
    error: anyhow::Error,
) {
    if slot.is_some() {
        tracing::error!("[{}] {label} failed: {error:#}", resolved_cfg.name);
    }
    slot.get_or_insert(error);
}

#[allow(clippy::too_many_arguments)]
fn run_e2e_substage(
    resolved_cfg: &ResolvedCrateConfig,
    api: &ApiSurface,
    e2e_config: &E2eConfig,
    base_dir: &Path,
    config_path: &Path,
    ir_json: &str,
    config_toml: &str,
    sources_hash: &str,
    alef_toml_bytes: &[u8],
    fixture_hash: &[u8],
    clean: bool,
    strict: bool,
    refusals: &mut pipeline::WriteReport,
    current_gen_paths: &mut HashSet<PathBuf>,
    deferred_formatting: &mut Vec<DeferredFormatting>,
    diagnostic_log: &crate::e2e::diagnostic_log::DiagnosticLog,
    outcome: &mut E2eStageOutcome,
) {
    let e2e_stage_hash = cache::compute_stage_hash(ir_json, "e2e", config_toml, fixture_hash);

    // Everything fallible in this sub-stage returns into this closure's own `Result` instead
    // of out of the whole crate iteration -- see this module's doc comment. The
    // `generator_error` handling inside is unchanged: it is a distinct, softer failure this
    // closure already knew how to survive before this wrapping existed. ~keep
    let stage_result: anyhow::Result<()> = (|| {
        if !clean && cache::is_stage_cached(&resolved_cfg.name, "e2e", &e2e_stage_hash) {
            tracing::info!("  [e2e] up to date (skipping)");
            let cached_paths = cache::read_stage_paths(&resolved_cfg.name, "e2e");
            deferred_formatting.extend(crate::e2e::format::run_formatters_for_cached_paths(
                &cached_paths,
                base_dir,
                e2e_config,
                strict,
            )?);
            let cached_path_set = cached_paths.iter().cloned().collect();
            pipeline::finalize_hashes(&cached_path_set, sources_hash, alef_toml_bytes)?;
            for path in cached_paths {
                current_gen_paths.insert(path);
            }
        } else {
            tracing::info!("Generating e2e test suites...");
            let previous_paths = cache::read_stage_paths(&resolved_cfg.name, "e2e");
            let (files, generator_error) = crate::e2e::generate_e2e_for_manifest(
                resolved_cfg,
                e2e_config,
                None,
                api,
                config_path,
                Some(diagnostic_log),
            )?;
            let e2e_report = pipeline::write_scaffold_files_report(&files, base_dir, true)?;
            refusals.absorb_unwritten(&e2e_report);
            outcome.e2e_count = e2e_report.changed_count();
            if outcome.e2e_count > 0 {
                outcome.any_output_changed = true;
            }
            let managed_files: Vec<_> = files
                .iter()
                .filter(|file| file.carries_alef_marker())
                .cloned()
                .collect();
            deferred_formatting.extend(crate::e2e::format::run_formatters(&managed_files, e2e_config, strict)?);

            let output_paths: Vec<PathBuf> = managed_files.iter().map(|f| base_dir.join(&f.path)).collect();
            let path_set: HashSet<PathBuf> = output_paths.iter().cloned().collect();

            // The one pre-`format_generated_reporting` stamp this loop keeps, and the only one
            // that is genuinely post-format: `run_formatters` immediately above is this
            // subtree's own formatting pass. ~keep
            pipeline::finalize_hashes(&path_set, sources_hash, alef_toml_bytes)?;

            // A generator failure here must not reach either line below -- see this module's
            // doc comment for the two-part hazard (cache poisoning that hides the failure next
            // run, and orphan-sweeping the last known-good backend output). Write, format and
            // hash finalisation above still ran unconditionally, so this run's partial output
            // still carries a provenance marker for the ownership guard. ~keep
            if let Some(error) = generator_error {
                record_error(resolved_cfg, &mut outcome.error, "e2e codegen", error);
            } else {
                let e2e_output_root = base_dir.join(e2e_config.effective_output());
                let sweep_roots = [e2e_output_root];
                pipeline::sweep_manifest_orphans(&previous_paths, &path_set, &sweep_roots, &[])?;
                let snippet_root = e2e_config
                    .snippets
                    .as_ref()
                    .map(|snippets| base_dir.join(&snippets.output));
                let mut prune_roots: Vec<std::path::PathBuf> = sweep_roots.to_vec();
                prune_roots.extend(snippet_root);
                let prune_root_refs: Vec<&Path> = prune_roots.iter().map(std::path::PathBuf::as_path).collect();
                // alef#885: a dropped fixture's output is swept; its ownership entry must go too. ~keep
                let pruned = cache::prune_absent_owned_paths(base_dir, &prune_root_refs)?;
                if pruned > 0 {
                    tracing::info!(
                        "Pruned {pruned} stale entr{} from the alef ownership record",
                        if pruned == 1 { "y" } else { "ies" }
                    );
                }
                cache::write_stage_hash(&resolved_cfg.name, "e2e", e2e_stage_hash.as_str(), &output_paths)?;
                cache::write_stage_seeds(&resolved_cfg.name, "e2e", &files, base_dir)?;
            }

            for path in output_paths {
                current_gen_paths.insert(path);
            }
        }
        Ok(())
    })();
    if let Err(error) = stage_result {
        record_error(resolved_cfg, &mut outcome.error, "e2e codegen", error);
    }
}

#[allow(clippy::too_many_arguments)]
fn run_test_apps_substage(
    resolved_cfg: &ResolvedCrateConfig,
    api: &ApiSurface,
    e2e_config: &E2eConfig,
    base_dir: &Path,
    config_path: &Path,
    ir_json: &str,
    config_toml: &str,
    sources_hash: &str,
    alef_toml_bytes: &[u8],
    fixture_hash: &[u8],
    clean: bool,
    strict: bool,
    refusals: &mut pipeline::WriteReport,
    current_gen_paths: &mut HashSet<PathBuf>,
    deferred_formatting: &mut Vec<DeferredFormatting>,
    diagnostic_log: &crate::e2e::diagnostic_log::DiagnosticLog,
    outcome: &mut E2eStageOutcome,
) {
    let test_apps_stage_hash = cache::compute_stage_hash(ir_json, "test-apps", config_toml, fixture_hash);

    // Same wrapping, same rationale, as `run_e2e_substage` above. ~keep
    let stage_result: anyhow::Result<()> = (|| {
        if !clean && cache::is_stage_cached(&resolved_cfg.name, "test-apps", &test_apps_stage_hash) {
            tracing::info!("  [test-apps] up to date (skipping)");
            let cached_paths = cache::read_stage_paths(&resolved_cfg.name, "test-apps");
            let mut registry_e2e_config = e2e_config.clone();
            registry_e2e_config.dep_mode = crate::core::config::e2e::DependencyMode::Registry;
            deferred_formatting.extend(crate::e2e::format::run_formatters_for_cached_paths(
                &cached_paths,
                base_dir,
                &registry_e2e_config,
                strict,
            )?);
            let cached_path_set = cached_paths.iter().cloned().collect();
            pipeline::finalize_hashes(&cached_path_set, sources_hash, alef_toml_bytes)?;
            for path in cached_paths {
                current_gen_paths.insert(path);
            }
        } else {
            tracing::info!("Generating registry-mode test apps...");
            let previous_paths = cache::read_stage_paths(&resolved_cfg.name, "test-apps");
            let mut registry_e2e_config = e2e_config.clone();
            registry_e2e_config.dep_mode = crate::core::config::e2e::DependencyMode::Registry;
            let registry_e2e_ref = &registry_e2e_config;

            let (files, generator_error) = crate::e2e::generate_e2e_for_manifest(
                resolved_cfg,
                registry_e2e_ref,
                None,
                api,
                config_path,
                Some(diagnostic_log),
            )?;
            let test_apps_report = pipeline::write_scaffold_files_report(&files, base_dir, true)?;
            refusals.absorb_unwritten(&test_apps_report);
            let test_apps_count = test_apps_report.changed_count();
            outcome.e2e_count += test_apps_count;
            if test_apps_count > 0 {
                outcome.any_output_changed = true;
            }
            let managed_files: Vec<_> = files
                .iter()
                .filter(|file| file.carries_alef_marker())
                .cloned()
                .collect();
            deferred_formatting.extend(crate::e2e::format::run_formatters(
                &managed_files,
                registry_e2e_ref,
                strict,
            )?);

            let output_paths: Vec<PathBuf> = managed_files.iter().map(|f| base_dir.join(&f.path)).collect();
            let path_set: HashSet<PathBuf> = output_paths.iter().cloned().collect();

            // Kept for the same reason as the `e2e` stage's stamp above: it follows that
            // subtree's own native formatting pass, not precedes it. ~keep
            pipeline::finalize_hashes(&path_set, sources_hash, alef_toml_bytes)?;

            // Same hazard, same gate, as the `e2e` stage above. ~keep
            if let Some(error) = generator_error {
                record_error(resolved_cfg, &mut outcome.error, "test-apps codegen", error);
            } else {
                let test_apps_root = base_dir.join(registry_e2e_ref.effective_output());
                pipeline::sweep_manifest_orphans(
                    &previous_paths,
                    &path_set,
                    std::slice::from_ref(&test_apps_root),
                    &[],
                )?;
                let pruned = cache::prune_absent_owned_paths(base_dir, &[test_apps_root.as_path()])?;
                if pruned > 0 {
                    tracing::info!(
                        "Pruned {pruned} stale entr{} from the alef ownership record",
                        if pruned == 1 { "y" } else { "ies" }
                    );
                }
                cache::write_stage_hash(
                    &resolved_cfg.name,
                    "test-apps",
                    test_apps_stage_hash.as_str(),
                    &output_paths,
                )?;
                cache::write_stage_seeds(&resolved_cfg.name, "test-apps", &files, base_dir)?;
            }

            for path in output_paths {
                current_gen_paths.insert(path);
            }
        }
        Ok(())
    })();
    if let Err(error) = stage_result {
        record_error(resolved_cfg, &mut outcome.error, "test-apps codegen", error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::e2e::{CallConfig, CallOverride};
    use crate::core::ir::FunctionDef;

    /// `write_annotation` is exported through a submodule only, as alef#1379 reports.
    fn surface() -> ApiSurface {
        ApiSurface {
            functions: vec![FunctionDef {
                name: "write_annotation".into(),
                rust_path: "sample_crate::geometry::write::write_annotation".into(),
                ..FunctionDef::default()
            }],
            ..ApiSurface::default()
        }
    }

    fn validate(module: &str, rust: Option<CallOverride>) -> (bool, Option<String>) {
        let mut call = CallConfig {
            function: "write_annotation".into(),
            module: module.into(),
            ..CallConfig::default()
        };
        if let Some(rust) = rust {
            call.overrides.insert("rust".into(), rust);
        }
        let config = ResolvedCrateConfig {
            name: "sample-crate".into(),
            ..ResolvedCrateConfig::default()
        };
        let mut error = None;
        let valid = validate_calls(
            &config,
            &surface(),
            &E2eConfig {
                call,
                ..E2eConfig::default()
            },
            &mut error,
        );
        (valid, error.map(|error| error.to_string()))
    }

    fn module_override(module: &str) -> Option<CallOverride> {
        Some(CallOverride {
            module: Some(module.into()),
            ..CallOverride::default()
        })
    }

    #[test]
    fn a_rust_module_override_is_validated_instead_of_the_binding_module() {
        for base in ["sample_crate", "sample_binding", ""] {
            let outcome = validate(base, module_override("sample_crate::geometry::write"));
            assert_eq!(outcome, (true, None), "base module `{base}`");
        }
        let renamed = Some(CallOverride {
            crate_name: Some("sample_crate::geometry::write".into()),
            ..CallOverride::default()
        });
        assert_eq!(validate("sample_crate", renamed), (true, None));
    }

    #[test]
    fn a_rust_module_override_naming_the_wrong_path_is_rejected() {
        for base in ["sample_crate", "sample_binding"] {
            let (valid, error) = validate(base, module_override("sample_crate::geometry"));
            assert!(!valid, "base module `{base}`");
            let error = error.expect("an error is recorded");
            assert!(
                error.contains("use sample_crate::geometry::write_annotation;"),
                "{error}"
            );
        }
    }

    #[test]
    fn a_rust_function_override_is_the_function_validated() {
        let renamed = |function: &str| {
            Some(CallOverride {
                module: Some("sample_crate::geometry::write".into()),
                function: Some(function.into()),
                ..CallOverride::default()
            })
        };
        assert_eq!(validate("sample_crate", renamed("write_annotation")), (true, None));
        assert!(!validate("sample_crate", renamed("missing")).0);
    }

    #[test]
    fn binding_only_helpers_and_external_modules_are_not_validated() {
        assert_eq!(validate("sample_helpers", None), (true, None));
        assert_eq!(validate("sample_crate", module_override("helper_crate")), (true, None));
        assert_eq!(
            validate("sample_crate", module_override("sample_crate_helpers")),
            (true, None)
        );
    }
}
