//! `alef all` on a fresh clone removes the generated files a configuration change orphaned, and
//! no file alef did not write at that path or that was modified since (#1487).
//!
//! A fresh clone has no `.alef/`, so the previous-run manifests the ordinary orphan sweep compares
//! against do not exist.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const ORPHANS: &[&str] = &[
    "packages/csharp/FreshOrphans/Foo.cs",
    "packages/java/dev/sample/Foo.java",
    "packages/java/dev/sample/Baz.java",
    "packages/java/dev/sample/Qux.java",
];

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    fs::write(path, content).expect("write file");
}

fn append(root: &Path, relative: &str, addition: &str) {
    let content = fs::read_to_string(root.join(relative)).unwrap_or_else(|error| panic!("read {relative}: {error}"));
    write(root, relative, &format!("{content}{addition}"));
}

fn config(excluded: &str) -> String {
    format!(
        "[workspace]\nalef_version = \"{}\"\nlanguages = [\"ffi\", \"csharp\", \"java\"]\n\n\
         [workspace.package_metadata]\nlicense = \"MIT\"\nauthors = [\"Sample\"]\nrepository = \"https://example.invalid/sample\"\n\n\
         [[crates]]\nname = \"fresh-orphans\"\nsources = [\"src/lib.rs\"]\nversion_from = \"Cargo.toml\"\n\n\
         [crates.ffi]\nprefix = \"fo\"\n{excluded}\n\
         [crates.java]\npackage = \"dev.sample\"\n\n[crates.csharp]\nnamespace = \"FreshOrphans\"\n",
        env!("CARGO_PKG_VERSION")
    )
}

fn run(program: &str, directory: &Path, args: &[&str]) -> String {
    let output = Command::new(program)
        .current_dir(directory)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run {program}: {error}"));
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{program} {args:?} failed:\n{text}");
    text
}

fn git(directory: &Path, args: &[&str]) {
    let identity = ["-c", "user.name=test", "-c", "user.email=test@example.invalid"];
    let settings = ["-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null"];
    run("git", directory, &[&identity[..], &settings[..], args].concat());
}

#[test]
fn a_fresh_clone_removes_only_unmodified_generated_orphans() {
    let origin = tempfile::tempdir().expect("origin");
    let root = origin.path();
    write(
        root,
        "Cargo.toml",
        "[package]\nname = \"fresh-orphans\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[workspace]\nmembers = [\"crates/*\"]\n",
    );
    write(
        root,
        "src/lib.rs",
        "#[derive(Clone)]\npub struct Foo { pub value: String }\n#[derive(Clone)]\npub struct Bar { pub value: String }\n\
         #[derive(Clone)]\npub struct Baz { pub value: String }\n\
         #[derive(Clone)]\npub struct Qux { pub value: String }\n\
         pub fn read_qux(input: Qux) -> String { input.value }\n\
         pub fn read_foo(input: Foo) -> String { input.value }\n\
         pub fn read_bar(input: Bar) -> String { input.value }\n\
         pub fn read_baz(input: Baz) -> String { input.value }\n",
    );
    write(root, "LICENSE", "license text\n");
    write(root, "alef.toml", &config(""));
    git(root, &["init", "--quiet"]);
    run(env!("CARGO_BIN_EXE_alef"), root, &["all"]);
    for orphan in ORPHANS {
        assert!(root.join(orphan).is_file(), "fixture must generate {orphan}");
    }

    let record = fs::read_to_string(root.join(".alef-outputs.toml")).expect("output record");
    for orphan in ORPHANS {
        assert!(record.contains(orphan), "{orphan} must be recorded:\n{record}");
    }

    // `alef generate` or a failed run leaves entries behind the files; an output that is still this
    // run's render gets its hash back, whether the language is cache-skipped or regenerated.
    let stale: String = record
        .split_inclusive('\n')
        .map(|line| match line.split_once(" = \"") {
            Some((path, _)) if path.starts_with('"') => format!("{path} = \"stale\"\n"),
            _ => line.to_string(),
        })
        .collect();
    for args in [&["all"][..], &["all", "--clean"]] {
        write(root, ".alef-outputs.toml", &stale);
        let log = run(env!("CARGO_BIN_EXE_alef"), root, args);
        let healed = fs::read_to_string(root.join(".alef-outputs.toml")).expect("output record");
        let left: Vec<&str> = healed.lines().filter(|line| line.ends_with("\"stale\"")).collect();
        assert_eq!(left, Vec::<&str>::new(), "{args:?}:\n{log}");
    }

    // Files that look like orphans but that alef must not delete.
    let hand_written = "packages/csharp/FreshOrphans/HandWritten.cs";
    write(
        root,
        hand_written,
        "// written by a person\npublic class HandWritten {}\n",
    );
    let hand_edited = "packages/csharp/FreshOrphans/Baz.cs";
    let generated = fs::read_to_string(root.join(hand_edited)).expect("generated Baz.cs");
    write(root, hand_edited, &format!("{generated}// a local addition\n"));
    let marker_only = "packages/java/dev/sample/MarkerOnly.java";
    write(
        root,
        marker_only,
        "// This file is auto-generated by alef. DO NOT EDIT.\nclass MarkerOnly {}\n",
    );
    // An unedited copy carries a valid hash; only the record tells it from an output.
    let copy = "packages/csharp/FreshOrphans/Copy.cs";
    fs::copy(root.join(ORPHANS[0]), root.join(copy)).expect("copy Foo.cs");
    // Listed and unmodified, but under the root of a language that is not configured.
    let unconfigured = "packages/wasm/Listed.cs";
    write(
        root,
        unconfigured,
        &fs::read_to_string(root.join(ORPHANS[0])).expect("Foo.cs"),
    );
    let record = fs::read_to_string(root.join(".alef-outputs.toml")).expect("output record");
    let entry = record
        .lines()
        .find(|line| line.contains(ORPHANS[0]))
        .expect("Foo.cs entry")
        .replace(ORPHANS[0], unconfigured);
    let record = record.replacen("[outputs]\n", &format!("[outputs]\n{entry}\n"), 1);
    write(root, ".alef-outputs.toml", &record);
    // `alef sync-versions` and `alef init` stamp the whole tree, which gives a hand edit a valid hash.
    let restamped = "packages/java/dev/sample/Qux.java";
    append(root, restamped, "// a local addition\n");
    alef::cli::pipeline::finalize_hashes_after_tree_format(&Default::default(), root, "", &[]).expect("stamp the tree");
    // With its hash line gone an edited file has nothing left to mismatch, so the next run stamps it.
    let unhashed = "packages/java/dev/sample/Baz.java";
    let generated = fs::read_to_string(root.join(unhashed)).expect("generated Baz.java");
    let stripped: String = generated
        .split_inclusive('\n')
        .filter(|line| !line.contains("alef:hash:"))
        .collect();
    assert_ne!(stripped, generated, "fixture must remove a hash line");
    write(root, unhashed, &format!("{stripped}// a local addition\n"));
    git(root, &["add", "--all"]);
    git(root, &["commit", "--quiet", "--message", "generated"]);

    let kept = [
        hand_written,
        hand_edited,
        marker_only,
        copy,
        unconfigured,
        restamped,
        unhashed,
    ];
    let excluded = config(
        "exclude_types = [\"Foo\", \"Baz\", \"Qux\"]\nexclude_functions = [\"read_foo\", \"read_baz\", \"read_qux\"]\n",
    );

    // A binary lacking an extension that wrote the recorded files cannot tell what is orphaned.
    let (_unknown, checkout) = clone_of(root, "false");
    write(&checkout, "alef.toml", &excluded);
    let record = fs::read_to_string(checkout.join(".alef-outputs.toml")).expect("output record");
    let record = record.replacen("extensions = [", "extensions = [\"absent-extension\", ", 1);
    write(&checkout, ".alef-outputs.toml", &record);
    let log = run(env!("CARGO_BIN_EXE_alef"), &checkout, &["all"]);
    assert_eq!(deleted_files(&checkout), Vec::<String>::new(), "{log}");

    // `core.autocrlf`, on by default with Git for Windows, checks the files out with CRLF.
    for autocrlf in ["false", "true"] {
        let (_clone, checkout) = clone_of(root, autocrlf);
        let edited = fs::read_to_string(checkout.join(hand_edited)).expect("edited Baz.cs");
        write(&checkout, "alef.toml", &excluded);
        let log = run(env!("CARGO_BIN_EXE_alef"), &checkout, &["all", "--clean"]);
        let mut expected: Vec<&str> = ORPHANS.iter().copied().filter(|path| !kept.contains(path)).collect();
        expected.push("packages/csharp/FreshOrphans/Qux.cs");
        expected.sort_unstable();
        assert_eq!(deleted_files(&checkout), expected, "{log}");

        // Committing what the first run left must not turn a kept file into a removable one.
        git(&checkout, &["add", "--all"]);
        git(&checkout, &["commit", "--quiet", "--message", "regenerated"]);
        let log = run(env!("CARGO_BIN_EXE_alef"), &checkout, &["all", "--clean"]);
        assert_eq!(deleted_files(&checkout), Vec::<String>::new(), "{log}");
        for kept in kept {
            assert!(checkout.join(kept).is_file(), "{kept} must survive:\n{log}");
        }
        // Formatting may normalize a CRLF checkout's line endings; the text is what must survive.
        let text = |content: &str| content.replace("\r\n", "\n");
        assert_eq!(
            text(&fs::read_to_string(checkout.join(hand_edited)).expect("Baz.cs")),
            text(&edited),
            "a run must not re-stamp an edited file it did not emit"
        );
        assert!(checkout.join("packages/csharp/FreshOrphans/Bar.cs").is_file(), "{log}");
    }
}

fn clone_of(origin: &Path, autocrlf: &str) -> (tempfile::TempDir, PathBuf) {
    let clone = tempfile::tempdir().expect("clone");
    let checkout = clone.path().join("checkout");
    run(
        "git",
        clone.path(),
        &[
            "clone",
            "--quiet",
            "--config",
            &format!("core.autocrlf={autocrlf}"),
            origin.to_str().expect("utf-8"),
            "checkout",
        ],
    );
    (clone, checkout)
}

fn deleted_files(checkout: &Path) -> Vec<String> {
    run("git", checkout, &["ls-files", "--deleted"])
        .lines()
        .map(str::to_string)
        .collect()
}
