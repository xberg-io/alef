mod owner;
mod scope;
mod stamp_gate;

pub(crate) use owner::{FormattingOwner, PolyCoverage, formatting_owner, push_poly_format_excludes};
pub(crate) use scope::{languages_owning_changed_paths, unowned_changed_paths};
pub(crate) use stamp_gate::generated_tree_needs_formatting;
pub use stamp_gate::unstamp_before_formatting;

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::e2e::format::DeferredFormatting;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use tracing::{debug, warn};

/// Reason recorded when a formatting step could not run because its executable is not
/// installed on this machine.
///
/// Written out verbatim rather than shared, because `e2e::format`'s constant of the same
/// name is private to that module and [`DeferredFormatting::is_missing_toolchain`]
/// classifies by exact string equality. An approximate copy would file every skipped
/// package formatter under the reporter's "waiting for a publish" heading -- the precise
/// false-heading bug that reporter's own split exists to prevent -- so
/// `a_recorded_skip_is_classified_as_a_missing_toolchain` fails the moment the two
/// spellings drift apart. ~keep
const MISSING_TOOLCHAIN_REASON: &str = "the formatter's executable is not installed on this machine; generation \
                                        continued so the run still reaches finalisation. Install the toolchain, or \
                                        re-run with --strict to make this fatal";

/// Scope recorded for a formatter that shapes the generated package tree as a whole
/// (`poly fmt`, `cargo fmt --all`, the workspace-wide `cargo sort`) rather than one
/// language's output. Per-language residuals record their own language instead.
const PACKAGE_TREE_SCOPE: &str = "packages";

/// Reason recorded when `poly fmt` was present and started but failed, so the generated
/// packages were left unformatted. Unlike [`MISSING_TOOLCHAIN_REASON`] this is always fatal:
/// a formatter that cannot run on this checkout (an older `poly` reading a newer `poly.lock`,
/// a broken config) means the written output is not what `alef verify` will expect, and
/// carrying on only commits unformatted files (alef#934). ~keep
const FORMATTER_FAILED_REASON: &str = "the formatter ran and failed, so the generated output was written unformatted";

/// One pass of [`format_generated`]: how it resolves executable presence, and every step
/// it had to skip because that executable was absent.
///
/// Skips used to be a fire-and-forget `warn!` at each site, which made them invisible to
/// the caller and therefore impossible for `--strict` to escalate -- the shipped bindings
/// under `packages/<lang>` were the one formatting surface `--strict` did not actually
/// guard. Recording them as the same [`DeferredFormatting`] the e2e stage already emits
/// gives both surfaces one record type and one policy.
///
/// The probe is injectable so that policy is tested against a controlled toolchain rather
/// than whatever the host running the suite happens to have installed. ~keep
struct FormatPass<'probe> {
    is_available: &'probe dyn Fn(&str) -> bool,
    skipped: Vec<DeferredFormatting>,
}

impl<'probe> FormatPass<'probe> {
    fn new(is_available: &'probe dyn Fn(&str) -> bool) -> Self {
        Self {
            is_available,
            skipped: Vec::new(),
        }
    }

    fn available(&self, tool: &str) -> bool {
        (self.is_available)(tool)
    }

    /// Record that `step` did not run because `tool` is not installed. The tool name goes
    /// into the step text because the reason field is a fixed literal -- it is what makes
    /// the record classifiable -- and an operator still has to be told which binary to
    /// install when a step names more than one (`cargo fmt --all` needs both `cargo` and
    /// `rustfmt`). ~keep
    fn record_missing(&mut self, scope: &str, tool: &str, step: &str) {
        self.skipped.push(DeferredFormatting {
            language: scope.to_owned(),
            step: format!("{step} (missing: {tool})"),
            reason: MISSING_TOOLCHAIN_REASON.to_owned(),
        });
    }
}

/// Report the skips recorded in a pass. A failed formatter was already warned about, with its
/// error, where it failed, and [`escalate_missing_toolchains`] turns it into the run's error,
/// so it must not be re-filed under the reporter's missing-toolchain or unpublished headings. ~keep
fn warn_skipped(skipped: &[DeferredFormatting]) {
    let reportable: Vec<DeferredFormatting> = skipped
        .iter()
        .filter(|entry| entry.reason != FORMATTER_FAILED_REASON)
        .cloned()
        .collect();
    crate::e2e::format::warn_deferred(&reportable);
}

impl FormatPass<'_> {
    fn record_failed(&mut self, scope: &str, step: &str, error: &anyhow::Error) {
        self.skipped.push(DeferredFormatting {
            language: scope.to_owned(),
            step: format!("{step} ({error:#})"),
            reason: FORMATTER_FAILED_REASON.to_owned(),
        });
    }
}

/// One residual formatter invocation poly cannot perform (project-wide tools that
/// don't fit poly's per-file model): `cargo sort`, `mix format`, `dotnet format`.
#[derive(Debug)]
struct ResidualStep {
    command: String,
    args: Vec<String>,
    work_dir: PathBuf,
}

/// A code formatter that shapes generated output and must be present for a run.
#[derive(Clone, Copy)]
struct RequiredFormatter {
    tool: &'static str,
    install_hint: &'static str,
}

/// The formatters whose presence is required for deterministic generation of
/// `languages`.
///
/// `rustfmt` and `poly` are always required: every binding emits a Rust glue
/// crate that rustfmt reflows, and poly formats each language's emitted package.
/// `cargo-sort` is required only when a language whose residual pass runs
/// `cargo sort` is generated (wasm, ffi, ruby, elixir, r). `mix` is required only
/// when Elixir is generated: poly's own pass excludes `.ex`/`.exs` files (see
/// [`owner::POLY_EXCLUDE_GLOBS`]) because its pure-Rust Elixir formatter misindents
/// them, so `mix format` is the sole formatter for that output and its absence
/// must not pass unnoticed. `zig` is required for Zig because its native formatter
/// is the authority for generated Zig source and build files. ~keep
fn required_formatters(languages: &[Language]) -> Vec<RequiredFormatter> {
    let mut required = vec![
        RequiredFormatter {
            tool: "rustfmt",
            install_hint: "rustup component add rustfmt",
        },
        RequiredFormatter {
            tool: "poly",
            install_hint: "install polylint (`poly`) and put it on PATH",
        },
    ];
    let needs_cargo_sort = languages.iter().any(|language| {
        matches!(
            language,
            Language::Wasm | Language::Ffi | Language::Ruby | Language::Elixir | Language::R
        )
    });
    if needs_cargo_sort {
        required.push(RequiredFormatter {
            tool: "cargo-sort",
            install_hint: "cargo install cargo-sort",
        });
    }
    if languages.contains(&Language::Elixir) {
        required.push(RequiredFormatter {
            tool: "mix",
            install_hint: "install Elixir (https://elixir-lang.org/install.html); `mix` ships with it",
        });
    }
    if languages.contains(&Language::Zig) {
        required.push(RequiredFormatter {
            tool: "zig",
            install_hint: "install Zig (https://ziglang.org/download/) and put it on PATH",
        });
    }
    if languages.contains(&Language::Dart) {
        required.push(RequiredFormatter {
            tool: "dart",
            install_hint: "install Dart (https://dart.dev/get-dart) and put it on PATH",
        });
    }
    required
}

/// Warn (never fail) when a formatter that shapes generated output is missing
/// from PATH, including Zig's native formatter when Zig is generated. ~keep
///
/// alef always applies formatting when the tools are present — poly in
/// particular formats through `poly fmt` whenever it is on PATH and the pass is
/// skipped otherwise. A missing formatter (`rustfmt`, `poly`, `cargo-sort`, or
/// `mix`) can leave output un(der)-formatted and host-dependent, which may trip
/// the freshness check (#184); rather than abort generation, warn and name each
/// missing tool and how to install it so the operator can restore deterministic
/// output. `mix` in particular has no fallback: unlike the other residuals it is
/// the *sole* formatter for `.ex`/`.exs` output (poly is deliberately excluded,
/// see [`owner::POLY_EXCLUDE_GLOBS`]), so a missing `mix` means generated Elixir
/// source is left completely unformatted, not merely under-formatted.
pub fn warn_missing_formatters(languages: &[Language]) {
    let missing: Vec<RequiredFormatter> = required_formatters(languages)
        .into_iter()
        .filter(|formatter| !is_tool_available(formatter.tool))
        .collect();
    if missing.is_empty() {
        return;
    }
    let details = missing
        .iter()
        .map(|formatter| format!("  - {}: {}", formatter.tool, formatter.install_hint))
        .collect::<Vec<_>>()
        .join("\n");
    warn!(
        "code formatter(s) not found on PATH; generated output may be un(der)-formatted and \
         host-dependent (#184). Install to restore deterministic formatting:\n{details}"
    );
}

/// Run language-native formatters on emitted packages after generation.
///
/// Formatting is always delegated to the `poly` (polylint) CLI. On a full regen
/// (`only_languages = None`, the `alef all` path) this converges to a fixed point:
/// see [`converge_full_regen_formatting`]. On a partial regen (a single language's
/// files changed) a single `poly fmt --fix` pass runs over the changed language's
/// package directory, followed by that language's residual native pass for the
/// project-wide tools poly cannot wrap (wasm/ruby/elixir/R native crate sort, plus
/// `mix format` for Elixir's `.ex`/`.exs` source — poly is excluded from those,
/// see [`owner::POLY_EXCLUDE_GLOBS`]).
///
/// Best-effort for a missing `poly` binary or residual tool, which is logged as a warning. A
/// `poly fmt` that runs and fails is fatal through the `*_reporting` entry points (alef#934);
/// this one, which discards the pass record, only warns.
///
/// Callers that expose a `--strict` flag must use [`format_generated_reporting`] instead:
/// this entry point discards the skip records, which is exactly how the shipped bindings
/// ended up being the one formatting surface `--strict` did not guard.
pub fn format_generated(config: &ResolvedCrateConfig, base_dir: &Path, only_languages: Option<&HashSet<Language>>) {
    let skipped = run_format_pass(config, base_dir, only_languages, &[], &is_tool_available);
    warn_skipped(&skipped);
}

/// [`format_generated`], returning every step that could not run because its executable is
/// absent, and failing the run when `strict` asks for it.
///
/// This is the strict-aware entry point every command with a `--strict` flag calls, so
/// `alef generate --strict` and `alef all --strict` give the same answer to the same
/// question. `--strict` is deliberately not the default: `poly`, `rustfmt`, `cargo-sort`
/// and `mix` are host toolchains a contributor may legitimately lack, and making a missing
/// one fatal by default breaks every fresh clone. The sanctioned shape is warn + record,
/// with `--strict` escalating -- identical to the e2e formatter's own contract, down to
/// the record type. ~keep
pub fn format_generated_reporting(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    only_languages: Option<&HashSet<Language>>,
    strict: bool,
) -> anyhow::Result<Vec<DeferredFormatting>> {
    format_generated_reporting_with(config, base_dir, only_languages, strict, &is_tool_available)
}

/// [`format_generated_reporting`], additionally handing poly `extra_paths` directly -- files a
/// partial regen wrote that [`poly_paths`]' per-language scoping cannot reach on its own (see
/// [`unowned_changed_paths`]). A no-op when `extra_paths` is empty, so this is safe to call with
/// the same arguments [`format_generated_reporting`] would have received. ~keep
pub(crate) fn format_generated_reporting_with_extra_paths(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    only_languages: Option<&HashSet<Language>>,
    extra_paths: &[PathBuf],
    strict: bool,
) -> anyhow::Result<Vec<DeferredFormatting>> {
    let skipped = run_format_pass(config, base_dir, only_languages, extra_paths, &is_tool_available);
    warn_skipped(&skipped);
    escalate_missing_toolchains(skipped, strict)
}

/// Format exactly `paths` with poly and nothing else -- the pass for a crate that owns a closed set
/// of outputs (a components-only crate). Unlike [`format_generated_reporting`] it never walks
/// `base_dir`, so a hand-written file alef did not write (a `CHANGELOG.md`, a stray `.rs`) is never
/// reformatted. Paths that no longer exist are dropped. ~keep
pub(crate) fn format_owned_paths_reporting(
    base_dir: &Path,
    paths: &std::collections::BTreeSet<PathBuf>,
    strict: bool,
) -> anyhow::Result<Vec<DeferredFormatting>> {
    format_owned_paths_with(
        base_dir,
        paths,
        strict,
        &is_tool_available,
        &poly_format_strict,
        &poly_paths_dry_run,
    )
}

/// Testable seam for [`format_owned_paths_reporting`]. Runs poly over exactly the owned `paths`
/// until they are clean (bounded by [`MAX_POLY_FMT_PASSES`]), so a non-idempotent engine settles
/// to the same fixed point `alef verify` computes. ~keep
fn format_owned_paths_with(
    base_dir: &Path,
    paths: &std::collections::BTreeSet<PathBuf>,
    strict: bool,
    is_available: &dyn Fn(&str) -> bool,
    run_poly: &dyn Fn(&[PathBuf], &Path) -> anyhow::Result<()>,
    paths_dry_run: &dyn Fn(&[PathBuf], &Path) -> PolyDryRun,
) -> anyhow::Result<Vec<DeferredFormatting>> {
    let mut pass = FormatPass::new(is_available);
    let existing: Vec<PathBuf> = paths.iter().filter(|path| path.is_file()).cloned().collect();
    // Nothing to format: skip the loop so poly is never run, and never probed with no target (which
    // it reads as the working directory).
    if !existing.is_empty() {
        converge_poly_format(&existing, base_dir, &mut pass, run_poly, &|dir| {
            paths_dry_run(&existing, dir)
        });
    }
    warn_skipped(&pass.skipped);
    escalate_missing_toolchains(pass.skipped, strict)
}

/// A poly dry run over exactly `paths`.
fn poly_paths_dry_run(paths: &[PathBuf], base_dir: &Path) -> PolyDryRun {
    let mut args = vec!["fmt".to_owned()];
    args.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
    push_poly_format_excludes(&mut args);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_poly_dry_run(&arg_refs, base_dir)
}

/// Testable seam for [`format_generated_reporting`]: resolves executable presence through
/// `is_available` instead of PATH, so the `--strict` escalation is provable without
/// depending on which formatters the host running the suite happens to have. ~keep
pub(crate) fn format_generated_reporting_with(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    only_languages: Option<&HashSet<Language>>,
    strict: bool,
    is_available: &dyn Fn(&str) -> bool,
) -> anyhow::Result<Vec<DeferredFormatting>> {
    let skipped = run_format_pass(config, base_dir, only_languages, &[], is_available);
    warn_skipped(&skipped);
    escalate_missing_toolchains(skipped, strict)
}

/// The single `--strict` policy shared by both formatting surfaces: a formatter that is
/// merely absent is survived by default and fatal under `strict`. A formatter that RAN and
/// rejected the code is not represented here at all -- that already fails regardless.
fn escalate_missing_toolchains(
    skipped: Vec<DeferredFormatting>,
    strict: bool,
) -> anyhow::Result<Vec<DeferredFormatting>> {
    let failed: Vec<String> = skipped
        .iter()
        .filter(|entry| entry.reason == FORMATTER_FAILED_REASON)
        .map(|entry| format!("[{}] {}", entry.language, entry.step))
        .collect();
    if !failed.is_empty() {
        anyhow::bail!(
            "{} formatting step(s) failed, so the generated packages are NOT formatted and `alef verify` \
             cannot pass: {}",
            failed.len(),
            failed.join("; ")
        );
    }
    let missing: Vec<String> = skipped
        .iter()
        .filter(|entry| entry.is_missing_toolchain())
        .map(|entry| format!("[{}] {}", entry.language, entry.step))
        .collect();
    if !strict || missing.is_empty() {
        return Ok(skipped);
    }
    anyhow::bail!(
        "--strict: {} formatting step(s) could not run because their executable is not installed, so the \
         generated packages are NOT formatted: {}",
        missing.len(),
        missing.join("; ")
    )
}

fn run_format_pass(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    only_languages: Option<&HashSet<Language>>,
    extra_paths: &[PathBuf],
    is_available: &dyn Fn(&str) -> bool,
) -> Vec<DeferredFormatting> {
    let mut pass = FormatPass::new(is_available);
    // `None` (full regen, the `alef all` path) always runs the whole-tree convergence pass
    // below, formatting every generated package under `base_dir` regardless of `only_languages`.
    // The `Some(_)` (partial regen) branch below is what tells `poly_paths` which package
    // directories to format -- see its own comment for why `poly_langs` is derived from `only`
    // directly rather than from a `files` list. ~keep
    match only_languages {
        None => {
            converge_full_regen(base_dir, &mut pass);
            for language in [Language::Zig, Language::Dart] {
                if config.targets(language) {
                    let label = language.to_string().to_lowercase();
                    for step in language_residuals(config, language, base_dir) {
                        run_residual(&step, &label, &mut pass);
                    }
                }
            }
        }
        // `poly_langs` comes directly from the caller's `only` set, not from which languages
        // happen to be keys in `files`. It used to be `files.iter().filter(|lang|
        // only.contains(lang))` -- an intersection that silently dropped a language `only`
        // named but `files` had no entry for at all. A post-build step that writes straight to
        // disk (Swift's `MaterializeSwiftBridge` for `RustBridgeC.h`) is exactly that case on a
        // run where nothing else regenerated: the caller adds the language to `only` precisely
        // because that post-build output still needs formatting, but `files` (bindings + stubs)
        // has no entry for it at all, so the old intersection produced an empty `poly_langs` and
        // returned before ever calling `poly_paths` -- the caller's `only` decision was
        // silently discarded and the post-build output shipped never formatted. `only` is
        // already the caller's complete, authoritative answer to "what needs formatting this
        // run"; re-deriving it from `files` a second time can only narrow it incorrectly, never
        // usefully. ~keep
        Some(only) => {
            let poly_langs: Vec<Language> = only.iter().copied().collect();
            // `extra_paths` (workspace-root scaffold files no language owns, see
            // `unowned_changed_paths`) must still reach poly even when `poly_langs` is empty --
            // a scaffold-only write can leave `changed_languages` empty while still needing a
            // format pass, so this can't early-return before appending them. ~keep
            if poly_langs.is_empty() && extra_paths.is_empty() {
                return pass.skipped;
            }
            // ~keep A partial regen formats from `base_dir`, exactly like the full-regen pass
            // above, rather than from `poly_paths`' per-language directories. poly matches its
            // `[discovery] exclude` with gitignore semantics RELATIVE TO THE ROOT IT IS GIVEN:
            // handed `crates/<name>-node` directly, the config's `crates/*-node/**` no longer
            // matches, so poly reformats files the repo's own config excludes it from. The
            // reader (`format_drift::PolyCoverage`) probes from `base_dir`, where the exclude
            // does match, and so reports every such file as permanent drift. Formatting from
            // `base_dir` keeps the writer's notion of poly's coverage equal to the reader's:
            // poly's config, not a hand-picked directory list, decides what it touches.
            let mut paths = vec![base_dir.to_path_buf()];
            paths.extend(extra_paths.iter().filter(|path| path.exists()).cloned());
            converge_poly_format(&paths, base_dir, &mut pass, &poly_format_strict, &poly_fmt_dry_run);
            for &lang in &poly_langs {
                let lang_str = lang.to_string().to_lowercase();
                for step in language_residuals(config, lang, base_dir) {
                    run_residual(&step, &lang_str, &mut pass);
                }
            }
        }
    }
    pass.skipped
}

/// Maximum `poly fmt --fix` passes attempted while converging a full regen.
///
/// Some poly-bundled engines (`.cs`, `.java`, `.json` today) are not single-pass
/// idempotent on freshly generated output: a first `poly fmt --fix` pass can still
/// leave `poly fmt --check` reporting drift. Looping converges them so a full
/// regen is committable without a manual cleanup pass downstream (see #184-style
/// freshness-check failures).
pub(crate) const MAX_POLY_FMT_PASSES: u32 = 3;

/// Self-cleaning full-regen formatting pass, used on the `alef all` path
/// (`only_languages = None`).
///
/// Loops `poly fmt --fix <base_dir>` to a fixed point (detected via `poly fmt
/// --check`, bounded by [`MAX_POLY_FMT_PASSES`]), folding a workspace-wide
/// `cargo fmt --all` and a workspace-wide `cargo sort -n -w` into *every* pass of
/// the same loop. Running them inside the loop — rather than once, after —
/// means that if either tool disagrees with poly's own formatting, the next
/// pass's `poly fmt --fix`/`--check` observes and reconciles the drift instead of
/// leaving the tree dirty.
///
/// This replaces the old per-language cargo-sort residuals on a full regen: those
/// only covered the language whose crate directory they targeted (and the
/// workspace-wide `-w` variant ran only when the ffi target was generated),
/// leaving other generated crates (python, node, php, swift, dart, …) unsorted —
/// exactly the gap that trips poly's own workspace-wide cargo-sort check
/// downstream. A single `cargo sort -n -w` at the repo root covers every crate in
/// the workspace regardless of which languages this run generated.
///
/// `.ex`/`.exs` output is handled outside this loop entirely: poly's own pass
/// excludes them (see [`owner::POLY_EXCLUDE_GLOBS`]), so [`run_elixir_mix_format`]
/// runs once, after the loop settles, regardless of whether poly converged --
/// the two concerns are independent and neither blocks the other.
///
/// Best-effort throughout: a missing `poly`, `cargo`, `rustfmt`, `cargo-sort`, or
/// `mix` is a warning, never a failure, and generation is never aborted.
pub(crate) fn converge_full_regen_formatting(base_dir: &Path) {
    let mut pass = FormatPass::new(&is_tool_available);
    converge_full_regen(base_dir, &mut pass);
    warn_skipped(&pass.skipped);
}

pub(crate) fn format_language_residual(config: &ResolvedCrateConfig, language: Language, base_dir: &Path) {
    let mut pass = FormatPass::new(&is_tool_available);
    let label = language.to_string().to_lowercase();
    for step in language_residuals(config, language, base_dir) {
        run_residual(&step, &label, &mut pass);
    }
    warn_skipped(&pass.skipped);
}

/// [`converge_full_regen_formatting`]'s body, recording absent executables into `pass`
/// instead of dropping them into a `warn!` no caller can see.
fn converge_full_regen(base_dir: &Path, pass: &mut FormatPass<'_>) {
    let poly_present = pass.available("poly");
    if !poly_present {
        pass.record_missing(PACKAGE_TREE_SCOPE, "poly", POLY_FMT_STEP);
    }
    let root = vec![base_dir.to_path_buf()];

    for _iteration in 1..=MAX_POLY_FMT_PASSES {
        if poly_present && !poly_format_pass(&root, base_dir, pass) {
            run_elixir_mix_format(base_dir, pass);
            return;
        }
        run_cargo_fmt(base_dir, pass);
        run_workspace_cargo_sort(base_dir, pass);

        if !poly_present || poly_fmt_is_clean(base_dir) {
            run_elixir_mix_format(base_dir, pass);
            return;
        }
    }
    warn!(
        "poly fmt did not converge after {MAX_POLY_FMT_PASSES} passes (non-fatal); generated \
         output may have residual formatting drift"
    );
    run_elixir_mix_format(base_dir, pass);
}

/// Check a `poly fmt <base_dir>` dry run for a clean (already-formatted) tree. Used
/// only to detect convergence inside [`converge_full_regen_formatting`]'s loop.
///
/// Excludes the same Elixir globs as [`poly_format`] (see
/// [`owner::POLY_EXCLUDE_GLOBS`]): without this, the check would judge
/// `mix format`'s correct output by poly's own (incompatible) Elixir formatting
/// opinion and never report clean, spinning the convergence loop to its cap on
/// every full regen that generates Elixir.
///
/// Deliberately without `--fix-generated`, unlike [`stamp_gate::generated_tree_needs_formatting`]:
/// this runs *inside* the format pass, after `unstamp_before_formatting` has already cleared the
/// stamp from everything this run is allowed to reformat. Adding the flag here would make the loop
/// spin on stamped files the paired `poly fmt --fix` is not touching, and never report clean. ~keep
fn poly_fmt_is_clean(base_dir: &Path) -> bool {
    poly_fmt_dry_run(base_dir) == PolyDryRun::Clean
}

fn poly_fmt_dry_run(base_dir: &Path) -> PolyDryRun {
    let args = poly_fmt_is_clean_args(base_dir);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run_poly_dry_run(&arg_refs, base_dir)
}

fn poly_fmt_is_clean_args(base_dir: &Path) -> Vec<String> {
    let mut args = poly_dry_run_args(&[], base_dir);
    push_poly_format_excludes(&mut args);
    args
}

/// Run `cargo fmt --all` at the workspace root, when `cargo`, `rustfmt`, and a
/// root `Cargo.toml` are all present. Folded into
/// [`converge_full_regen_formatting`]'s loop rather than run once afterward, so a
/// later `poly fmt` pass reconciles anything cargo fmt changes that poly's own
/// per-file rustfmt invocation did not already produce. Best-effort: a missing
/// root `Cargo.toml` is a debug/skip (not every generated tree is a cargo
/// workspace); a missing tool is a warning/skip; a non-zero exit is a warning.
fn run_cargo_fmt(base_dir: &Path, pass: &mut FormatPass<'_>) {
    if !base_dir.join("Cargo.toml").exists() {
        debug!(
            "no root Cargo.toml at {}, skipping workspace cargo fmt",
            base_dir.display()
        );
        return;
    }
    for tool in ["cargo", "rustfmt"] {
        if !pass.available(tool) {
            pass.record_missing(PACKAGE_TREE_SCOPE, tool, CARGO_FMT_STEP);
            return;
        }
    }
    match run_formatter("cargo", &["fmt", "--all"], base_dir) {
        Ok(()) => debug!("cargo fmt --all ok"),
        Err(e) => warn!("cargo fmt --all failed (non-fatal): {e}"),
    }
}

/// Run `cargo sort -n -w` once at the workspace root, covering every crate in the
/// workspace regardless of which languages this run generated. See
/// [`converge_full_regen_formatting`] for why this replaces the per-language
/// residuals on a full regen. The `-n` flag skips cargo-sort's own post-sort
/// formatting pass (which would otherwise fight poly's TOML formatter over
/// whitespace/quote style); it does not affect table or dependency ordering, so
/// it does not change what poly's bundled cargo-sort check accepts as sorted.
/// Best-effort: a missing root `Cargo.toml` is a debug/skip; a missing
/// `cargo-sort` binary is a warning/skip; a non-zero exit is a warning.
fn run_workspace_cargo_sort(base_dir: &Path, pass: &mut FormatPass<'_>) {
    if !base_dir.join("Cargo.toml").exists() {
        debug!(
            "no root Cargo.toml at {}, skipping workspace cargo sort",
            base_dir.display()
        );
        return;
    }
    if !pass.available("cargo-sort") {
        pass.record_missing(PACKAGE_TREE_SCOPE, "cargo-sort", CARGO_SORT_STEP);
        return;
    }
    match run_formatter("cargo", &["sort", "-n", "-w"], base_dir) {
        Ok(()) => debug!("cargo sort -n -w ok"),
        Err(e) => warn!("cargo sort -n -w failed (non-fatal): {e}"),
    }
}

/// Run `poly lint <base_dir>`. Propagates failure — a non-zero exit is an error.
///
/// Unlike the best-effort formatting steps in this module (each one tool among several,
/// individually skippable and escalated only under `--strict`), `poly` is the entire
/// implementation of `alef lint` -- there is no partial coverage to fall back to when it is
/// missing. Warning and returning `Ok(())` here used to report a clean lint pass for a run
/// that checked nothing, with no `--strict` equivalent available to catch it (unlike `alef
/// generate`/`alef all`, which do escalate a missing `poly` under `--strict`). ~keep
pub fn poly_lint(base_dir: &Path) -> anyhow::Result<()> {
    poly_lint_with(base_dir, &is_tool_available)
}

/// Testable seam for [`poly_lint`]: resolves `poly`'s presence through `is_available` instead
/// of PATH, the same seam [`format_generated_reporting_with`] uses, so the missing-`poly` bail
/// is provable without depending on whether the host running the suite happens to have `poly`
/// installed. ~keep
pub(crate) fn poly_lint_with(base_dir: &Path, is_available: &dyn Fn(&str) -> bool) -> anyhow::Result<()> {
    if !is_available("poly") {
        anyhow::bail!("poly not found on PATH; \"alef lint\" has nothing else to run -- install poly to lint");
    }
    let path_str = base_dir.to_string_lossy().into_owned();
    let arg_refs: Vec<&str> = vec!["lint", &path_str];
    match run_formatter("poly", &arg_refs, base_dir) {
        Ok(()) => {
            debug!("poly lint ok");
            Ok(())
        }
        Err(e) => Err(anyhow::anyhow!("poly lint failed: {e}")),
    }
}

// The poly `--exclude` globs and their rationale now live in `owner`, the single declaration
// this pass and `alef verify`'s drift check both read -- see that module's doc for why
// `.ex`/`.exs` and `.cs` are excluded, and for the alef#478 defect that having two answers to
// "what formats this path" produced. `push_poly_format_excludes` is re-exported above. ~keep

/// Format `paths` by invoking the `poly` CLI (`poly fmt --fix`), rewriting changed
/// files in place. `config_start` is poly's working directory; it walks up from
/// there for `poly.toml`. Best-effort: a missing `poly` binary or a non-zero exit
/// is logged and never propagated (matching the per-language formatter contract).
///
/// Excludes `.ex`/`.exs` (see [`owner::POLY_EXCLUDE_GLOBS`]) so `mix format`
/// remains their sole formatter.
///
/// Executable permission bits are snapshotted before the pass and restored after:
/// poly rewrites changed files via atomic rename, which resets the mode to `0644`
/// and silently strips the exec bit from every generated shebang script it
/// reformats (`run_tests.php`, `download_ffi.sh`, `mvnw`, `gradlew`, …) — which
/// poly's own `file-safety` lint then rejects on the next commit.
pub(crate) fn poly_format(paths: &[PathBuf], config_start: &Path) {
    let mut pass = FormatPass::new(&is_tool_available);
    poly_format_pass(paths, config_start, &mut pass);
    warn_skipped(&pass.skipped);
}

/// [`poly_format`] recording an absent `poly` into `pass`.
///
/// Checked here rather than left to [`poly_format_strict`]'s own bail because that bail
/// cannot tell an absent executable from poly running and rejecting the code, and only the
/// first of those is something `--strict` should let an operator escalate separately. ~keep
fn poly_format_pass(paths: &[PathBuf], config_start: &Path, pass: &mut FormatPass<'_>) -> bool {
    poly_format_pass_with(paths, config_start, pass, &poly_format_strict)
}

/// Run `poly fmt --fix` over `paths` until the tree is clean, at most [`MAX_POLY_FMT_PASSES`]
/// times: the partial-regen counterpart of [`converge_full_regen`]'s loop. A single pass leaves
/// the bundled non-idempotent engines (`.java`, `.cs`, `.json`) in an intermediate state, while
/// `alef verify` formats to a fixed point, so a lone `alef generate` pass would be reported as
/// drift (alef#934). Stops at once when poly is absent or fails; that is already recorded. ~keep
fn converge_poly_format(
    paths: &[PathBuf],
    config_start: &Path,
    pass: &mut FormatPass<'_>,
    run_poly: &dyn Fn(&[PathBuf], &Path) -> anyhow::Result<()>,
    dry_run: &dyn Fn(&Path) -> PolyDryRun,
) {
    // Nothing exists to format, so there is nothing to converge: the dry run would spawn poly in a
    // missing working directory, and that ENOENT would be recorded as a failed formatter.
    if !config_start.is_dir() || !paths.iter().any(|path| path.exists()) {
        return;
    }
    for _iteration in 1..=MAX_POLY_FMT_PASSES {
        let skipped_before = pass.skipped.len();
        if !poly_format_pass_with(paths, config_start, pass, run_poly) || pass.skipped.len() != skipped_before {
            return;
        }
        match dry_run(config_start) {
            PolyDryRun::Clean => return,
            PolyDryRun::WouldChange => {}
            PolyDryRun::Failed => {
                let error = anyhow::anyhow!("the `poly fmt` dry run that checks for convergence failed");
                warn!("{error:#}");
                pass.record_failed(PACKAGE_TREE_SCOPE, POLY_FMT_STEP, &error);
                return;
            }
        }
    }
    warn!(
        "poly fmt did not converge after {MAX_POLY_FMT_PASSES} passes (non-fatal); generated \
         output may have residual formatting drift"
    );
}

/// [`poly_format_pass`] with the poly invocation injected, so the failure policy is provable
/// without a poly binary. Returns `false` when poly ran and failed; that failure is recorded
/// into `pass` and escalated by [`escalate_missing_toolchains`]. ~keep
fn poly_format_pass_with(
    paths: &[PathBuf],
    config_start: &Path,
    pass: &mut FormatPass<'_>,
    run_poly: &dyn Fn(&[PathBuf], &Path) -> anyhow::Result<()>,
) -> bool {
    // A target that does not exist yet (a partial regen over a package directory nothing has
    // generated) has nothing to format. Without this filter poly's spawn fails with ENOENT on the
    // missing working directory, which is indistinguishable from a missing `poly` binary.
    let existing: Vec<PathBuf> = paths.iter().filter(|path| path.exists()).cloned().collect();
    if existing.is_empty() || !config_start.is_dir() {
        return true;
    }
    if !pass.available("poly") {
        pass.record_missing(PACKAGE_TREE_SCOPE, "poly", POLY_FMT_STEP);
        return true;
    }
    // A first failure may be transient (poly refuses a file that changed while it was being
    // processed), so a failed run is retried once before it is recorded. A missing executable
    // is not retried. ~keep
    let mut outcome = run_poly(&existing, config_start);
    if outcome.as_ref().is_err_and(|error| !is_not_found(error)) {
        warn!("poly fmt failed, retrying once: {:#}", outcome.as_ref().unwrap_err());
        outcome = run_poly(&existing, config_start);
    }
    if let Err(error) = outcome {
        // The working directory exists, so a spawn ENOENT means the `poly` executable itself is
        // gone (removed between the PATH probe and the run): that is a missing toolchain, fatal
        // only under --strict, not a formatter that ran and failed.
        if is_not_found(&error) {
            warn!("poly executable not found: {error:#}");
            pass.record_missing(PACKAGE_TREE_SCOPE, "poly", POLY_FMT_STEP);
            return true;
        }
        warn!("poly fmt failed: {error:#}");
        pass.record_failed(PACKAGE_TREE_SCOPE, POLY_FMT_STEP, &error);
        return false;
    }
    true
}

fn is_not_found(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<std::io::Error>()
        .is_some_and(|io| io.kind() == std::io::ErrorKind::NotFound)
}

/// Step names recorded when a whole-tree formatter is skipped for want of its executable.
const POLY_FMT_STEP: &str = "poly fmt --fix";
const CARGO_FMT_STEP: &str = "cargo fmt --all";
const CARGO_SORT_STEP: &str = "cargo sort -n -w";

pub(crate) fn poly_format_strict(paths: &[PathBuf], config_start: &Path) -> anyhow::Result<()> {
    poly_format_strict_with_discovery(paths, config_start, false)
}

/// Format verifier staging copies even when their synthetic paths match repository exclusions.
/// This is only safe after ownership was established against each real output path; normal writes
/// must continue respecting the consumer's exclusions. ~keep
pub(crate) fn poly_format_strict_including_excluded(paths: &[PathBuf], config_start: &Path) -> anyhow::Result<()> {
    poly_format_strict_with_discovery(paths, config_start, true)
}

fn poly_format_strict_with_discovery(
    paths: &[PathBuf],
    config_start: &Path,
    include_excluded: bool,
) -> anyhow::Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    if !is_tool_available("poly") {
        anyhow::bail!("poly not found on PATH; generated output cannot be formatted");
    }
    let executable_modes = snapshot_executable_modes(paths);
    let mut args: Vec<String> = vec!["fmt".to_owned(), "--fix".to_owned()];
    if include_excluded {
        args.push("--include-excluded".to_owned());
    }
    args.extend(paths.iter().map(|path| path.to_string_lossy().into_owned()));
    push_poly_format_excludes(&mut args);
    let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = run_poly_formatter(&arg_refs, config_start);
    restore_executable_modes(&executable_modes);
    match result? {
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

/// Run `poly fmt --fix`. `Some` carries poly's account of the exclusion when a path named in
/// `args` was excluded by configuration: poly then exits 0 without having checked it. ~keep
fn run_poly_formatter(args: &[&str], work_dir: &Path) -> anyhow::Result<Option<String>> {
    let output = Command::new("poly").args(args).current_dir(work_dir).output()?;
    if poly_format_exit_code_is_success(output.status.code()) && !poly_format_output_reports_failure(&output.stderr) {
        return Ok(poly_excluded_path_rule(&output.stdout));
    }
    Err(formatter_failure(&output))
}

fn poly_excluded_path_rule(stdout: &[u8]) -> Option<String> {
    let stdout = String::from_utf8_lossy(stdout);
    if !stdout.contains("named on the command line matched exclusions") {
        return None;
    }
    let rule = stdout.lines().find(|line| line.trim_start().starts_with("excluded by"));
    Some(rule.map_or("excluded by configuration", str::trim).to_owned())
}

fn poly_format_exit_code_is_success(exit_code: Option<i32>) -> bool {
    matches!(exit_code, Some(0 | 1))
}

fn poly_format_output_reports_failure(stderr: &[u8]) -> bool {
    String::from_utf8_lossy(stderr).contains("format failed:")
}

/// Directory names the executable-mode snapshot never descends into. They hold
/// dependency caches and build output — never alef-generated scripts — and
/// walking them on a repo-root pass costs far more than the whole format run.
#[cfg(unix)]
const EXEC_SNAPSHOT_SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    ".venv",
    "venv",
    "vendor",
    "deps",
    "_build",
    "build",
    ".build",
    "zig-out",
    "dist",
    "__pycache__",
    ".gradle",
    ".dart_tool",
    ".zig-cache",
    ".cache",
];

/// Mode bits granting execute permission to owner, group, or other.
#[cfg(unix)]
const EXECUTE_BITS: u32 = 0o111;

/// Record the mode of every regular file under `paths` that is currently
/// executable, so [`restore_executable_modes`] can put back exactly what was
/// there if `poly fmt` drops it.
#[cfg(unix)]
fn snapshot_executable_modes(paths: &[PathBuf]) -> Vec<(PathBuf, u32)> {
    // walkdir 3 returns its own `Permissions` from `DirEntry::metadata`, so its extension trait
    // provides `mode`, not std's. ~keep
    use walkdir::os::unix::PermissionsExt as _;
    let mut snapshot = Vec::new();
    for root in paths {
        let walker = walkdir::WalkDir::new(root).into_iter().filter_entry(|entry| {
            !entry.file_type().is_dir()
                || entry
                    .file_name()
                    .to_str()
                    .is_none_or(|name| !EXEC_SNAPSHOT_SKIP_DIRS.contains(&name))
        });
        for entry in walker.filter_map(Result::ok) {
            if !entry.file_type().is_file() {
                continue;
            }
            let Ok(metadata) = entry.metadata() else { continue };
            let mode = metadata.permissions().mode();
            if mode & EXECUTE_BITS != 0 {
                snapshot.push((entry.into_path(), mode));
            }
        }
    }
    snapshot
}

/// Re-apply each recorded mode whose execute bits the formatter dropped.
#[cfg(unix)]
fn restore_executable_modes(snapshot: &[(PathBuf, u32)]) {
    use std::os::unix::fs::PermissionsExt as _;
    for (path, mode) in snapshot {
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        if metadata.permissions().mode() & EXECUTE_BITS == mode & EXECUTE_BITS {
            continue;
        }
        match std::fs::set_permissions(path, std::fs::Permissions::from_mode(*mode)) {
            Ok(()) => debug!("restored exec bit on {}", path.display()),
            Err(e) => warn!("failed to restore exec bit on {}: {e}", path.display()),
        }
    }
}

#[cfg(not(unix))]
fn snapshot_executable_modes(_paths: &[PathBuf]) -> Vec<(PathBuf, u32)> {
    Vec::new()
}

#[cfg(not(unix))]
fn restore_executable_modes(_snapshot: &[(PathBuf, u32)]) {}

/// Best-effort wiring of poly's git-hook shims (`poly hooks install`) into the
/// generated repo. This installs the pre-commit + commit-msg stages declared in
/// the scaffolded `poly.toml` `[hooks]` section — polylint, polyfmt, file_safety,
/// the `cargo` builtin (clippy / cargo-sort / machete / deny), and the
/// conventional-commit `commit` hook — so every generated repository lints,
/// formats, and validates on commit without any per-repo manual setup.
///
/// No-op when `poly` is absent from PATH or `base_dir` is not a git repository.
/// Idempotent — `poly hooks install` re-writes the same shims, so it is safe to
/// run on every scaffold pass. Never aborts generation.
pub(crate) fn install_poly_hooks(base_dir: &Path) {
    if !base_dir.join(".git").exists() {
        debug!(
            "not a git repository at {}, skipping poly hooks install",
            base_dir.display()
        );
        return;
    }
    if !is_tool_available("poly") {
        warn!("poly not found on PATH (skipping poly hooks install)");
        return;
    }
    match run_formatter("poly", &["hooks", "install"], base_dir) {
        Ok(()) => debug!("poly hooks install ok"),
        Err(e) => warn!("poly hooks install failed (non-fatal): {e}"),
    }
}

/// Build the residual formatter steps for a language — the project-wide tools
/// poly cannot wrap because it works per-file, not per-crate/per-project.
///
/// Most languages' only residual is `cargo sort -n` for binding crates whose
/// `Cargo.toml` is excluded from the root workspace (and therefore from poly's
/// pass) — a dependency-ordering tool (not a formatter) that ships with cargo and
/// is always present in alef's build environment. C# has no residual: it is
/// formatted entirely by poly's deterministic pure-Rust tier-2 tier.
///
/// Zig runs `zig fmt` over its generated source tree and build file because poly's
/// generic pass does not guarantee Zig's canonical layout. Elixir has two residual concerns: the `cargo sort` for
/// its out-of-workspace native NIF crate, *and* `mix format` for its `.ex`/`.exs`
/// source. Poly's own Elixir engine is excluded from formatting those files at
/// all (see [`owner::POLY_EXCLUDE_GLOBS`]) because it misindents constructs `mix
/// format` emits correctly and then reports its own corrupted output as
/// `--check`-clean — so unlike every other language here, Elixir has no
/// poly-formatted fallback and a missing `mix` (flagged loudly by
/// [`required_formatters`]) leaves its source completely unformatted, not merely
/// under-formatted. The `mix deps.get` step primes `.formatter.exs`'s
/// `import_deps: [:rustler]` (the scaffolded Elixir `.formatter.exs` imports
/// rustler's formatter rules), which requires the dependency to be fetched into
/// `deps/` before `mix format` can resolve it.
fn language_residuals(config: &ResolvedCrateConfig, lang: Language, base_dir: &Path) -> Vec<ResidualStep> {
    match lang {
        Language::Dart => dart_format_roots(config, base_dir)
            .into_iter()
            .filter(|root| root.is_dir())
            .map(|work_dir| ResidualStep {
                command: "dart".to_owned(),
                args: vec!["format".to_owned(), ".".to_owned()],
                work_dir,
            })
            .collect(),
        Language::Zig => zig_format_steps(config, base_dir),
        Language::Wasm => {
            let crate_dir = config
                .output_for("wasm")
                .map(resolve_crate_dir)
                .unwrap_or_else(|| Path::new("crates").join(format!("{}-wasm", config.name)));
            let crate_dir_str = crate_dir.to_string_lossy().into_owned().replace('\\', "/");
            vec![cargo_sort(vec![crate_dir_str], base_dir.to_path_buf())]
        }
        Language::Ffi => vec![cargo_sort(vec!["-w".to_owned()], base_dir.to_path_buf())],
        Language::Ruby => {
            // `ruby_native_ext_name`, not `ruby_gem_name`: the extension directory the
            // scaffold actually creates (`ext/{core_crate_dir}_rb/native`) does not track a
            // configured `gem_name` override -- see that method's doc comment for the
            // consumer-reproduced bug this fixes. ~keep
            let ext_name = config.ruby_native_ext_name();
            let native_subdir = format!("ext/{ext_name}/native");
            vec![cargo_sort(vec![native_subdir], base_dir.join("packages/ruby"))]
        }
        Language::Elixir => {
            let app_name = config.elixir_app_name();
            let native_subdir = format!("native/{app_name}_nif");
            let elixir_dir = base_dir.join("packages/elixir");
            vec![
                cargo_sort(vec![native_subdir], elixir_dir.clone()),
                mix_deps_get(elixir_dir.clone()),
                mix_format(elixir_dir),
            ]
        }
        Language::R => vec![cargo_sort(
            vec!["packages/r/src/rust".to_owned()],
            base_dir.to_path_buf(),
        )],
        _ => vec![],
    }
}

fn dart_format_roots(config: &ResolvedCrateConfig, base_dir: &Path) -> Vec<PathBuf> {
    let mut roots = vec![base_dir.join(config.package_dir(Language::Dart))];
    if let Some(e2e) = &config.e2e {
        roots.push(base_dir.join(&e2e.output).join("dart"));
        roots.push(base_dir.join(&e2e.registry.output).join("dart"));
    }
    roots
}

fn zig_format_steps(config: &ResolvedCrateConfig, base_dir: &Path) -> Vec<ResidualStep> {
    zig_format_roots(config, base_dir)
        .into_iter()
        .filter_map(zig_format_step)
        .collect()
}

fn zig_format_step(work_dir: PathBuf) -> Option<ResidualStep> {
    let mut args = vec!["fmt".to_owned()];
    if work_dir.join("src").is_dir() {
        args.push("src".to_owned());
    }
    if work_dir.join("build.zig").is_file() {
        args.push("build.zig".to_owned());
    }
    if args.len() == 1 {
        return None;
    }
    Some(ResidualStep {
        command: "zig".to_owned(),
        args,
        work_dir,
    })
}

fn zig_format_roots(config: &ResolvedCrateConfig, base_dir: &Path) -> Vec<PathBuf> {
    let package_root = base_dir.join(config.package_dir(Language::Zig));
    let mut roots = vec![package_root.clone()];
    if let Some(output) = config.output_for("zig") {
        let source_root =
            base_dir.join(crate::core::config::OutputLayout::from_output_dir(&output.to_string_lossy()).root);
        if source_root != package_root {
            roots.push(source_root);
        }
    }
    roots
}

/// Construct a `cargo sort -n` residual step. The `-n` flag preserves single-line
/// array formatting, preventing cargo-sort from expanding dependency arrays that
/// alef emits on one line for readability.
fn cargo_sort(mut sort_args: Vec<String>, work_dir: PathBuf) -> ResidualStep {
    let mut args = vec!["sort".to_owned(), "-n".to_owned()];
    args.append(&mut sort_args);
    ResidualStep {
        command: "cargo".to_owned(),
        args,
        work_dir,
    }
}

/// Construct a `mix deps.get` residual step. `.formatter.exs`'s
/// `import_deps: [:rustler]` requires the `rustler` dependency to be fetched into
/// `deps/` before `mix format` can resolve it, so this primes the dependency on
/// every pass rather than assuming a prior `mix deps.get` already ran. Runs
/// through the same best-effort [`run_residual`] as every other step: a network
/// failure here (offline, registry down) is a warning, not an abort, and
/// [`mix_format`] is still attempted afterward — its own failure (e.g. the import
/// dependency genuinely missing) is reported separately, never silently.
fn mix_deps_get(work_dir: PathBuf) -> ResidualStep {
    ResidualStep {
        command: "mix".to_owned(),
        args: vec!["deps.get".to_owned()],
        work_dir,
    }
}

/// Construct a `mix format` residual step — the sole formatter for `.ex`/`.exs`
/// output (poly's own pass excludes them, see [`owner::POLY_EXCLUDE_GLOBS`]).
fn mix_format(work_dir: PathBuf) -> ResidualStep {
    ResidualStep {
        command: "mix".to_owned(),
        args: vec!["format".to_owned()],
        work_dir,
    }
}

/// Run `mix deps.get` then `mix format` over the generated `packages/elixir`
/// package, if one exists at `base_dir`.
///
/// Used by [`converge_full_regen_formatting`] (the full-regen path), which has no
/// per-language awareness and so cannot go through [`language_residuals`]
/// directly; a partial regen gets the same two steps via that function's
/// `Language::Elixir` arm instead. Existence-gated the same way as
/// [`run_cargo_fmt`]/[`run_workspace_cargo_sort`] gate on a root `Cargo.toml`:
/// a missing `packages/elixir/mix.exs` is a debug/skip (not every crate targets
/// Elixir), not a warning. Both steps are best-effort via [`run_residual`] and
/// never abort generation.
fn run_elixir_mix_format(base_dir: &Path, pass: &mut FormatPass<'_>) {
    let elixir_dir = base_dir.join("packages/elixir");
    if !elixir_dir.join("mix.exs").exists() {
        debug!(
            "no packages/elixir/mix.exs at {}, skipping full-regen mix format",
            base_dir.display()
        );
        return;
    }
    run_residual(&mix_deps_get(elixir_dir.clone()), "elixir", pass);
    run_residual(&mix_format(elixir_dir), "elixir", pass);
}

/// Run a single residual step, best-effort: a missing work dir is a debug/skip, a missing
/// tool is recorded into `pass` (see [`FormatPass`]) and a non-zero exit is a warning.
/// Never aborts generation on its own -- `--strict` escalation happens once, in
/// [`escalate_missing_toolchains`], over everything the pass recorded.
fn run_residual(step: &ResidualStep, lang_str: &str, pass: &mut FormatPass<'_>) {
    if !step.work_dir.exists() {
        debug!(
            "  [{lang_str}] residual work dir does not exist: {}, skipping",
            step.work_dir.display()
        );
        return;
    }
    if !pass.available(&step.command) {
        let command_line = std::iter::once(step.command.as_str())
            .chain(step.args.iter().map(String::as_str))
            .collect::<Vec<_>>()
            .join(" ");
        pass.record_missing(lang_str, &step.command, &command_line);
        return;
    }
    let args: Vec<&str> = step.args.iter().map(String::as_str).collect();
    match run_formatter(&step.command, &args, &step.work_dir) {
        Ok(()) => debug!("  [{lang_str}] {} {:?} ok", step.command, args),
        Err(e) => warn!("[{lang_str}] {} {:?} failed: {e}", step.command, args),
    }
}

/// Check if a tool is available on PATH.
///
/// Resolves via the `which` crate's own PATH walk rather than shelling out to a `which`
/// binary: `which` is not a Windows command, so spawning it there fails outright and
/// [`Result::unwrap_or`] silently reports every tool absent -- a check that "passes" while
/// examining nothing, and formatting gets skipped for the whole run.
pub(crate) fn is_tool_available(tool: &str) -> bool {
    is_tool_available_on(tool, std::env::var_os("PATH"))
}

/// Testable seam for [`is_tool_available`]: resolves `tool` against an explicit `PATH`
/// value instead of the process environment, so a test can prove resolution works from
/// PATH-walking alone -- without a `which`/`where` executable anywhere on that PATH, the
/// exact condition Windows can't satisfy.
fn is_tool_available_on(tool: &str, path_var: Option<std::ffi::OsString>) -> bool {
    which::which_in(tool, path_var, std::env::current_dir().unwrap_or_default()).is_ok()
}

#[path = "format/external_formatter.rs"]
mod external_formatter;
use external_formatter::{PolyDryRun, poly_dry_run_args, run_poly_dry_run};
use external_formatter::{formatter_failure, resolve_crate_dir, run_formatter, run_poly_capturing};

#[cfg(test)]
mod residual_tests;
#[cfg(test)]
mod scope_tests;
#[cfg(test)]
mod strict_tests;
#[cfg(test)]
mod tests;
