use super::*;

// ---------------------------------------------------------------------------
// The gate
// ---------------------------------------------------------------------------

#[test]
#[ignore = "needs cargo-sort; run via `mise run gate:generated-output` or the CI gate job"]
fn emitted_tree_passes_cargo_sort() {
    resolve_tools(&[&CARGO_SORT]);
    let tree = emit_tree(Sabotage::None);
    let outcomes = cargo_sort_lane(&tree);
    assert!(
        !any_failed(&outcomes),
        "`cargo sort --check` rejected alef-generated manifests:\n{}",
        report(&outcomes)
    );
}

#[test]
#[ignore = "needs poly; run via `mise run gate:generated-output` or the CI gate job"]
fn emitted_tree_passes_poly_fmt() {
    resolve_tools(&[&POLY]);
    let tree = emit_tree(Sabotage::None);
    let outcome = poly_fmt_lane(&tree);
    assert!(
        outcome.passed,
        "`poly fmt --check` rejected alef-generated output:\n--- {} ---\n{}",
        outcome.command, outcome.output
    );
}

#[test]
#[ignore = "regenerates a full emitted tree via the alef binary; run via `mise run gate:generated-output` \
            or the CI gate job"]
fn emitted_tree_passes_cargo_manifest_byte_lane() {
    let tree = emit_tree(Sabotage::None);
    let outcomes = cargo_manifest_byte_lane(&tree);
    assert!(
        !any_failed(&outcomes),
        "an untouched emitted tree must byte-match its own snapshot, or this lane is not a \
         faithful byte comparison:\n{}",
        report(&outcomes)
    );
}

#[test]
#[ignore = "compiles the emitted crates; run via the CI gate job"]
fn emitted_tree_passes_clippy() {
    resolve_tools(&[&CARGO]);
    let tree = emit_tree(Sabotage::None);
    let outcomes = clippy_lane(&tree);
    assert!(
        !any_failed(&outcomes),
        "`cargo clippy -- -D warnings` rejected alef-generated crates:\n{}",
        report(&outcomes)
    );
}

// ---------------------------------------------------------------------------
// Anti-vacuity: each lane, shown going red
// ---------------------------------------------------------------------------

#[test]
#[ignore = "needs cargo-sort; run via `mise run gate:generated-output` or the CI gate job"]
fn cargo_sort_lane_catches_a_misordered_table() {
    resolve_tools(&[&CARGO_SORT]);
    let clean = emit_tree(Sabotage::None);
    let control = cargo_sort_lane(&clean);
    assert!(
        !any_failed(&control),
        "the control tree must be green, or the sabotage proves nothing:\n{}",
        report(&control)
    );

    let sabotaged = emit_tree(Sabotage::MisorderedCargoTable);
    let outcomes = cargo_sort_lane(&sabotaged);
    assert!(
        any_failed(&outcomes),
        "a `[lints.clippy]` table ahead of `[dependencies]` did not fail `cargo sort --check`, \
         so this lane is not examining the emitted manifests"
    );
}

#[test]
#[ignore = "needs poly; run via `mise run gate:generated-output` or the CI gate job"]
fn poly_fmt_lane_catches_a_wide_toml_array_indent() {
    resolve_tools(&[&POLY]);
    let clean = emit_tree(Sabotage::None);
    let clean_outcome = poly_fmt_lane(&clean);
    assert!(
        clean_outcome.passed,
        "the control tree must be green, or the sabotage proves nothing:\n{}",
        clean_outcome.output
    );

    let sabotaged = emit_tree(Sabotage::WideTomlArrayIndent);
    let outcome = poly_fmt_lane(&sabotaged);
    assert!(
        !outcome.passed,
        "a four-space TOML array indent did not fail `poly fmt --check`, so this lane is not \
         examining the emitted TOML"
    );
}

/// The test this whole lane exists for: a manifest that differs from what alef emitted by
/// nothing but indentation must fail the gate -- and, to prove that gap was real and not
/// already covered, `cargo sort --check` must still pass the exact same sabotaged tree.
#[test]
#[ignore = "needs cargo-sort; run via `mise run gate:generated-output` or the CI gate job"]
fn cargo_manifest_byte_lane_catches_indentation_only_drift() {
    resolve_tools(&[&CARGO_SORT]);

    let clean = emit_tree(Sabotage::None);
    let clean_outcomes = cargo_manifest_byte_lane(&clean);
    assert!(
        !any_failed(&clean_outcomes),
        "the control tree must be byte-identical to its own snapshot, or the sabotage proves \
         nothing:\n{}",
        report(&clean_outcomes)
    );

    let sabotaged = emit_tree(Sabotage::CargoManifestIndentDrift);

    let byte_outcomes = cargo_manifest_byte_lane(&sabotaged);
    assert!(
        any_failed(&byte_outcomes),
        "widening the spacing around every `key = value` pair's `=` did not fail the byte \
         comparison, so this lane is not examining the emitted manifest's bytes"
    );

    let sort_outcomes = cargo_sort_lane(&sabotaged);
    assert!(
        !any_failed(&sort_outcomes),
        "`cargo sort --check` rejected an indentation-only change, so it is not the blind spot \
         this lane exists to cover -- update the doc comments on `Sabotage::CargoManifestIndentDrift` \
         and `cargo_manifest_byte_lane` if cargo-sort's behaviour has changed:\n{}",
        report(&sort_outcomes)
    );
}

#[test]
#[ignore = "compiles the emitted crates; run via the CI gate job"]
fn clippy_lane_catches_a_redundant_pointer_cast() {
    resolve_tools(&[&CARGO]);
    let clean = emit_tree(Sabotage::None);
    let control = clippy_lane(&clean);
    assert!(
        !any_failed(&control),
        "the control tree must be green, or the sabotage proves nothing:\n{}",
        report(&control)
    );

    let sabotaged = emit_tree(Sabotage::RedundantPointerCast);
    let outcomes = clippy_lane(&sabotaged);
    assert!(
        any_failed(&outcomes),
        "a redundant pointer cast did not fail `cargo clippy -- -D warnings`, so this lane is \
         not examining the emitted Rust"
    );
}

// ---------------------------------------------------------------------------
// Anti-vacuity: the isolation guard, shown going red
// ---------------------------------------------------------------------------

/// The guard is the reason this whole gate is trustworthy, so it gets its own proof
/// rather than being taken on faith. It needs no external tooling and is therefore not
/// ignored: it runs in the ordinary suite, on every platform.
#[test]
fn isolation_guard_rejects_alefs_own_workspace() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| assert_emitted_tree_is_isolated(&repo_root)));
    assert!(
        result.is_err(),
        "the isolation guard accepted alef's own workspace as an emitted tree — the failure \
         mode this gate exists to prevent"
    );
}

#[test]
fn isolation_guard_rejects_a_tree_nested_in_a_cargo_workspace() {
    let outer = tempfile::tempdir().expect("create outer workspace");
    std::fs::write(outer.path().join("Cargo.toml"), FIXTURE_CARGO_TOML).expect("write outer manifest");
    let nested = outer.path().join("nested");
    std::fs::create_dir_all(&nested).expect("create nested tree");

    let result = std::panic::catch_unwind(AssertUnwindSafe(|| assert_emitted_tree_is_isolated(&nested)));
    assert!(
        result.is_err(),
        "the isolation guard accepted a tree whose parent holds a Cargo.toml; cargo would \
         resolve that parent manifest and lint crates the gate never generated"
    );
}

#[test]
fn isolation_guard_accepts_a_standalone_temp_tree() {
    let workspace = tempfile::tempdir().expect("create workspace");
    let accepted = assert_emitted_tree_is_isolated(workspace.path());
    assert!(
        accepted.is_absolute(),
        "the guard must return a canonical absolute root, got {}",
        accepted.display()
    );
}

#[test]
fn ci_workflow_runs_the_generated_output_gate() {
    let workflow_path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(".github/workflows/ci.yml");
    let workflow = std::fs::read_to_string(&workflow_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", workflow_path.display()));

    let block = workflow_job_block(&workflow, GATE_JOB).unwrap_or_else(|| {
        panic!(
            "{} has no `{GATE_JOB}` job. Every lane in this file is #[ignore]d, so with that job \
             gone nothing runs the downstream gate at all.",
            workflow_path.display()
        )
    });

    assert_gate_job_installs_poly(&block, &workflow_path);

    let required: &[(&str, &str)] = &[
        (
            "mise run gate:generated-output:lanes",
            "every lane in this file is #[ignore]d, so the gate job must run the lanes task, \
             which passes --ignored, or it runs none of them",
        ),
        (
            "cargo-sort",
            "the gate job must install cargo-sort, or the cargo sort lane fails on a missing tool",
        ),
        (
            "clippy",
            "the gate job must install the clippy component, or the clippy lane fails on a \
             missing tool",
        ),
    ];

    let missing: Vec<String> = required
        .iter()
        .filter(|(needle, _)| !block.contains(needle))
        .map(|(needle, reason)| format!("  `{needle}` — {reason}"))
        .collect();

    assert!(
        missing.is_empty(),
        "the `{GATE_JOB}` job in {} no longer wires up the generated-output gate:\n{}\n\
         --- job block as parsed ---\n{block}",
        workflow_path.display(),
        missing.join("\n")
    );
}

#[test]
fn task_and_ci_serialize_ignored_generated_output_lanes() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let tasks_path = repo_root.join("mise.toml");
    let tasks =
        std::fs::read_to_string(&tasks_path).unwrap_or_else(|error| panic!("read {}: {error}", tasks_path.display()));
    let workflow_path = repo_root.join(".github/workflows/ci.yml");
    let workflow = std::fs::read_to_string(&workflow_path)
        .unwrap_or_else(|error| panic!("read {}: {error}", workflow_path.display()));

    task_serialization::assert_serialized(&tasks, &workflow);
}

/// A language row that opts out of the clippy lane has to say why.
///
/// Without this, the cheap way to make a clippy failure go away is to flip a row to
/// `TextOnly`, and the coverage hole it opens leaves no trace anywhere. ~keep
#[test]
fn every_clippy_lane_exclusion_is_justified() {
    let unjustified: Vec<&str> = GATE_LANGUAGES
        .iter()
        .filter(|language| language.lanes == Lanes::TextOnly && language.clippy_exclusion_reason.trim().is_empty())
        .map(|language| language.name)
        .collect();
    assert!(
        unjustified.is_empty(),
        "these languages sit out the clippy lane with no stated reason: {unjustified:?}"
    );

    assert!(
        !clippy_lane_languages().is_empty(),
        "no language is in the clippy lane, so the clippy gate would examine nothing"
    );
}
