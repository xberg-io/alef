use super::*;

/// `write_scaffold_files_with_overwrite` must strip trailing whitespace and
/// ensure a single trailing newline — matching what prek's
/// `end-of-file-fixer` and `trailing-whitespace` hooks would do.
#[test]
fn test_scaffold_write_normalizes_trailing_whitespace_and_newline() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let content = "line one   \nline two\n\n";
    let files = vec![make_file("out.py", content)];
    write_scaffold_files_with_overwrite(&files, base, true).expect("write ok");

    let written = std::fs::read_to_string(base.join("out.py")).expect("read ok");
    assert_eq!(
        written, "line one\nline two\n",
        "trailing whitespace must be stripped and single newline ensured"
    );
}

#[test]
fn test_scaffold_write_adds_missing_trailing_newline() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let files = vec![make_file("out.gleam", "pub fn main() {}")];
    write_scaffold_files_with_overwrite(&files, base, true).expect("write ok");

    let written = std::fs::read_to_string(base.join("out.gleam")).expect("read ok");
    assert!(
        written.ends_with('\n'),
        "file must end with newline, got: {:?}",
        written
    );
}

#[test]
fn test_scaffold_write_does_not_add_double_trailing_newline() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let files = vec![make_file("out.zig", "const x = 1;\n")];
    write_scaffold_files_with_overwrite(&files, base, true).expect("write ok");

    let written = std::fs::read_to_string(base.join("out.zig")).expect("read ok");
    assert!(!written.ends_with("\n\n"), "must not have double trailing newline");
    assert!(written.ends_with('\n'));
}

#[test]
fn poly_scaffold_merges_generated_defaults_without_deleting_user_policy() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let existing = r#"# Project policy. ~keep
[lint.python.ruff]
ignore = ["PT027", "S105"]

[per-file-ignores]
"tools/**" = ["S105"]

[hooks.builtin]
file_safety = { exclude = ["bindings/manual.rs"] }

[project-policy]
owner = "maintainers"
"#;
    std::fs::write(base.join("poly.toml"), existing).expect("write existing config");
    let generated = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: r#"[engines.ruff.lint]
ignore = ["F401"]

[per_file_ignores]
"tests/**" = ["S101"]

[hooks.builtin]
file_safety = { exclude = ["target/**"] }
"#
        .into(),
        generated_header: true,
    };

    write_scaffold_files_with_overwrite(&[generated], base, true).expect("merge poly config");
    let merged = std::fs::read_to_string(base.join("poly.toml")).expect("read merged config");
    let parsed = merged.parse::<toml_edit::DocumentMut>().expect("merged TOML parses");

    assert!(merged.contains("# Project policy. ~keep"), "{merged}");
    assert_eq!(parsed["project-policy"]["owner"].as_str(), Some("maintainers"));
    assert!(parsed.get("lint").is_none(), "v1 tables must be converted: {merged}");
    assert!(parsed["per_file_ignores"]["tools/**"].is_value());
    assert!(parsed["per_file_ignores"]["tests/**"].is_value());
    let ruff_ignores = parsed["engines"]["ruff"]["lint"]["ignore"]
        .as_array()
        .expect("ruff ignore array");
    assert!(ruff_ignores.iter().any(|value| value.as_str() == Some("PT027")));
    assert!(ruff_ignores.iter().any(|value| value.as_str() == Some("S105")));
    assert!(ruff_ignores.iter().any(|value| value.as_str() == Some("F401")));
    let file_safety = parsed["hooks"]["builtin"]["file_safety"]["exclude"]
        .as_array()
        .expect("file safety excludes");
    assert!(
        file_safety
            .iter()
            .any(|value| value.as_str() == Some("bindings/manual.rs"))
    );
    assert!(file_safety.iter().any(|value| value.as_str() == Some("target/**")));

    let generated_again = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: r#"[engines.ruff.lint]
ignore = ["F401"]

[per_file_ignores]
"tests/**" = ["S101"]

[hooks.builtin]
file_safety = { exclude = ["target/**"] }
"#
        .into(),
        generated_header: true,
    };
    let count = write_scaffold_files_with_overwrite(&[generated_again], base, true).expect("repeat merge");
    assert_eq!(count, 0, "merged poly config must converge on a second scaffold pass");
}

/// Regression: the array-merge duplicate check used to compare
/// `value.to_string().trim()`, which includes each value's decor. A value
/// reformatted between runs (different quote style, different surrounding
/// whitespace -- exactly what `poly fmt` does to a real consumer's
/// `poly.toml` between alef passes) no longer textually matched the freshly
/// generated value even though it decodes to the same string, so it got
/// re-appended as a "new" entry -- the reported 4x-per-run growth of every
/// default exclude. Decoding both sides before comparing must treat them
/// as equal regardless of decor.
#[test]
fn poly_merge_does_not_duplicate_a_value_with_different_decor() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let existing = "[discovery]\nexclude = [ \"target/**\" ]\n";
    std::fs::write(base.join("poly.toml"), existing).expect("write existing config");

    let generated = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[generated], base, true).expect("merge poly config");

    let merged = std::fs::read_to_string(base.join("poly.toml")).expect("read merged config");
    let parsed = merged.parse::<toml_edit::DocumentMut>().expect("merged TOML parses");
    let exclude = parsed["discovery"]["exclude"].as_array().expect("exclude array");
    assert_eq!(
        exclude.iter().filter(|v| v.as_str() == Some("target/**")).count(),
        1,
        "differently-decorated but identical values must not duplicate; got:\n{merged}"
    );
}

/// Companion to the decor regression above: a value already duplicated
/// several times over on disk (the damage the decor bug already did to a
/// consumer's committed `poly.toml` before this fix) must collapse to one
/// occurrence on the very next merge. This is unconditionally safe --
/// removing a redundant copy of a value that remains present at least
/// once never changes the set of values the array represents -- so it
/// needs no ownership/provenance information at all, unlike pruning a
/// value alef no longer emits.
#[test]
fn poly_merge_collapses_pre_existing_duplicates() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let existing =
        "[discovery]\nexclude = [\"target/**\", \"target/**\", \"target/**\", \"target/**\", \"vendor/**\"]\n";
    std::fs::write(base.join("poly.toml"), existing).expect("write existing config");

    let generated = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[generated], base, true).expect("merge poly config");

    let merged = std::fs::read_to_string(base.join("poly.toml")).expect("read merged config");
    let parsed = merged.parse::<toml_edit::DocumentMut>().expect("merged TOML parses");
    let exclude = parsed["discovery"]["exclude"].as_array().expect("exclude array");
    assert_eq!(
        exclude.iter().filter(|v| v.as_str() == Some("target/**")).count(),
        1,
        "four pre-existing copies must collapse to one; got:\n{merged}"
    );
    assert_eq!(
        exclude.iter().filter(|v| v.as_str() == Some("vendor/**")).count(),
        1,
        "an unrelated, non-duplicated value must be left alone; got:\n{merged}"
    );
}

/// The `merge_managed_toml` prune step: a value alef itself proposed on a
/// prior run (recorded in the committed `.alef-toml-merge-provenance.toml`,
/// straight from that run's own generated output) and no longer proposes
/// must be removed once a baseline exists to compare against. The first
/// run establishes the baseline and cannot prune anything yet (nothing to
/// compare against); the second run, once alef's own template has
/// stopped emitting the value, removes it.
#[test]
fn poly_merge_prunes_a_value_alef_stopped_emitting_once_a_baseline_exists() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let first_generation = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"docs/assets/**\", \"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[first_generation], base, true).expect("first scaffold run");
    let after_first = std::fs::read_to_string(base.join("poly.toml")).expect("read after first run");
    assert!(
        after_first.contains("docs/assets/**"),
        "first run has no baseline to prune against; got:\n{after_first}"
    );

    // Simulate alef dropping `docs/assets/**` from its own EXCLUDES.
    let second_generation = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[second_generation], base, true).expect("second scaffold run");
    let after_second = std::fs::read_to_string(base.join("poly.toml")).expect("read after second run");
    assert!(
        !after_second.contains("docs/assets/**"),
        "a value alef itself proposed and then stopped emitting must be pruned; got:\n{after_second}"
    );
    assert!(
        after_second.contains("target/**"),
        "a value alef still emits must survive; got:\n{after_second}"
    );
}

/// A scoped run (`alef generate --lang java`) omits every out-of-scope language's
/// `[lint.<lang>.<tool>]` table entirely, because `scaffold/languages/poly.rs` gates
/// those blocks on `has(Language::Python)` / `has(Language::Php)`. The prune step must
/// not read that absence as "alef stopped proposing these values" -- doing so strips the
/// consumer's whole rule selection down to `select = []`, which every linter accepts and
/// then checks nothing, so the gate goes green while proving nothing.
///
/// Absence-from-output has three causes -- dropped on purpose, out of scope this run, or
/// never reached -- and only the first licenses a removal. The contrast half of this test
/// is load-bearing: it pins that prune still fires for a value missing from a table the
/// run DID emit, so the fix cannot be satisfied by disabling prune altogether. ~keep
#[test]
fn poly_merge_never_prunes_a_table_a_scoped_run_did_not_emit() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let all_languages = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"docs/assets/**\", \"target/**\"]\n\n\
                      [engines.ruff.lint]\nselect = [\"E\", \"F\"]\n"
            .to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[all_languages], base, true).expect("all-languages run");

    // `--lang java`: no `[engines.ruff.lint]` at all, and `docs/assets/**` dropped from a
    // table this run DOES emit.
    let scoped = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[scoped], base, true).expect("scoped run");

    let after = std::fs::read_to_string(base.join("poly.toml")).expect("read after scoped run");
    assert!(
        after.contains("\"E\"") && after.contains("\"F\""),
        "a scoped run must not empty a lint selection it was never asked to generate; got:\n{after}"
    );
    assert!(
        !after.contains("select = []"),
        "an emptied `select` is a linter that checks nothing while still exiting green; got:\n{after}"
    );
    assert!(
        !after.contains("docs/assets/**"),
        "prune must still fire for a value missing from a table the run DID emit; got:\n{after}"
    );
}

/// The `poly.toml` prune baseline must be determinable from the repository alone,
/// identically on a fresh clone and on the machine that generated it -- the same
/// #80-shaped reproducibility property already covered for scaffold ownership in
/// `ownership_of_an_unmarkable_file_survives_a_cache_less_fresh_clone`.
///
/// The baseline used to live at gitignored `.alef/toml-merge-provenance.json`, so a
/// fresh clone or CI checkout never had it and the prune step could never fire there,
/// no matter how long a value had been gone from alef's own template -- this is
/// exactly the liter-llm `docs/assets/**` / `docs/snippets/**` staleness that had to
/// be removed by hand in `12b1d0a69` instead of pruning itself.
///
/// Deleting the whole `.alef/` cache between the baseline-establishing run and the
/// pruning run is the load-bearing step -- it is what a fresh clone *is*. Without it
/// the assertion would pass whether or not the baseline is committed, and prove
/// nothing. ~keep
#[test]
fn poly_merge_prunes_a_stale_value_after_a_cache_less_fresh_clone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let first_generation = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"docs/assets/**\", \"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[first_generation], base, true).expect("first scaffold run");

    let record = base.join(".alef-toml-merge-provenance.toml");
    assert!(
        record.exists(),
        "establishing a merge baseline must leave a committable record"
    );

    std::fs::remove_dir_all(base.join(".alef")).ok();
    assert!(!base.join(".alef").exists(), "sanity: the machine-local cache is gone");

    // Simulate alef dropping `docs/assets/**` from its own EXCLUDES, on a checkout
    // that carries only the committed provenance record.
    let second_generation = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[second_generation], base, true).expect("second scaffold run");
    let after_second = std::fs::read_to_string(base.join("poly.toml")).expect("read after second run");
    assert!(
        !after_second.contains("docs/assets/**"),
        "a checkout carrying only the committed record must still prune a value alef stopped \
             emitting; got:\n{after_second}"
    );
    assert!(
        after_second.contains("target/**"),
        "a value alef still emits must survive; got:\n{after_second}"
    );
}

/// Negative control for the prune fix above: a value the CONSUMER hand-added to
/// `poly.toml` -- never alef's own generated output -- must survive the same
/// cache-less-fresh-clone scenario. A prune baseline that pruned everything on a
/// fresh clone would pass the positive test above while destroying user config; this
/// is what tells the two apart.
#[test]
fn poly_merge_never_prunes_a_consumer_value_after_a_cache_less_fresh_clone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let existing = "[discovery]\nexclude = [\"packages/**\"]\n";
    std::fs::write(base.join("poly.toml"), existing).expect("write existing, consumer-authored config");

    let generated = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(std::slice::from_ref(&generated), base, true).expect("first scaffold run");

    std::fs::remove_dir_all(base.join(".alef")).ok();
    assert!(!base.join(".alef").exists(), "sanity: the machine-local cache is gone");

    write_scaffold_files_with_overwrite(&[generated], base, true).expect("second scaffold run");
    let merged = std::fs::read_to_string(base.join("poly.toml")).expect("read merged config");
    assert!(
        merged.contains("packages/**"),
        "a value alef never generated must never be pruned, on a fresh clone or otherwise; \
             got:\n{merged}"
    );
}

/// The critical safety property: a value alef never once generated --
/// standing in for a consumer's own `[workspace.poly] exclude` entry --
/// must survive indefinitely, across any number of scaffold runs, even
/// though it never appears in any of alef's own generated content. The
/// prune step only ever removes values recorded straight from a *prior
/// run's generated output*, never values merely present in `existing`;
/// a value that was never alef's proposal is therefore never a candidate,
/// regardless of how many runs pass or what alef's template does next.
#[test]
fn poly_merge_never_prunes_a_value_alef_never_generated() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let existing = "[discovery]\nexclude = [\"packages/**\"]\n";
    std::fs::write(base.join("poly.toml"), existing).expect("write existing, consumer-authored config");

    for _ in 0..3 {
        let generated = GeneratedFile {
            path: PathBuf::from("poly.toml"),
            content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
            generated_header: true,
        };
        write_scaffold_files_with_overwrite(&[generated], base, true).expect("scaffold run");
    }

    let merged = std::fs::read_to_string(base.join("poly.toml")).expect("read merged config");
    assert!(
        merged.contains("packages/**"),
        "a value alef never generated must never be pruned, no matter how many runs pass; got:\n{merged}"
    );
}

/// Disclosed limitation, made explicit as a test rather than left only in
/// prose: pruning only ever prevents *future* drift starting from the
/// first run that establishes a baseline in a given working copy. A value
/// that went stale *before* alef ever recorded a baseline here -- the
/// exact shape of the already-reported damage in existing consumer repos
/// -- is not retroactively cleaned up; there is nothing recorded to
/// compare against, so nothing is removed, which is the same
/// degrade-safely-to-no-op behaviour as the overwrite guard's ownership
/// check when no local record exists.
#[test]
fn poly_merge_does_not_retroactively_prune_pre_existing_staleness_without_a_baseline() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    // A value that leaked in before this mechanism ever ran -- no
    // `.alef-toml-merge-provenance.toml` record exists for it.
    let existing = "[discovery]\nexclude = [\"docs/assets/**\", \"target/**\"]\n";
    std::fs::write(base.join("poly.toml"), existing).expect("write existing, already-stale config");

    let generated = GeneratedFile {
        path: PathBuf::from("poly.toml"),
        content: "[discovery]\nexclude = [\"target/**\"]\n".to_owned(),
        generated_header: true,
    };
    write_scaffold_files_with_overwrite(&[generated], base, true).expect("scaffold run");

    let merged = std::fs::read_to_string(base.join("poly.toml")).expect("read merged config");
    assert!(
        merged.contains("docs/assets/**"),
        "with no recorded baseline, pre-existing staleness must survive untouched (documented \
             limitation, not a bug); got:\n{merged}"
    );
}

/// `normalize_content` must strip trailing whitespace from `.rs` files even
/// when rustfmt rejects them — e.g. cextendr `lib.rs` files use the
/// `name: T = "default"` parameter-default syntax that rustfmt cannot
/// parse, so it falls back to the raw codegen output. Without a final
/// whitespace pass, the raw output's trailing-whitespace blank lines
/// (e.g. `    \n` between `#[must_use]` and `pub fn …`) survive into the
/// finalised `alef:hash`, and prek's `trailing-whitespace` hook then
/// rewrites the file post-hash, breaking `alef verify`.
#[test]
fn test_normalize_content_strips_trailing_whitespace_when_rustfmt_fails() {
    let path = PathBuf::from("packages/r/src/rust/src/lib.rs");
    let content = "extendr_module! {\n    fn convert(\n    \n        title: String = \"\",\n    );\n}\n";
    let normalized = normalize_content(std::path::Path::new("."), &path, content);
    for (i, line) in normalized.lines().enumerate() {
        assert_eq!(
            line.trim_end(),
            line,
            "line {i} has trailing whitespace after normalize: {line:?}"
        );
    }
    assert!(normalized.ends_with('\n'), "must end with newline");
}

/// `sweep_orphans` must delete alef-marked files that aren't in the keep set,
/// preserve user-owned files (no marker), and preserve files that are in the
/// keep set even if they have the marker.
#[test]
fn test_sweep_orphans_removes_only_alef_marked_files_outside_keep_set() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let nested = base.join("e2e/elixir/test");
    std::fs::create_dir_all(&nested).expect("mkdir");

    let alef_marker = "# This file is auto-generated by alef — DO NOT EDIT.\n# alef:hash:abc\n";
    let kept = nested.join("keep_test.exs");
    let orphan = nested.join("orphan_test.exs");
    let user_owned = nested.join("user_helper.exs");

    std::fs::write(&kept, format!("{alef_marker}defmodule Keep do\nend\n")).unwrap();
    std::fs::write(&orphan, format!("{alef_marker}defmodule Orphan do\nend\n")).unwrap();
    std::fs::write(&user_owned, "defmodule UserHelper do\nend\n").unwrap();

    let mut keep = std::collections::HashSet::new();
    keep.insert(kept.clone());

    let removed = sweep_orphans(&[base.to_path_buf()], &keep).expect("sweep ok");
    assert_eq!(removed, 1, "should remove exactly one orphan");
    assert!(kept.exists(), "kept alef-marked file must remain");
    assert!(!orphan.exists(), "orphan alef-marked file must be removed");
    assert!(user_owned.exists(), "user-owned (no marker) file must remain");
}

/// `sweep_orphans` must skip dependency / build directories (target, node_modules,
/// _build, deps, vendor, build, dist, .git, .venv) so it never deletes anything
/// inside a vendored or compiled tree.
#[test]
fn test_sweep_orphans_skips_dependency_directories() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let alef_marker = "// auto-generated by alef\n// alef:hash:def\n";
    for skip_dir in ["target", "node_modules", "_build", "vendor"] {
        let nested = base.join(skip_dir).join("nested");
        std::fs::create_dir_all(&nested).expect("mkdir");
        std::fs::write(nested.join("orphan.rs"), alef_marker).unwrap();
    }
    let keep: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
    let removed = sweep_orphans(&[base.to_path_buf()], &keep).expect("sweep ok");
    assert_eq!(removed, 0, "must not descend into dependency directories");
}

#[test]
fn targeted_e2e_sweep_ignores_snippet_outputs_nested_under_e2e_root() {
    let base = PathBuf::from("/workspace");
    let e2e_root = base.join("e2e");
    let snippet_root = e2e_root.join("ruby");
    let outputs = vec![snippet_root.join(".alef-snippet-coverage.json")];

    let roots = targeted_e2e_sweep_roots(&outputs, &e2e_root, Some(&snippet_root));

    assert!(roots.is_empty(), "snippet-only output must not authorize an e2e sweep");
}

#[test]
fn targeted_e2e_sweep_includes_only_languages_with_current_e2e_outputs() {
    let base = PathBuf::from("/workspace");
    let e2e_root = base.join("e2e");
    let snippet_root = base.join("docs/snippets-generated");
    let outputs = vec![
        e2e_root.join("ruby/spec/example_spec.rb"),
        snippet_root.join("ruby/api/example.md"),
    ];

    let roots = targeted_e2e_sweep_roots(&outputs, &e2e_root, Some(&snippet_root));

    assert_eq!(roots, [e2e_root.join("ruby/spec")]);
}

#[test]
fn targeted_e2e_sweep_preserves_specs_when_only_scaffold_and_snippets_are_generated() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let e2e_root = directory.path().join("e2e");
    let snippet_root = directory.path().join("docs/snippets-generated");
    let spec_directory = e2e_root.join("ruby/spec");
    std::fs::create_dir_all(&spec_directory).expect("create spec directory");
    let existing_spec = spec_directory.join("existing_spec.rb");
    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    std::fs::write(
        &existing_spec,
        format!("# alef:hash:{HASH}\n# This file is auto-generated by alef — DO NOT EDIT.\n"),
    )
    .expect("write existing spec");
    let outputs = vec![
        e2e_root.join("ruby/Gemfile"),
        snippet_root.join("ruby/http/create_item.md"),
        snippet_root.join(".alef-snippet-coverage.json"),
    ];
    let keep = outputs.iter().cloned().collect();

    let roots = targeted_e2e_sweep_roots(&outputs, &e2e_root, Some(&snippet_root));
    let removed = sweep_orphans(&roots, &keep).expect("sweep targeted outputs");

    assert!(
        roots.is_empty(),
        "top-level scaffolding and snippets own no E2E test subtree"
    );
    assert_eq!(removed, 0);
    assert!(
        existing_spec.exists(),
        "an ungenerated E2E subtree must remain untouched"
    );
}

#[test]
fn managed_toml_scaffold_replaces_marked_content_and_records_ownership() {
    let directory = tempfile::tempdir().expect("temporary directory");
    let manifest = directory.path().join("crates/sample-py/Cargo.toml");
    std::fs::create_dir_all(manifest.parent().expect("manifest parent")).expect("create manifest directory");
    std::fs::write(
        &manifest,
        "# This file is auto-generated by alef — DO NOT EDIT.\n# alef:hash:old\n\
             [package]\nname = \"old-name\"\n\n[lints.clippy]\nunwrap_used = \"deny\"\n",
    )
    .expect("write existing manifest");
    let files = vec![crate::core::backend::GeneratedFile {
        path: PathBuf::from("crates/sample-py/Cargo.toml"),
        content: "[package]\nname = \"sample-py\"\nversion = \"1.0.0\"\n".into(),
        generated_header: true,
    }];

    let written = write_scaffold_files(&files, directory.path()).expect("refresh managed manifest");
    let refreshed = std::fs::read_to_string(&manifest).expect("read refreshed manifest");

    assert_eq!(written, 1);
    assert!(refreshed.contains("auto-generated by alef"), "{refreshed}");
    assert!(refreshed.contains("name = \"sample-py\""), "{refreshed}");
    assert!(!refreshed.contains("[lints.clippy]"), "{refreshed}");
    assert!(!refreshed.contains("unwrap_used = \"deny\""), "{refreshed}");
    let grouped = vec![(crate::core::config::Language::Rust, files)];
    assert!(
        diff_files(&grouped, directory.path())
            .expect("diff managed manifest")
            .is_empty()
    );
}

/// Regression: a file that contains loose "auto-generated" or "DO NOT EDIT"
/// markers but lacks the `alef:hash:` line must NOT be deleted by
/// `sweep_orphans`. This protects consumer-vendored files such as cgo headers.
#[test]
fn sweep_orphans_preserves_loose_marker_file_without_hash() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let include_dir = base.join("packages/go/include");
    std::fs::create_dir_all(&include_dir).expect("mkdir");

    let vendored = include_dir.join("sample_crawler.h");
    std::fs::write(
        &vendored,
        "// DO NOT EDIT — vendored cgo header\n#ifndef FOO_H\n#define FOO_H\n\ntypedef void CrawlEngine;\n\n#endif\n",
    )
    .unwrap();

    let keep: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
    let removed = sweep_orphans(&[base.to_path_buf()], &keep).expect("sweep ok");
    assert_eq!(removed, 0, "vendored file without alef:hash must not be deleted");
    assert!(vendored.exists(), "vendored cgo header must survive sweep_orphans");
}

/// Positive path: a file that contains the `alef:hash:` line IS alef-owned
/// and must be deleted by `sweep_orphans` when not in the keep set.
#[test]
fn sweep_orphans_removes_file_with_alef_hash() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let out_dir = base.join("e2e/rust/src");
    std::fs::create_dir_all(&out_dir).expect("mkdir");

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
    let alef_file = out_dir.join("lib.rs");
    std::fs::write(
        &alef_file,
        format!("// This file is auto-generated by alef — DO NOT EDIT.\n// alef:hash:{HASH}\npub fn hello() {{}}\n"),
    )
    .unwrap();

    let keep: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
    let removed = sweep_orphans(&[base.to_path_buf()], &keep).expect("sweep ok");
    assert_eq!(removed, 1, "alef-owned file not in keep set must be deleted");
    assert!(!alef_file.exists(), "alef:hash file must be removed by sweep_orphans");
}

/// `collect_alef_headered_paths` must return all alef-headered files under
/// the given root and skip user-owned (no marker) files.
#[test]
fn test_collect_alef_headered_paths_finds_headered_files() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let lang_dir = base.join("python");
    std::fs::create_dir_all(&lang_dir).expect("mkdir");

    let alef_marker = "# This file is auto-generated by alef — DO NOT EDIT.\n# alef:hash:abc123\nprint('hello')\n";
    let user_file = "print('user code')\n";

    let headered = lang_dir.join("test_chat.py");
    let plain = lang_dir.join("conftest.py");
    std::fs::write(&headered, alef_marker).unwrap();
    std::fs::write(&plain, user_file).unwrap();

    let collected = collect_alef_headered_paths(base);
    assert!(collected.contains(&headered), "alef-headered file must be collected");
    assert!(!collected.contains(&plain), "user-owned file must not be collected");
}

/// `collect_alef_headered_paths` on a non-existent root must return an
/// empty set without panicking.
#[test]
fn test_collect_alef_headered_paths_missing_root_returns_empty() {
    let paths = collect_alef_headered_paths(std::path::Path::new("/nonexistent/test_apps"));
    assert!(paths.is_empty(), "missing root must yield empty set");
}

/// Regression for #524: `collect_alef_headered_paths` must find an
/// alef-headered file that is missing its `alef:hash:` line. Matching on
/// `extract_hash(..).is_some()` instead of the marker (the pre-fix
/// behaviour) makes an already-unstamped file permanently invisible to
/// this scan, which is exactly how a stripped file stays stripped
/// forever.
#[test]
fn test_collect_alef_headered_paths_finds_files_missing_hash() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let lang_dir = base.join("java");
    std::fs::create_dir_all(&lang_dir).expect("mkdir");

    let headered_no_hash = "// This file is auto-generated by alef — DO NOT EDIT.\npublic class Foo {}\n";
    let headered_path = lang_dir.join("Foo.java");
    std::fs::write(&headered_path, headered_no_hash).unwrap();

    let collected = collect_alef_headered_paths(base);
    assert!(
        collected.contains(&headered_path),
        "a headered file missing its alef:hash: line must still be collected, got: {collected:?}"
    );
}

/// Regression for #524: `finalize_hashes_sweeping` must re-stamp an
/// alef-headered, hash-less file found on disk under `roots` even when
/// that file's path is absent from the caller-supplied `paths` set. This
/// is the exact scenario a language dropped from the per-language cache
/// (`generation::generate`) produces: its output is never added to
/// `current_gen_paths`, so plain `finalize_hashes` would leave it
/// unstamped forever.
#[test]
fn test_finalize_hashes_sweeping_restamps_file_absent_from_explicit_path_set() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("java");
    std::fs::create_dir_all(&root).expect("mkdir");

    let stripped_content = "// This file is auto-generated by alef — DO NOT EDIT.\npublic class Foo {}\n";
    let cached_language_file = root.join("Foo.java");
    std::fs::write(&cached_language_file, stripped_content).unwrap();

    // Simulate a run whose in-memory tracking never saw this file at all
    // (e.g. its language hit the per-language cache and was dropped from
    // `bindings` before `current_gen_paths` was built).
    let explicit_paths: std::collections::HashSet<std::path::PathBuf> = std::collections::HashSet::new();
    let roots = vec![dir.path().to_path_buf()];
    let sources_hash = "sources";
    let alef_toml_bytes = b"[workspace]\nlanguages = [\"java\"]\n";

    let updated = finalize_hashes_sweeping(
        &explicit_paths,
        &roots,
        &Default::default(),
        sources_hash,
        alef_toml_bytes,
    )
    .expect("sweep ok");
    assert_eq!(updated, 1, "the swept, previously-unstamped file must be finalized");

    let after = std::fs::read_to_string(&cached_language_file).expect("read after sweep");
    assert!(
        crate::core::hash::extract_hash(&after).is_some(),
        "file discovered only via the roots sweep must carry an alef:hash: line, got:\n{after}"
    );
}

/// `finalize_hashes_sweeping` must not double-count a file present in
/// both the explicit `paths` set and the `roots` sweep -- the union is a
/// `HashSet`, so it is stamped exactly once either way.
#[test]
fn test_finalize_hashes_sweeping_does_not_duplicate_explicitly_tracked_file() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path().join("python");
    std::fs::create_dir_all(&root).expect("mkdir");

    let content = "# This file is auto-generated by alef — DO NOT EDIT.\nprint('hi')\n";
    let file_path = root.join("mod.py");
    std::fs::write(&file_path, content).unwrap();

    let explicit_paths: std::collections::HashSet<std::path::PathBuf> = std::iter::once(file_path.clone()).collect();
    let roots = vec![dir.path().to_path_buf()];

    let updated = finalize_hashes_sweeping(
        &explicit_paths,
        &roots,
        &Default::default(),
        "sources",
        b"[workspace]\n",
    )
    .expect("sweep ok");
    assert_eq!(updated, 1, "one physical file must produce exactly one update");
}

/// End-to-end regression for #524's documented two-pass design: a file
/// written by `write_files_report` (headered, no hash yet by design) must
/// carry an `alef:hash:` line once `finalize_hashes` runs over its path,
/// matching what every real pipeline caller does.
#[test]
fn test_write_then_finalize_stamps_hash() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let files = vec![(
        crate::core::config::Language::Rust,
        vec![GeneratedFile {
            path: PathBuf::from("lib.rs"),
            content: "pub fn hello() {}\n".to_string(),
            generated_header: true,
        }],
    )];

    let report = write_files_report(&files, base).expect("write ok");
    let written_path = base.join("lib.rs");
    assert!(report.changed_paths.contains(&written_path));

    let after_write = std::fs::read_to_string(&written_path).expect("read after write");
    assert!(
        crate::core::hash::extract_hash(&after_write).is_none(),
        "write_files_report must not embed a hash before finalize_hashes runs"
    );

    let mut paths = std::collections::HashSet::new();
    paths.insert(written_path.clone());
    finalize_hashes(&paths, "sources", b"[workspace]\nlanguages = [\"rust\"]\n").expect("finalize ok");

    let after_finalize = std::fs::read_to_string(&written_path).expect("read after finalize");
    assert!(
        crate::core::hash::extract_hash(&after_finalize).is_some(),
        "a written file must carry an alef:hash: line after finalize_hashes, got:\n{after_finalize}"
    );
}
