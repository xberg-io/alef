use super::*;

/// THE core regression test: a pre-existing, unmarked file at a path alef has
/// never emitted before must survive a `generated_header: true` write
/// byte-for-byte, and must NOT gain an `alef:hash:` marker. Without the
/// ownership guard in `write_scaffold_files_report`, this fails — the write
/// path stamps the alef header onto the hand-written body unconditionally
/// (reproducing the Go half of the crawlberg incident exactly: alef's
/// generated content for `helpers_test.go` happened to be byte-identical to
/// the hand-written file, so the only visible change was the new header).
#[test]
fn pre_existing_unmarked_file_at_unrecorded_path_survives_untouched_and_unstamped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("e2e/go/helpers_test.go");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");

    let hand_written =
        "package e2e_test\n\n// jsonString is hand-rolled here.\nfunc jsonString(v any) string { return \"\" }\n";
    std::fs::write(&target, hand_written).expect("seed hand-written file");

    let generated = GeneratedFile {
        path: target_relative,
        content: hand_written.to_owned(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    let after = std::fs::read_to_string(&target).expect("read after");
    assert_eq!(
        after, hand_written,
        "a path alef has never recorded as its own output must be left byte-for-byte untouched"
    );
    assert!(
        extract_hash(&after).is_none(),
        "a file alef never authored must never gain an alef:hash: marker, got:\n{after}"
    );
    assert_eq!(report.changed_count(), 0, "a refused write must not count as a change");
}

#[test]
fn pre_existing_unmarked_manifest_is_not_claimed_or_merged() {
    let dir = tempfile::tempdir().expect("tempdir");
    let target_relative = PathBuf::from("crates/sample-ffi/Cargo.toml");
    let target = dir.path().join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("create parent");
    let hand_written = "[package]\nname = \"hand-written\"\n";
    std::fs::write(&target, hand_written).expect("seed hand-written manifest");
    let generated = GeneratedFile {
        path: target_relative,
        content: "[package]\nname = \"generated\"\n".to_string(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], dir.path(), true).expect("write report");

    assert_eq!(std::fs::read_to_string(target).expect("read manifest"), hand_written);
    assert_eq!(report.changed_count(), 0);
}

/// The ownership guard must not fire on a path alef is physically unable to stamp,
/// *provided* alef has a durable committed record of having owned it before
/// ([`crate::cli::cache::is_scaffold_owned_path`]).
///
/// `ensure_generated_header` only knows a comment syntax for a fixed extension set;
/// everything else (`.md` above all) is returned unchanged, so an alef-authored
/// README never carries a marker no matter how many times it is regenerated. Keying
/// the guard on the marker alone would therefore read every generated README as
/// foreign content and freeze it permanently on the first run after this guard ships
/// -- the ownership-manifest record (populated by this write path itself the first
/// time it creates or confirms a path) is what lets a genuinely alef-owned unmarkable
/// file keep regenerating instead.
#[test]
fn unstampable_generated_file_is_still_regenerated_when_alef_owns_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("README.md");
    let target = base.join(&target_relative);
    std::fs::write(&target, "# Stale generated README\n").expect("seed previous output");
    crate::cli::cache::record_scaffold_owned_path(base, &target).expect("seed ownership record");

    let regenerated = "# Regenerated README\n";
    let generated = GeneratedFile {
        path: target_relative,
        content: regenerated.to_owned(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(&target).expect("read after"),
        regenerated,
        "a markdown file alef cannot stamp must still be regenerated once alef has a durable \
             ownership record for it -- a missing marker there is not evidence the file is foreign"
    );
    assert_eq!(report.changed_count(), 1);
}

/// `.R` is the conventional extension for an R script, and alef emits `install.R`,
/// `run_tests.R` and every `packages/r/R/*.R` with `generated_header: true`. The emit predicate
/// matched a lowercase `"r"` only, so `ensure_generated_header` returned all of them unstamped
/// and the write guard then froze them for want of a marker nothing had ever been emitting. ~keep
#[test]
fn an_uppercase_r_script_extension_still_receives_the_generated_header() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("test_apps/r/install.R");
    let generated = GeneratedFile {
        path: target_relative.clone(),
        content: "install.packages(\"htmltomarkdown\")\n".to_owned(),
        generated_header: true,
    };

    write_scaffold_files_report(&[generated], base, true).expect("write ok");

    let written = std::fs::read_to_string(base.join(&target_relative)).expect("read after");
    assert!(
        crate::core::hash::content_has_alef_marker(&written),
        "an uppercase-.R script must be stamped like its lowercase spelling: {written:?}"
    );
    assert!(
        written.starts_with('#'),
        "the marker must use R's own `#` line-comment syntax: {written:?}"
    );
}

/// A content-embedded marker proves ownership on an unmarkable extension even with
/// NO ownership record at all -- e.g. a fresh clone with `docs/render.rs`-style
/// pages, which self-mark with an HTML-comment header (`<!-- ... auto-generated by
/// alef ... -->`) outside `ensure_generated_header`/`marker_comment_style`'s
/// extension-keyed mechanism entirely. Gating the marker check on "is this a
/// markable extension" would misread this exact case as foreign and refuse to
/// regenerate a stale reference page forever on a cache-less checkout.
#[test]
fn unmarkable_extension_with_self_embedded_marker_regenerates_without_local_record() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("docs-site/api-c.md");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let stale = "<!-- This file is auto-generated by alef — DO NOT EDIT. -->\n\
                     <!-- alef:hash:0000000000000000000000000000000000000000000000000000000000000000 -->\n\n\
                     ## C API Reference v1.16.0\n";
    std::fs::write(&target, stale).expect("seed stale, self-marked page");
    assert!(
        !crate::cli::cache::is_scaffold_owned_path(base, &target),
        "sanity: no local ownership record must exist for this path"
    );

    let regenerated = "<!-- This file is auto-generated by alef — DO NOT EDIT. -->\n\n## C API Reference v1.17.1\n";
    let generated = GeneratedFile {
        path: target_relative,
        content: regenerated.to_owned(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    let after = std::fs::read_to_string(&target).expect("read after");
    assert!(
        after.contains("v1.17.1") && !after.contains("v1.16.0"),
        "a self-marked unmarkable file must regenerate on content-proven ownership alone, got:\n{after}"
    );
    assert_eq!(report.changed_count(), 1);
}

/// Counterpart to the above: an unstampable extension with NO durable ownership
/// record must be refused, not clobbered. This is the `packages/java/pom.xml`
/// incident -- `generated_header: true`, but `.xml` cannot carry a marker, so the
/// old guard exempted it from any check at all and silently overwrote hand-written
/// content the very first time alef saw that path.
///
/// This is a *live* case, not one the content-marker-first check already covers:
/// `src/scaffold/languages/java.rs`'s `pom.xml` generator embeds no
/// "auto-generated by alef"/"Generated by alef" text anywhere in its output
/// (unlike `docs::render::with_html_header`'s pages or README output, which
/// self-mark and so never need this fallback), so `has_marker` is always
/// `false` for it and `is_scaffold_owned_path` is the *only* thing standing
/// between a pre-existing `pom.xml` and a silent overwrite. It is not dead
/// code; removing it would reopen this exact incident. See
/// `cache::scaffold_owned_path_key`'s doc for the cross-`base_dir`-spelling
/// bug that made this fallback read as inert across real command sequences
/// even though it was always this test's guard, correctly, all along.
#[test]
fn unstampable_generated_file_with_no_ownership_record_is_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/java/pom.xml");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let hand_written = "<project><!-- hand-written, never alef's --></project>\n";
    std::fs::write(&target, hand_written).expect("seed hand-written pom.xml");

    let generated = GeneratedFile {
        path: target_relative,
        content: "<project><!-- alef-generated --></project>\n".to_owned(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(&target).expect("read after"),
        hand_written,
        "an unstampable extension with no durable ownership record must be left untouched"
    );
    assert_eq!(report.changed_count(), 0, "a refused write must not count as a change");
}

/// The narrowest tempting shape for an automatic adoption route, pinned as refused:
/// an unmarkable extension whose on-disk bytes are *already identical* to this run's
/// output. A content-equivalence predicate would adopt this — it is byte-for-byte the
/// case such a predicate is built for — and it must not, because those same bytes are
/// equally consistent with a hand-written `pom.xml` that happens to match. Ownership
/// is a fact about who authored the file, and content alone cannot recover it.
///
/// The remedy is `alef adopt <path>`, which shows a human the diff first. If this test
/// ever fails, an automatic adoption predicate has been reintroduced into the write
/// path; the fix is to remove it, not to relax this assertion. ~keep
#[test]
fn converged_unmarked_file_is_still_refused_rather_than_silently_adopted() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/java/pom.xml");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let identical = "<project><!-- identical to generated output --></project>\n";
    std::fs::write(&target, identical).expect("seed converged file");

    let generated = GeneratedFile {
        path: target_relative,
        content: identical.to_owned(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    let after = std::fs::read_to_string(&target).expect("read after");
    assert_eq!(
        after, identical,
        "content equivalence is not proof of authorship: a converged unmarked file must stay unstamped"
    );
    assert!(
        extract_hash(&after).is_none(),
        "no automatic route may stamp a file alef cannot prove it wrote, got:\n{after}"
    );
    assert_eq!(report.changed_count(), 0);
}

/// The axis the test above leaves open, and the one that was actually broken: a
/// converged unmarked file must not acquire an **ownership record** either.
///
/// Refusing to stamp and refusing to claim are different acts, and the write path used
/// to do the first while quietly doing the opposite of the second — its
/// "unchanged, nothing to do" branch called `record_scaffold_owned_path` for every
/// unmarkable path it found already converged. That is the rejected `bootstrap_owned`
/// predicate exactly, relocated from a predicate into the record: byte-equality with
/// generated output became a permanent licence to overwrite. Nothing observable
/// changed in that run, which is why a test asserting only on the file's contents and
/// `changed_count` passed throughout.
///
/// The consequence only shows up on the *next* run, so that is what this asserts: the
/// second pass carries different content, and it must still be refused. Since the
/// record is now committed to git, a claim minted here would not merely be wrong on
/// one machine — it would be distributed to every clone.
///
/// The target must be unmarkable AND `generated_header: false`, and `package.json` is
/// both. An earlier draft used `packages/java/pom.xml` with a header and passed against
/// the unsound code: alef stamps XML, so generated output carried a marker the
/// hand-written file lacked, the two never compared equal, and the run took the refusal
/// path instead of the claim path. It asserted against a case that was already safe —
/// which is the same defect it exists to catch, one level up. ~keep
#[test]
fn converged_unmarked_file_does_not_acquire_an_ownership_record() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/node/package.json");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let hand_written = "{\n  \"name\": \"hand-written-and-coincidentally-identical\"\n}\n";
    std::fs::write(&target, hand_written).expect("seed converged hand-written file");

    let converged = GeneratedFile {
        path: target_relative.clone(),
        content: hand_written.to_owned(),
        generated_header: false,
    };
    write_scaffold_files_report(&[converged], base, true).expect("write ok");

    assert!(
        !crate::cli::cache::is_scaffold_owned_path(base, &target),
        "a file that merely coincides with generated output must not be claimed as alef's"
    );
    assert!(
        !base.join(".alef-ownership.toml").exists(),
        "no ownership record may be created at all for a file nobody adopted"
    );

    let drifted = GeneratedFile {
        path: target_relative,
        content: "{\n  \"name\": \"alef-wants-something-else-now\"\n}\n".to_owned(),
        generated_header: false,
    };
    let second = write_scaffold_files_report(&[drifted], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(&target).expect("read after second run"),
        hand_written,
        "the first run's coincidence must not license the second run to clobber the file"
    );
    assert_eq!(
        second.refused_count(),
        1,
        "the second write must be refused, not silent"
    );
}

/// alef #80: ownership of an unmarkable file must be determinable from the repository
/// alone, identically on a fresh clone and on the machine that generated it.
///
/// The record used to live at `.alef/scaffold-owned-paths.manifest`, under the very
/// directory alef writes into every consumer's `.gitignore`
/// (`cli::pipeline::extract::gitignore::ensure_gitignore`). Ownership was therefore a
/// property of one developer's disk: CI and a fresh clone refused regenerating files
/// that the warm machine rewrote without complaint, and no amount of committing could
/// close the gap because the evidence was ignored by construction.
///
/// Deleting the whole `.alef/` cache between the two runs is the load-bearing step —
/// it is what a fresh clone *is*. Without it the assertion would pass on the old code
/// too, and prove nothing. ~keep
#[test]
fn ownership_of_an_unmarkable_file_survives_a_cache_less_fresh_clone() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/typescript/package.json");
    let target = base.join(&target_relative);

    let created = GeneratedFile {
        path: target_relative.clone(),
        content: "{\n  \"name\": \"demo\",\n  \"version\": \"1.0.0\"\n}\n".to_owned(),
        generated_header: true,
    };
    let first = write_scaffold_files_report(&[created], base, true).expect("write ok");
    assert_eq!(first.changed_count(), 1, "sanity: alef must have created the file");

    let record = base.join(".alef-ownership.toml");
    assert!(
        record.exists(),
        "creating an unmarkable file must leave a committable record"
    );
    assert!(
        !base.join(".alef").join("scaffold-owned-paths.manifest").exists(),
        "the gitignored record must no longer be the place ownership is kept"
    );

    std::fs::remove_dir_all(base.join(".alef")).ok();
    assert!(!base.join(".alef").exists(), "sanity: the machine-local cache is gone");

    assert!(
        crate::cli::cache::is_scaffold_owned_path(base, &target),
        "a checkout carrying only committed files must still know alef owns this path"
    );

    let regenerated = GeneratedFile {
        path: target_relative,
        content: "{\n  \"name\": \"demo\",\n  \"version\": \"2.0.0\"\n}\n".to_owned(),
        generated_header: true,
    };
    let second = write_scaffold_files_report(&[regenerated], base, true).expect("write ok");

    assert_eq!(
        second.refused_count(),
        0,
        "a cache-less clone must not refuse alef's own file"
    );
    assert!(
        std::fs::read_to_string(&target)
            .expect("read after regen")
            .contains("2.0.0"),
        "the file must regenerate on the committed record alone"
    );
}

/// The refusal has to be *reported*, not merely performed. `refused_paths` is what
/// `report_refused_writes` turns into an actionable "run `alef adopt <path>`" line;
/// a guard that silently declines is the frozen-file failure mode that made a
/// permanently-refused `Cargo.toml` invisible in a real consumer tree. ~keep
#[test]
fn a_refused_write_is_recorded_in_the_report_so_adopt_can_be_pointed_at_it() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("crates/sample-ffi/Cargo.toml");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    std::fs::write(&target, "[package]\nname = \"hand-written\"\n").expect("seed");

    let generated = GeneratedFile {
        path: target_relative,
        content: "[package]\nname = \"generated\"\n".to_owned(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    assert_eq!(
        report.refused_paths.iter().collect::<Vec<_>>(),
        vec![&target],
        "the refused path must be surfaced, not just skipped"
    );
    assert_eq!(report.refused_count(), 1);
}

/// Happy-path counterpart: a file alef legitimately authored on a prior run
/// (and therefore already carries the marker on disk) is still updated
/// normally when its content changes. This proves the ownership guard does
/// not degrade into a blanket "never touch an existing file" rule.
#[test]
fn file_alef_already_owns_is_updated_normally_on_the_next_run() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("e2e/go/main_test.go");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");

    let prior_run_content = marked_content("package e2e_test\n\nfunc TestMain(m *testing.M) { m.Run() }\n");
    std::fs::write(&target, &prior_run_content).expect("seed prior alef output");
    assert!(
        content_has_alef_marker(&prior_run_content),
        "sanity: seed must carry the marker"
    );

    let generated = GeneratedFile {
        path: target_relative,
        content: "package e2e_test\n\nfunc TestMain(m *testing.M) { os.Exit(m.Run()) }\n".to_owned(),
        generated_header: true,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    let after = std::fs::read_to_string(&target).expect("read after");
    assert!(
        after.contains("os.Exit(m.Run())"),
        "a file alef already owns must be updated with this run's content, got:\n{after}"
    );
    assert_eq!(report.changed_count(), 1);
}

/// A brand-new path (nothing on disk yet) is written and stamped normally —
/// the guard only ever engages when there is pre-existing content to protect.
#[test]
fn brand_new_managed_file_is_written_and_stamped() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();

    let generated = GeneratedFile {
        path: PathBuf::from("e2e/go/robots_test.go"),
        content: "package e2e_test\n\nfunc TestRobots(t *testing.T) {}\n".to_owned(),
        generated_header: true,
    };

    write_scaffold_files_report(&[generated], base, true).expect("write ok");

    let after = std::fs::read_to_string(base.join("e2e/go/robots_test.go")).expect("read after");
    assert!(
        after.starts_with("// This file is auto-generated by alef"),
        "a genuinely new path must be stamped normally, got:\n{after}"
    );
}

/// The specific shape that broke in the incident: a generator target
/// directory containing a mix of alef-authored and hand-written files. Only
/// the alef-owned file may be touched; the hand-written sibling in the same
/// directory must survive completely untouched.
#[test]
fn mixed_directory_of_owned_and_hand_written_files_touches_only_the_owned_one() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let e2e_go_dir = base.join("e2e/go");
    std::fs::create_dir_all(&e2e_go_dir).expect("mkdir");

    let hand_written_path = e2e_go_dir.join("helpers_test.go");
    let hand_written =
        "package e2e_test\n\n// hand rolled, never alef's\nfunc jsonString(v any) string { return \"\" }\n";
    std::fs::write(&hand_written_path, hand_written).expect("seed hand-written sibling");

    let owned_path = e2e_go_dir.join("main_test.go");
    let owned_prior = marked_content("package e2e_test\n\nfunc TestMain(m *testing.M) { m.Run() }\n");
    std::fs::write(&owned_path, &owned_prior).expect("seed owned sibling");

    let files = vec![
        GeneratedFile {
            path: PathBuf::from("e2e/go/helpers_test.go"),
            content: hand_written.to_owned(),
            generated_header: true,
        },
        GeneratedFile {
            path: PathBuf::from("e2e/go/main_test.go"),
            content: "package e2e_test\n\nfunc TestMain(m *testing.M) { os.Exit(m.Run()) }\n".to_owned(),
            generated_header: true,
        },
    ];

    let report = write_scaffold_files_report(&files, base, true).expect("write ok");

    let hand_written_after = std::fs::read_to_string(&hand_written_path).expect("read hand-written after");
    assert_eq!(
        hand_written_after, hand_written,
        "the hand-written sibling in the same directory must survive untouched"
    );
    assert!(extract_hash(&hand_written_after).is_none(), "must not gain a marker");

    let owned_after = std::fs::read_to_string(&owned_path).expect("read owned after");
    assert!(
        owned_after.contains("os.Exit(m.Run())"),
        "the alef-owned sibling must still update, got:\n{owned_after}"
    );
    assert_eq!(
        report.changed_count(),
        1,
        "only the genuinely-owned sibling counts as changed"
    );
}

/// The zig/dart/swift incident: a `generated_header: false` scaffold seed on a
/// *markable* extension (`.dart`, `.swift`, `.zig`, ...) must never be silently
/// replaced once it exists on disk, even under `overwrite: true` -- not on first
/// hand-edit, and not on every subsequent run thereafter. Seeds never carry an
/// `alef:hash:` marker by design (see `write_scaffold_files_report`'s doc), so
/// "no marker" is the seed's permanent, intentional state, not a transient gap
/// that a durable ownership record could paper over the way it does for
/// unmarkable extensions.
#[test]
fn markable_seed_with_local_modifications_is_not_replaced_under_overwrite_true() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/dart/test/my_lib_test.dart");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");

    let hand_written_test = "import 'package:test/test.dart';\n\nvoid main() {\n  test('really checks something', () {\n    expect(computeAnswer(), equals(42));\n  });\n}\n";
    std::fs::write(&target, hand_written_test).expect("seed hand-edited test file");

    let placeholder_seed = GeneratedFile {
            path: target_relative,
            content: "import 'package:test/test.dart';\n\nvoid main() {\n  test('placeholder', () {\n    expect(1 + 1, equals(2));\n  });\n}\n".to_owned(),
            generated_header: false,
        };

    let report = write_scaffold_files_report(&[placeholder_seed], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(&target).expect("read after"),
        hand_written_test,
        "a generated_header: false seed's local modifications must survive overwrite: true"
    );
    assert_eq!(report.changed_count(), 0, "a refused write must not count as a change");
}

/// Counterpart to the dart preserve case above: when the target does not exist yet,
/// the seed must still be created normally -- the guard only ever protects a file
/// that is already there.
#[test]
fn dart_test_seed_is_created_when_the_target_is_absent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/dart/test/my_lib_test.dart");
    let seed_content = "import 'package:test/test.dart';\n\nvoid main() {\n  test('placeholder', () {\n    expect(1 + 1, equals(2));\n  });\n}\n";

    let placeholder_seed = GeneratedFile {
        path: target_relative.clone(),
        content: seed_content.to_owned(),
        generated_header: false,
    };

    let report = write_scaffold_files_report(&[placeholder_seed], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(base.join(&target_relative)).expect("read after"),
        seed_content,
        "an absent target must be created with exactly the seed's content"
    );
    assert_eq!(report.changed_count(), 1, "creating a new seed counts as a change");
    assert!(
        report.refused_paths.is_empty(),
        "creating a brand-new path must never be refused, got: {:?}",
        report.refused_paths
    );
}

/// Counterpart: when the target does not exist yet, the seed must still be created
/// normally — the guard only ever protects a file that is already there.
#[test]
fn zig_test_seed_is_created_when_the_target_is_absent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/zig/test/xberg_test.zig");
    let seed_content =
        "const xberg = @import(\"xberg\");\n\ntest \"xberg.version symbol resolves\" {\n    _ = &xberg.version;\n}\n";

    let placeholder_seed = GeneratedFile {
        path: target_relative.clone(),
        content: seed_content.to_owned(),
        generated_header: false,
    };

    let report = write_scaffold_files_report(&[placeholder_seed], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(base.join(&target_relative)).expect("read after"),
        seed_content,
        "an absent target must be created with exactly the seed's content"
    );
    assert_eq!(report.changed_count(), 1, "creating a new seed counts as a change");
    assert!(
        report.refused_paths.is_empty(),
        "creating a brand-new path must never be refused, got: {:?}",
        report.refused_paths
    );
}

/// `packages/swift/Package.swift` is create-only, so a manifest scaffolded before the `RustBridge`
/// target was pinned to Swift 5 language mode is repaired by the scaffold migrations instead of
/// the (refused) overwrite. Without the pin, swift-bridge's async bridge functions do not compile.
#[test]
fn scaffold_write_pins_an_existing_swift_manifest_rust_bridge_target() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let relative = PathBuf::from("packages/swift/Package.swift");
    let target = base.join(&relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let unpinned = "// swift-tools-version: 6.0\nimport PackageDescription\n\nlet package = Package(\n  name: \"Lib\",\n  targets: [\n    .target(\n      name: \"RustBridge\",\n      dependencies: [\"RustBridgeC\"],\n      path: \"Sources/RustBridge\",\n      linkerSettings: []\n    ),\n  ]\n)\n";
    std::fs::write(&target, unpinned).expect("seed unpinned manifest");

    let seed = GeneratedFile {
        path: relative.clone(),
        content: unpinned.to_owned(),
        generated_header: false,
    };
    write_scaffold_files_report(&[seed], base, false).expect("write ok");

    let after = std::fs::read_to_string(&target).expect("read after");
    assert!(
        after.contains("swiftSettings: [.swiftLanguageMode(.v5)],"),
        "the existing manifest's RustBridge target must be pinned to Swift 5 mode, got:\n{after}"
    );
    assert_eq!(
        after.matches(".swiftLanguageMode(").count(),
        1,
        "pinned exactly once, got:\n{after}"
    );
}

/// Counterpart: when the target does not exist yet, the swift seed must still be
/// created normally.
#[test]
fn swift_test_seed_is_created_when_the_target_is_absent() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/swift/Tests/RustLibTests/RustLibTests.swift");
    let seed_content = "import XCTest\n@testable import RustLib\n\nfinal class RustLibTests: XCTestCase {\n    func testModuleLoads() throws {\n        XCTAssertTrue(true)\n    }\n}\n";

    let placeholder_seed = GeneratedFile {
        path: target_relative.clone(),
        content: seed_content.to_owned(),
        generated_header: false,
    };

    let report = write_scaffold_files_report(&[placeholder_seed], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(base.join(&target_relative)).expect("read after"),
        seed_content,
        "an absent target must be created with exactly the seed's content"
    );
    assert_eq!(report.changed_count(), 1, "creating a new seed counts as a change");
    assert!(
        report.refused_paths.is_empty(),
        "creating a brand-new path must never be refused, got: {:?}",
        report.refused_paths
    );
}

/// The snippet-coverage ledger's exact failing sequence (alef bug report): a
/// pre-existing, unrecorded copy of `.alef-snippet-coverage.json` — the shape every
/// consumer tree is actually in, since the ledger predates write-time registration or
/// its only prior writes happened to leave content unchanged, which records nothing by
/// design (see `converged_unmarked_file_does_not_acquire_an_ownership_record` for that
/// half) — must still accept a write with different content, not be refused forever like
/// an ordinary unmarkable manifest at an unrecorded path would be.
#[test]
fn snippet_coverage_ledger_write_succeeds_without_a_prior_ownership_record() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("docs/snippets/.alef-snippet-coverage.json");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let stale = "{\n  \"expected\": [],\n  \"generated\": []\n}\n";
    std::fs::write(&target, stale).expect("seed stale, unrecorded ledger");
    assert!(
        !crate::cli::cache::is_scaffold_owned_path(base, &target),
        "sanity: no ownership record exists for this path yet"
    );

    let fresh = "{\n  \"expected\": [\"a\"],\n  \"generated\": [\"a\"]\n}\n";
    let generated = GeneratedFile {
        path: target_relative,
        content: fresh.to_owned(),
        generated_header: false,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(&target).expect("read after"),
        fresh,
        "the ledger must be rewritten with this run's freshly computed content"
    );
    assert_eq!(report.refused_count(), 0, "the ledger write must not be refused");
    assert_eq!(report.changed_count(), 1);
    assert!(
        crate::cli::cache::is_scaffold_owned_path(base, &target),
        "the write must durably register ownership so a future run needs no bootstrap help"
    );
}

/// Counterpart to the ledger test above, pinning the guard's general behaviour is
/// unchanged: a genuinely hand-written file at a path alef has no record of ever
/// owning is still refused, even when its extension is unmarkable exactly like the
/// ledger's. The distinguishing signal is the ledger's own reserved name — see
/// `e2e::snippets::is_snippet_coverage_manifest_path` — never "any unmarkable JSON at an
/// unrecorded path", which would reopen the `composer.json`/`package.json` incident this
/// guard exists to prevent.
#[test]
fn unrelated_unmarkable_json_at_unrecorded_path_is_still_refused() {
    let dir = tempfile::tempdir().expect("tempdir");
    let base = dir.path();
    let target_relative = PathBuf::from("packages/php/composer.json");
    let target = base.join(&target_relative);
    std::fs::create_dir_all(target.parent().expect("parent")).expect("mkdir");
    let hand_written = "{\n  \"name\": \"hand-written/never-alefs\"\n}\n";
    std::fs::write(&target, hand_written).expect("seed hand-written manifest");

    let generated = GeneratedFile {
        path: target_relative,
        content: "{\n  \"name\": \"alef-generated\"\n}\n".to_owned(),
        generated_header: false,
    };

    let report = write_scaffold_files_report(&[generated], base, true).expect("write ok");

    assert_eq!(
        std::fs::read_to_string(&target).expect("read after"),
        hand_written,
        "a hand-written file at a path alef does not own must survive untouched"
    );
    assert_eq!(
        report.refused_count(),
        1,
        "the write must be refused, not silently adopted"
    );
}
