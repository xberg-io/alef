use super::*;

#[test]
fn scaffold_write_boundary_rejects_an_escaping_generated_file() {
    let temporary = tempfile::tempdir().expect("temporary directory");
    let base = temporary.path().join("base");
    std::fs::create_dir(&base).expect("base directory");
    let files = vec![GeneratedFile {
        path: "../escaped.rs".into(),
        content: "pub fn generated() {}\n".into(),
        generated_header: true,
    }];

    let error = write_scaffold_files_report(&files, &base, true)
        .expect_err("escaping scaffold GeneratedFile path must be rejected");
    assert!(error.to_string().contains("not contained"), "{error}");
    assert!(!temporary.path().join("escaped.rs").exists());
}

fn exclude_values(merged: &str) -> Vec<String> {
    let doc = merged
        .parse::<toml_edit::DocumentMut>()
        .expect("parse merged poly.toml");
    doc["discovery"]["exclude"]
        .as_array()
        .expect("discovery.exclude is an array")
        .iter()
        .map(|value| value.as_str().expect("exclude entries are strings").to_string())
        .collect()
}

#[test]
fn merge_does_not_duplicate_a_leading_slash_spelling_variant_of_an_existing_glob() {
    let existing = "[discovery]\nexclude = [\"/packages/**\"]\n";
    let generated = "[discovery]\nexclude = [\"packages/**\"]\n";
    let previous_generated_arrays = std::collections::BTreeMap::new();

    let (merged, _) = merge_managed_toml_core(existing, generated, &previous_generated_arrays).expect("merge succeeds");

    assert_eq!(
        exclude_values(&merged),
        vec!["/packages/**".to_string()],
        "packages/** and /packages/** anchor identically to poly (the / before ** already \
             anchors it) -- the union pass must not append a second, differently-spelled copy"
    );
}

#[test]
fn merge_prunes_a_stale_glob_even_when_the_consumer_file_spells_it_with_a_leading_slash() {
    let existing = "[discovery]\nexclude = [\"/packages/**\", \"kept/**\"]\n";
    let generated = "[discovery]\nexclude = [\"kept/**\"]\n";
    let mut previous_generated_arrays = std::collections::BTreeMap::new();
    previous_generated_arrays.insert("discovery.exclude".to_string(), vec!["packages/**".to_string()]);

    let (merged, current_generated_arrays) =
        merge_managed_toml_core(existing, generated, &previous_generated_arrays).expect("merge succeeds");

    assert_eq!(
        exclude_values(&merged),
        vec!["kept/**".to_string()],
        "alef recorded packages/** as its own prior proposal and no longer generates it; the \
             consumer's on-disk copy spelled it /packages/** and must still be pruned rather than \
             surviving forever as unrecognised foreign content"
    );
    assert_eq!(
        current_generated_arrays.get("discovery.exclude"),
        Some(&vec!["kept/**".to_string()])
    );
}

fn per_file_ignores_of(merged: &str) -> toml_edit::Table {
    merged.parse::<toml_edit::DocumentMut>().expect("merged output parses")["per-file-ignores"]
        .as_table()
        .expect("per-file-ignores table present")
        .clone()
}

/// A key withdrawn from a table this run still emits must be pruned.
///
/// Paying off one file in a consumer's quality-debt baseline means deleting its
/// `[workspace.poly.per-file-ignores]` entry, after which alef emits that key not at all.
/// Reading that as "unknown" left the suppression in `poly.toml` forever, so the file stayed
/// unlinted and the entry could never be retired.
#[test]
fn merge_prunes_a_key_withdrawn_from_a_table_the_run_still_emits() {
    let existing =
        "[per-file-ignores]\n\"paid/off.rs\" = [\"function-too-long\"]\n\"kept.rs\" = [\"function-too-long\"]\n";
    let generated = "[per-file-ignores]\n\"kept.rs\" = [\"function-too-long\"]\n";
    let mut previous = std::collections::BTreeMap::new();
    previous.insert(
        "per-file-ignores.paid/off.rs".to_string(),
        vec!["function-too-long".to_string()],
    );

    let (merged, _) = merge_managed_toml_core(existing, generated, &previous).expect("merge succeeds");
    let table = per_file_ignores_of(&merged);

    assert!(
        !table.contains_key("paid/off.rs"),
        "a withdrawn key must be pruned; merged output was:\n{merged}"
    );
    assert!(table.contains_key("kept.rs"), "a key alef still emits must survive");
}

/// Narrowing one key's rule list must take effect even though the key contains dots.
///
/// `collect_arrays_by_path` joins segments with `.` and these keys are file paths, so a
/// removal that splits the path looks for a nested table named `code` and silently no-ops.
#[test]
fn merge_prunes_dropped_values_from_a_key_whose_name_contains_dots() {
    let existing = "[per-file-ignores]\n\"src/inline/code.rs\" = [\"function-too-long\", \"too-many-parameters\"]\n";
    let generated = "[per-file-ignores]\n\"src/inline/code.rs\" = [\"too-many-parameters\"]\n";
    let mut previous = std::collections::BTreeMap::new();
    previous.insert(
        "per-file-ignores.src/inline/code.rs".to_string(),
        vec!["function-too-long".to_string(), "too-many-parameters".to_string()],
    );

    let (merged, _) = merge_managed_toml_core(existing, generated, &previous).expect("merge succeeds");
    let table = per_file_ignores_of(&merged);
    let values: Vec<String> = table["src/inline/code.rs"]
        .as_array()
        .expect("array")
        .iter()
        .map(|value| value.as_str().expect("string").to_owned())
        .collect();

    assert_eq!(
        values,
        vec!["too-many-parameters".to_string()],
        "the rule alef stopped emitting must be pruned from a dotted key; got:\n{merged}"
    );
}

/// The protection this must never regress, and the reason the generic guard existed: a scoped
/// run (`alef generate --lang java`) omits `[engines.ruff.lint]` wholesale. Its absence says
/// nothing, and pruning on it would leave `select = []` -- which every linter reads as "check
/// nothing" while still exiting green. ~keep
#[test]
fn merge_keeps_a_scoped_runs_unemitted_nested_table_entries() {
    let existing = "[engines.ruff.lint]\nselect = [\"ANN\", \"D\"]\n";
    let generated = "[engines.checkstyle.lint]\nselect = [\"X\"]\n";
    let mut previous = std::collections::BTreeMap::new();
    previous.insert(
        "engines.ruff.lint.select".to_string(),
        vec!["ANN".to_string(), "D".to_string()],
    );

    let (merged, _) = merge_managed_toml_core(existing, generated, &previous).expect("merge succeeds");
    let document = merged.parse::<toml_edit::DocumentMut>().expect("merged output parses");
    let select: Vec<String> = document["engines"]["ruff"]["lint"]["select"]
        .as_array()
        .expect("select survives")
        .iter()
        .map(|value| value.as_str().expect("string").to_owned())
        .collect();

    assert_eq!(
        select,
        vec!["ANN".to_string(), "D".to_string()],
        "a run that never emitted [engines.ruff.lint] must not prune it; got:\n{merged}"
    );
}

/// `[engines]` emitted but `[engines.ruff.lint]` not: resolution must stop at `[engines]`, whose
/// literal keys do not include `ruff.lint.select`, so nothing is removed. ~keep
#[test]
fn merge_keeps_nested_entries_when_only_the_outer_table_was_emitted() {
    let existing = "[engines]\nshared = [\"A\"]\n\n[engines.ruff.lint]\nselect = [\"ANN\"]\n";
    let generated = "[engines]\nshared = [\"A\"]\n";
    let mut previous = std::collections::BTreeMap::new();
    previous.insert("engines.ruff.lint.select".to_string(), vec!["ANN".to_string()]);

    let (merged, _) = merge_managed_toml_core(existing, generated, &previous).expect("merge succeeds");
    let document = merged.parse::<toml_edit::DocumentMut>().expect("merged output parses");

    assert!(
        document["engines"]["ruff"]["lint"]["select"].as_array().is_some(),
        "resolution must not treat [engines]'s emission as testimony about a nested table; got:\n{merged}"
    );
}

#[test]
fn strip_redundant_leading_slash_treats_a_dir_glob_leading_slash_as_a_no_op() {
    assert_eq!(strip_redundant_leading_slash("/packages/**"), "packages/**");
    assert_eq!(strip_redundant_leading_slash("packages/**"), "packages/**");
}

#[test]
fn strip_redundant_leading_slash_keeps_a_leading_slash_that_changes_anchoring() {
    // `Package.swift` carries no other `/`, so it is unanchored (matches at any
    // depth); `/Package.swift` anchors it to the walk root instead -- these are
    // genuinely different globs to poly and must not be collapsed.
    assert_eq!(strip_redundant_leading_slash("/Package.swift"), "/Package.swift");
    assert_eq!(strip_redundant_leading_slash("Package.swift"), "Package.swift");
}

/// Regression coverage through the ACTUAL write path -- `write_scaffold_files_report`
/// (render -> merge -> compare -> write, plus the migrations it runs at its tail) -- not
/// just the renderer. `unrunnable_snapshot_hooks_are_not_emitted`
/// (`src/scaffold/languages/poly.rs`) already proves `scaffold_poly_config` itself no
/// longer renders `rubocop`/`steep`/`dart-analyze`/`dart-e2e-analyze`; it passed while
/// `8ed9ad8d4` ("drop pre-commit hooks that cannot run in poly's snapshot") was live on every
/// already-scaffolded consumer, because `merge_managed_toml`'s union pass only ever ADDS a
/// table present in `generated` and missing from `existing` -- it has no counterpart that
/// retracts one present in `existing` but absent from `generated`. Reverting the
/// `migrate_poly_toml_drop_unrunnable_snapshot_hooks` call this closes with (in
/// `scaffold_migrations::migrate_poly_toml_unconditional`) reproduces the defect and fails
/// this test. ~keep
#[test]
fn write_scaffold_files_report_repairs_a_pre_existing_poly_toml_with_retracted_hooks() {
    let temporary = tempfile::tempdir().expect("temporary directory");
    let base = temporary.path().join("base");
    std::fs::create_dir(&base).expect("base directory");
    std::fs::write(
        base.join("poly.toml"),
        "[discovery]\nexclude = []\n\n\
             [hooks.pre-commit.commands.rubocop]\n\
             run = \"bundle exec rubocop\"\n\
             root = \"packages/ruby\"\n\
             workspace = true\n\
             files = \"packages/ruby/**/*.rb\"\n\n\
             [hooks.pre-commit.commands.dart-analyze]\n\
             run = \"dart analyze\"\n\
             root = \"packages/dart\"\n\
             workspace = true\n\
             files = \"packages/dart/**/*.dart\"\n",
    )
    .expect("write pre-existing poly.toml");

    // What a current `alef` build actually renders for this config: no `rubocop` or
    // `dart-analyze` table, since `8ed9ad8d4` retracted both from `scaffold_poly_config`.
    let files = vec![GeneratedFile {
        path: "poly.toml".into(),
        content: "[discovery]\nexclude = []\n".into(),
        generated_header: true,
    }];

    write_scaffold_files_report(&files, &base, false).expect("write must succeed");

    let on_disk = std::fs::read_to_string(base.join("poly.toml")).expect("read merged poly.toml");
    assert!(
        !on_disk.contains("rubocop"),
        "the retracted rubocop hook must not survive a regenerate: {on_disk}"
    );
    assert!(
        !on_disk.contains("dart-analyze"),
        "the retracted dart-analyze hook must not survive a regenerate: {on_disk}"
    );
    assert!(
        on_disk.contains("[discovery]"),
        "unrelated tables must survive: {on_disk}"
    );
    toml::from_str::<toml::Value>(&on_disk).expect("repaired poly.toml must still parse");
}

const STALE_HEADER: &str = "# This file is auto-generated by alef — DO NOT EDIT.\n\
# alef:hash:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\n\
# To regenerate: alef generate\n\
# To verify freshness: alef verify --exit-code\n\n";

#[test]
fn a_managed_merge_replaces_stale_provenance_commands_and_keeps_consumer_keys() {
    let base = tempfile::tempdir().expect("temporary directory");
    let path = base.path().join("poly.toml");
    let existing = format!("{STALE_HEADER}# consumer note\n[discovery]\nexclude = [\"consumer/**\"]\n");
    std::fs::write(&path, existing).expect("seed poly.toml");
    let files = vec![GeneratedFile {
        path: "poly.toml".into(),
        content: "[discovery]\nexclude = [\"generated/**\"]\n".into(),
        generated_header: true,
    }];

    write_scaffold_files_report(&files, base.path(), false).expect("merge write");

    let written = std::fs::read_to_string(&path).expect("read poly.toml");
    assert!(written.contains("# To verify freshness: alef verify\n"), "{written}");
    assert!(!written.contains("--exit-code"), "{written}");
    assert!(written.contains("# consumer note"), "{written}");
    assert_eq!(exclude_values(&written), vec!["consumer/**", "generated/**"]);
}

#[test]
fn a_managed_merge_refreshes_a_header_that_follows_a_key() {
    let base = tempfile::tempdir().expect("temporary directory");
    let path = base.path().join("poly.toml");
    let existing = format!("required_version = \">=0.36.1\"\n{STALE_HEADER}[discovery]\nexclude = []\n");
    std::fs::write(&path, existing).expect("seed poly.toml");
    let files = vec![GeneratedFile {
        path: "poly.toml".into(),
        content: "[discovery]\nexclude = [\"generated/**\"]\n".into(),
        generated_header: true,
    }];

    write_scaffold_files_report(&files, base.path(), false).expect("merge write");

    let written = std::fs::read_to_string(&path).expect("read poly.toml");
    assert!(written.contains("# To verify freshness: alef verify\n"), "{written}");
    assert!(!written.contains("--exit-code"), "{written}");
}
