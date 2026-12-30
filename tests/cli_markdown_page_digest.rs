//! `alef` without `poly` on `PATH`, against pages `poly` has formatted: an unchanged render keeps
//! the page and passes `verify`, and a changed one is reported stale (alef#1287).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Run the real binary with an empty `PATH`, so that neither `poly` nor any other tool is found.
fn run_alef_without_tools(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alef"))
        .current_dir(root)
        .env("PATH", "")
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run alef {args:?}: {error}"))
}

fn context(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

const SOURCE: &str = "/// Greet somebody.\npub fn greet(name: String) -> String {\n    name\n}\n";
const CARGO_TOML: &str =
    "[package]\nname = \"page-fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n";
const ALEF_TOML: &str = r#"
[workspace]
languages = ["python"]

[workspace.package_metadata]
license = "MIT"

[[crates]]
name = "page-fixture"
sources = ["src/lib.rs"]
version_from = "Cargo.toml"

[crates.python]
module_name = "page_fixture"
"#;

fn pages_under(root: &Path) -> Vec<PathBuf> {
    let mut pages = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir).expect("read directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|extension| extension == "md") {
                pages.push(path);
            }
        }
    }
    pages.sort();
    pages
}

/// Stand in for `poly`: change the page's layout and stamp the result, as `alef generate` does
/// after its formatting pass: the record seals the stamp of the formatted bytes.
fn format_and_restamp(root: &Path, page: &Path) -> String {
    let content = fs::read_to_string(page).expect("read page");
    let body = format!("{}\nFormatted.\n", alef::core::hash::strip_hash_line(&content));
    let stamped = alef::core::hash::inject_hash_line(&body, &alef::core::hash::compute_file_hash(&body));
    fs::write(page, &stamped).expect("write formatted page");
    let record = root.join(".alef-generation.toml");
    let sealed = fs::read_to_string(&record).expect("read record");
    let stamp = |content: &str| alef::core::hash::extract_hash(content).expect("stamped page");
    fs::write(&record, sealed.replace(&stamp(&content), &stamp(&stamped))).expect("reseal the page");
    stamped
}

#[test]
fn a_formatted_page_is_kept_and_verified_without_poly_until_its_render_changes() {
    let dir = tempfile::tempdir().expect("temporary workspace");
    let root = dir.path().canonicalize().expect("canonical workspace");
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(root.join("src/lib.rs"), SOURCE).expect("write source");
    fs::write(root.join("Cargo.toml"), CARGO_TOML).expect("write manifest");
    fs::write(root.join("alef.toml"), ALEF_TOML).expect("write config");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");

    let generated = run_alef_without_tools(&root, &["all"]);
    assert!(generated.status.success(), "{}", context(&generated));
    let page = pages_under(&root)
        .into_iter()
        .find(|path| fs::read_to_string(path).is_ok_and(|content| content.contains("Greet somebody")))
        .expect("a generated page documents the function");
    let record = fs::read_to_string(root.join(".alef-generation.toml")).expect("record written");
    assert!(record.contains("[pages]"), "{record}");

    // Every generated page, READMEs included, not only the one edited below.
    let marked: Vec<PathBuf> = pages_under(&root)
        .into_iter()
        .filter(|path| fs::read_to_string(path).is_ok_and(|content| alef::core::hash::extract_hash(&content).is_some()))
        .collect();
    assert!(marked.iter().any(|path| path.ends_with("README.md")), "{marked:?}");
    for other in marked.iter().filter(|path| **path != page) {
        format_and_restamp(&root, other);
    }
    let formatted = format_and_restamp(&root, &page);
    let verified = run_alef_without_tools(&root, &["verify"]);
    assert!(verified.status.success(), "{}", context(&verified));

    let regenerated = run_alef_without_tools(&root, &["docs"]);
    assert!(regenerated.status.success(), "{}", context(&regenerated));
    assert_eq!(fs::read_to_string(&page).expect("read page"), formatted);

    fs::write(
        root.join("src/lib.rs"),
        SOURCE.replace("Greet somebody", "Greet someone else"),
    )
    .expect("change the source");
    let stale = run_alef_without_tools(&root, &["verify"]);
    let name = page.file_name().expect("page name").to_string_lossy().into_owned();
    assert!(!stale.status.success(), "{}", context(&stale));
    assert!(context(&stale).contains(&name), "{}", context(&stale));

    let rewritten = run_alef_without_tools(&root, &["docs"]);
    assert!(rewritten.status.success(), "{}", context(&rewritten));
    assert!(
        fs::read_to_string(&page)
            .expect("read page")
            .contains("Greet someone else")
    );
}

#[test]
fn a_page_command_leaves_a_conflicted_record_alone() {
    let dir = tempfile::tempdir().expect("temporary workspace");
    let root = dir.path().canonicalize().expect("canonical workspace");
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(root.join("src/lib.rs"), SOURCE).expect("write source");
    fs::write(root.join("Cargo.toml"), CARGO_TOML).expect("write manifest");
    fs::write(root.join("alef.toml"), ALEF_TOML).expect("write config");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");
    let record = root.join(".alef-generation.toml");
    let conflicted = "<<<<<<< HEAD\n[crates]\n=======\n>>>>>>> branch\n";
    fs::write(&record, conflicted).expect("write conflicted record");

    for command in ["docs", "readme"] {
        let output = run_alef_without_tools(&root, &[command]);
        assert!(output.status.success(), "{}", context(&output));
        assert_eq!(fs::read_to_string(&record).expect("read record"), conflicted);
    }

    let repaired = run_alef_without_tools(&root, &["all"]);
    assert!(repaired.status.success(), "{}", context(&repaired));
    let content = fs::read_to_string(&record).expect("read record");
    assert!(content.contains("[crates]") && content.contains("[pages]"), "{content}");
}

fn workspace(dir: &Path) -> PathBuf {
    let root = dir.canonicalize().expect("canonical workspace");
    fs::create_dir_all(root.join("src")).expect("create source directory");
    fs::write(root.join("src/lib.rs"), SOURCE).expect("write source");
    fs::write(root.join("Cargo.toml"), CARGO_TOML).expect("write manifest");
    fs::write(root.join("alef.toml"), ALEF_TOML).expect("write config");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");
    root
}

fn run_successfully(root: &Path, args: &[&str]) -> String {
    let output = run_alef_without_tools(root, args);
    assert!(output.status.success(), "{}", context(&output));
    context(&output)
}

#[test]
fn page_digests_follow_the_replacement_rules_of_a_custom_config() {
    let dir = tempfile::tempdir().expect("temporary workspace");
    let root = workspace(dir.path());
    let pages_recorded_with = |search: &str| {
        let rule = format!("\n[[workspace.sync.text_replacements]]\npath = \"*.md\"\nsearch = \"{search}\"\n");
        let config = format!("{ALEF_TOML}{rule}replace = \"\"\n");
        fs::write(root.join("custom.toml"), config).expect("write custom config");
        run_successfully(&root, &["--config", "custom.toml", "docs"]);
        let record = fs::read_to_string(root.join(".alef-generation.toml")).expect("read record");
        record.split_once("[pages]").expect("recorded pages").1.to_string()
    };

    assert_ne!(
        pages_recorded_with("never-written-a"),
        pages_recorded_with("never-written-b")
    );
}

#[test]
fn a_stage_cache_does_not_hide_pages_from_an_unreadable_record() {
    let dir = tempfile::tempdir().expect("temporary workspace");
    let root = workspace(dir.path());
    let cached = "Docs up to date (cached)";
    run_successfully(&root, &["docs"]);
    assert!(run_successfully(&root, &["docs"]).contains(cached));

    fs::write(root.join(".alef-generation.toml"), "<<<<<<< HEAD\n").expect("write conflicted record");

    assert!(!run_successfully(&root, &["docs"]).contains(cached));
}
