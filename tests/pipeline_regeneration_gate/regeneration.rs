use super::*;

#[test]
fn generation_pipeline_completes_over_a_representative_consumer_surface() {
    let (run, error_events, _workspace) = run_gate(Sabotage::None);

    // 1. No panic, and no stage-level error — reported as distinct classes.
    if let Err(report) = run.ledger.verdict() {
        panic!("the generation pipeline did not complete:\n{report}");
    }

    // 2. The artifacts the pipeline claims it wrote must actually be on disk.
    assert!(
        !run.written_paths.is_empty(),
        "no stage reported writing a single file; an `Ok` result with nothing on disk is the \
         failure mode this gate exists to catch"
    );
    let missing: Vec<&PathBuf> = run.written_paths.iter().filter(|path| !path.is_file()).collect();
    assert!(
        missing.is_empty(),
        "the pipeline reported writing {} file(s) that are not on disk: {missing:?}",
        missing.len()
    );

    // 3. The ownership guard refused exactly the files that were seeded unmarked,
    //    and refused them by name — not merely "some number greater than zero".
    assert_eq!(
        run.seeded_paths.len(),
        2,
        "the fixture must seed two unmarked files for the ownership guard; seeded {:?}",
        run.seeded_paths
    );
    for seeded in &run.seeded_paths {
        assert!(
            run.refused_paths.contains(seeded),
            "the ownership guard did not refuse the unmarked pre-existing file {}; refused: {:?}",
            seeded.display(),
            run.refused_paths
        );
    }
    assert_eq!(
        run.refused_paths.len(),
        run.seeded_paths.len(),
        "the ownership guard refused paths beyond the seeded ones: {:?}",
        run.refused_paths
    );

    // 4. Reach probes: each fixture element actually landed in the surface that
    //    carries it to the stage it is there to exercise.
    assert!(
        run.api_function_names.iter().any(|name| name == "probe_transport"),
        "the cfg-split export did not survive extraction, so the FFI backend never saw a \
         predicate to union; extracted functions: {:?}",
        run.api_function_names
    );
    assert!(
        run.binding_contents.iter().any(
            |(path, content)| path.extension().is_some_and(|extension| extension == "rs")
                && content.contains("probe_transport")
        ),
        "no generated Rust binding mentions the cfg-split export"
    );
    assert!(
        run.api_opaque_constructors.iter().any(|name| name == "Client::new"),
        "the `pub fn new` constructor on the opaque type was dropped during extraction, so the \
         docs identifier gate was never reached; opaque methods: {:?}",
        run.api_opaque_constructors
    );
    assert!(
        run.e2e_paths
            .iter()
            .any(|path| path.components().any(|component| component.as_os_str() == "c")),
        "the e2e stage generated no C suite, so the nested alias-crossing assertion path was \
         never walked; e2e paths: {:?}",
        run.e2e_paths
    );

    // 5. A stage may fail by logging rather than by returning: the docs identifier
    //    gate now reports violations as a single ERROR event and lets the run
    //    continue, so a green `Result` alone would hide it.
    assert!(
        error_events.is_empty(),
        "the pipeline completed but emitted {} ERROR event(s); a stage that reports a defect by \
         logging still leaves the consumer with broken output:\n{}",
        error_events.len(),
        error_events
            .iter()
            .map(|event| format!("  {event}"))
            .collect::<Vec<_>>()
            .join("\n")
    );
}

// ---------------------------------------------------------------------------
// Negative controls — the gate must be shown to fail when the pipeline is broken
// ---------------------------------------------------------------------------

/// Without this the panic/error split above is untested machinery: a harness that
/// silently reclassified panics as errors would still report the run green.
#[test]
fn a_panicking_stage_is_classified_apart_from_a_failing_one() {
    let panicked = run_stage(|| -> anyhow::Result<()> { panic!("synthetic stage panic") });
    match panicked {
        StageRun::Panicked(message) => assert!(
            message.contains("synthetic stage panic"),
            "the panic payload was not captured: {message}"
        ),
        other => panic!("expected StageRun::Panicked, got {other:?}"),
    }

    let failed = run_stage(|| -> anyhow::Result<()> { anyhow::bail!("synthetic stage error") });
    match failed {
        StageRun::Failed(message) => assert!(
            message.contains("synthetic stage error"),
            "the error context was not captured: {message}"
        ),
        other => panic!("expected StageRun::Failed, got {other:?}"),
    }

    let mut ledger = StageLedger::default();
    ledger.panicked("synthetic", "boom".into());
    let verdict = ledger.verdict().expect_err("a panicked stage must condemn the run");
    assert!(
        verdict.contains("PIPELINE PANIC"),
        "a panic must be reported under its own loud heading, not as an ordinary failure: {verdict}"
    );
}

/// A stage that returns `Ok` having processed nothing is the defect class this
/// codebase already ships (a header check returns "fresh" when it found no
/// exports at all). The gate must not reproduce it.
#[test]
fn a_stage_that_processed_nothing_is_not_reported_as_healthy() {
    let mut ledger = StageLedger::default();
    ledger.completed("synthetic", 0);
    let verdict = ledger
        .verdict()
        .expect_err("a stage that processed zero items must condemn the run");
    assert!(
        verdict.contains("PIPELINE STAGE DID NO WORK"),
        "a zero-item stage must be reported distinctly from a stage that failed: {verdict}"
    );

    let mut healthy = StageLedger::default();
    healthy.completed("synthetic", 1);
    healthy.verdict().expect("a stage that did work must pass");
}

/// A broken run must not be reported as healthy. Points the e2e call at a function the
/// crate does not export and requires some stage to condemn the run.
#[test]
fn gate_condemns_a_run_whose_call_names_an_unexported_function() {
    let (run, _error_events, _workspace) = run_gate(Sabotage::UnknownCallFunction);

    let verdict = run.ledger.verdict();
    assert!(
        verdict.is_err(),
        "a call naming an unexported function produced a healthy verdict; the gate would report a \
         broken pipeline as green.\n{}",
        run.ledger.summary()
    );
    let message = verdict.unwrap_err();
    assert!(
        message.contains("PIPELINE PANIC") || message.contains("PIPELINE ERROR") || message.contains("DID NO WORK"),
        "the sabotaged run was condemned, but not under a diagnosis a reader can act on: {message}\n{}",
        run.ledger.summary()
    );
}

/// A fixture assertion whose field path does not resolve must produce a visible outcome.
/// Removing the alias leaves `metadata.title` naming a field `Metadata` does not have; the
/// e2e-codegen stage must fail, and its message must name the type, the field, and the
/// alias that fixes it — not merely condemn the run.
#[test]
fn gate_condemns_a_run_whose_assertion_field_path_does_not_resolve() {
    let (run, _error_events, _workspace) = run_gate(Sabotage::MissingFieldAlias);

    let outcome = run
        .ledger
        .outcome_of("e2e-codegen")
        .expect("the gate drives an e2e-codegen stage");
    let StageOutcome::Failed(message) = outcome else {
        panic!(
            "an assertion on an unresolvable field path did not fail e2e codegen; it was silently \
             dropped or rendered against a phantom accessor. Got {outcome:?}\n{}",
            run.ledger.summary()
        );
    };
    assert!(
        message.contains("IR type `Metadata` has no field `title`"),
        "the failure must name the type and the field it lacks: {message}"
    );
    assert!(
        message.contains("\"metadata.title\" = \"metadata.document.title\""),
        "the failure must spell the alias that fixes it: {message}"
    );
}
