//! Whether each committed lockfile still resolves the manifest this run generated beside it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::stage_failures::StageFailures;
use crate::cli::pipeline;
use crate::core::config::ResolvedCrateConfig;

/// Record every stale lockfile of one crate as a stage failure.
pub(super) fn record(
    current_gen_paths: &HashSet<PathBuf>,
    base_dir: &Path,
    resolved_cfg: &ResolvedCrateConfig,
    stage_failures: &mut StageFailures,
) {
    // Generation for this crate is complete and every manifest it owns is on disk in
    // its final form, so this is the first point at which "does the committed lock
    // beside a manifest alef vouches for still resolve" is a well-formed question.
    // Recorded rather than returned: the answer is about a file alef does not author,
    // so it must not deny the remaining crates their regeneration -- the run simply
    // must not keep exiting 0 over a lock cargo would reject. See
    // `cli::pipeline::lock_freshness` for why the pre-existing relock hook cannot
    // observe this. Tolerating-variant, not the plain check: a `test_apps`/e2e
    // manifest requiring this crate's own not-yet-published version cannot resolve
    // until release and must warn, not fail -- see that function's doc. ~keep
    if let Some(error) = pipeline::check_generated_lock_freshness_tolerating_pending_publish(
        current_gen_paths,
        base_dir,
        resolved_cfg.resolved_version().as_deref(),
    ) {
        stage_failures.record(
            &format!("[{}] generated Cargo.lock freshness", resolved_cfg.name),
            error,
        );
    }
    // Same reasoning as the Cargo.lock check immediately above, for the Node
    // ecosystem's equivalent: e2e/test-app generation can leave a `package.json`
    // whose specifiers a committed `pnpm-lock.yaml` no longer matches, which fails
    // `pnpm install` under the default frozen lockfile in CI. See
    // `cli::pipeline::lock_freshness::check_generated_node_lock_freshness`'s doc
    // comment for why this is a sibling check rather than a shared one.
    // Tolerating-variant, same rationale as the Cargo.lock check above. ~keep
    if let Some(error) = pipeline::check_generated_node_lock_freshness_tolerating_pending_publish(
        current_gen_paths,
        base_dir,
        Some(resolved_cfg),
    ) {
        stage_failures.record(
            &format!("[{}] generated pnpm-lock.yaml freshness", resolved_cfg.name),
            error,
        );
    }
    // Same reasoning as the two lock checks immediately above, for the Python/uv
    // ecosystem's equivalent: e2e/test-app generation can leave a `pyproject.toml`
    // whose dependency specifiers a committed `uv.lock` no longer records, which fails
    // `uv sync --locked` under CI's default frozen lockfile. See
    // `cli::pipeline::lock_freshness::check_generated_uv_lock_freshness`'s doc comment
    // for why this is a sibling check rather than a shared one. Tolerating-variant,
    // same rationale as the Cargo.lock check above. ~keep
    if let Some(error) =
        pipeline::check_generated_uv_lock_freshness_tolerating_pending_publish(current_gen_paths, Some(resolved_cfg))
    {
        stage_failures.record(&format!("[{}] generated uv.lock freshness", resolved_cfg.name), error);
    }
    // Same reasoning as the checks immediately above, for the Composer/PHP
    // ecosystem's equivalent: e2e/test-app generation can leave a `composer.json`
    // whose constraints a committed `composer.lock` no longer resolves, which fails
    // `composer install` in CI. Tolerating-variant, same rationale as the Cargo.lock
    // check above. ~keep
    if let Some(error) = pipeline::check_generated_composer_lock_freshness_tolerating_pending_publish(
        current_gen_paths,
        base_dir,
        Some(resolved_cfg),
    ) {
        stage_failures.record(
            &format!("[{}] generated composer.lock freshness", resolved_cfg.name),
            error,
        );
    }
    // Same reasoning as the checks immediately above, for the RubyGems ecosystem's
    // equivalent: e2e/test-app generation can leave a `Gemfile` whose constraint a
    // committed `Gemfile.lock` no longer resolves, which fails `bundle install
    // --deployment` in CI. Tolerating-variant, same rationale as the Cargo.lock
    // check above. ~keep
    if let Some(error) = pipeline::check_generated_gemfile_lock_freshness_tolerating_pending_publish(
        current_gen_paths,
        base_dir,
        Some(resolved_cfg),
    ) {
        stage_failures.record(
            &format!("[{}] generated Gemfile.lock freshness", resolved_cfg.name),
            error,
        );
    }
    // Same reasoning as the checks immediately above, for the Go ecosystem's
    // equivalent: e2e/test-app generation can leave a `go.mod` requiring an exact
    // version the committed `go.sum` checksum ledger has no entry for, which fails
    // `go build -mod=readonly`/`go test -mod=readonly` (the CI default).
    // Tolerating-variant, same rationale as the Cargo.lock check above. ~keep
    if let Some(error) = pipeline::check_generated_go_sum_freshness_tolerating_pending_publish(
        current_gen_paths,
        base_dir,
        Some(resolved_cfg),
    ) {
        stage_failures.record(&format!("[{}] generated go.sum freshness", resolved_cfg.name), error);
    }
    // Same reasoning as the checks immediately above, for the Dart ecosystem's
    // equivalent: e2e/test-app generation can leave a `pubspec.yaml` whose constraint
    // a committed `pubspec.lock` no longer resolves, which fails `dart pub get
    // --enforce-lockfile` in CI. Unlike the internal `stale_dart_pins` helper in
    // `version_lockfiles` (used only to decide whether to re-run `dart pub get`),
    // this surfaces the same class of drift as an actual stage failure.
    // Tolerating-variant, same rationale as the Cargo.lock check above. ~keep
    if let Some(error) = pipeline::check_generated_dart_lock_freshness_tolerating_pending_publish(
        current_gen_paths,
        base_dir,
        Some(resolved_cfg),
    ) {
        stage_failures.record(
            &format!("[{}] generated pubspec.lock freshness", resolved_cfg.name),
            error,
        );
    }
}
