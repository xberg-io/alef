use super::manifest::{self, Declared};
use super::text;
use super::*;
use crate::core::config::NewAlefConfig;
use crate::core::ir::ApiSurface;
use std::fs;
use tempfile::TempDir;

const MIT_TEXT: &str = "MIT License\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\n";

const LANGUAGES: &[Language] = &[
    Language::Python,
    Language::Node,
    Language::Ruby,
    Language::Php,
    Language::Elixir,
    Language::Wasm,
    Language::Ffi,
    Language::Jni,
    Language::Go,
    Language::Java,
    Language::Csharp,
    Language::R,
    Language::Kotlin,
    Language::Gleam,
    Language::Zig,
    Language::Dart,
    Language::Swift,
];

fn project(license_text: Option<&str>) -> TempDir {
    let root = TempDir::new().expect("tempdir");
    if let Some(text) = license_text {
        fs::write(root.path().join("LICENSE"), text).expect("LICENSE");
    }
    fs::write(root.path().join("ATTRIBUTIONS.md"), "# Attributions\n").expect("attributions");
    fs::create_dir_all(root.path().join("legal")).expect("legal");
    fs::write(root.path().join("legal/GRAMMARS.md"), "# Grammar notices\n").expect("notices");
    root
}

fn config_with(root: &Path, license: &str) -> ResolvedCrateConfig {
    let parsed: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["python"]

[[crates]]
name = "demo"
sources = ["crates/demo/src/lib.rs"]

[crates.package_metadata]
{license}
notice_files = ["legal/GRAMMARS.md"]
repository = "https://github.com/test/demo"
description = "Demo"
authors = ["Alice <alice@example.com>"]

[crates.java]
package = "dev.demo"
"#
    ))
    .expect("valid toml");
    let mut config = parsed.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
}

fn scaffolded(config: &ResolvedCrateConfig) -> Vec<GeneratedFile> {
    let api = ApiSurface {
        crate_name: "demo".to_string(),
        version: "1.0.0".to_string(),
        ..Default::default()
    };
    crate::scaffold::scaffold(&api, config, LANGUAGES).expect("scaffold")
}

fn write_all(root: &Path, files: &[GeneratedFile]) {
    crate::cli::pipeline::write_scaffold_files_report(files, root, false).expect("write");
}

/// An `alef.toml` kept in a subdirectory of the core crate puts that crate outside the workspace
/// root, where alef writes nothing.
#[test]
fn a_core_crate_above_the_workspace_root_receives_no_copy() {
    let root = project(Some(MIT_TEXT));
    let mut config = config_with(root.path(), "license = \"MIT\"");
    config.sources = vec![PathBuf::from("../src/lib.rs")];

    let files = mirror_files(&config, LANGUAGES, &[]).expect("mirrors");

    assert!(!files.is_empty());
    let escaping: Vec<_> = files
        .iter()
        .filter(|file| {
            file.path
                .components()
                .any(|part| part == std::path::Component::ParentDir)
        })
        .map(|file| file.path.display().to_string())
        .collect();
    assert_eq!(escaping, Vec::<String>::new());
}

#[test]
fn every_package_directory_receives_every_bundled_file() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");

    let files = scaffolded(&config);

    for directory in [
        "crates/demo",
        "crates/demo-ffi",
        "crates/demo-jni",
        "crates/demo-py",
        "crates/demo-node",
        "crates/demo-node/npm/linux-x64-gnu",
        "crates/demo-php",
        "crates/demo-wasm",
        "packages/python",
        "packages/ruby",
        "packages/elixir",
        "packages/go",
        "packages/java",
        "packages/csharp",
        "packages/r",
        "packages/r/src/rust",
        "packages/kotlin",
        "packages/zig",
        "packages/dart",
        "packages/dart/rust",
        "packages/swift",
        "packages/swift/rust",
    ] {
        for name in ["LICENSE", "ATTRIBUTIONS.md", "GRAMMARS.md"] {
            let path = Path::new(directory).join(name);
            assert!(files.iter().any(|file| file.path == path), "missing {}", path.display());
        }
    }
    for resource in [
        "packages/java/src/main/resources/META-INF/LICENSE",
        "packages/java/src/main/resources/META-INF/demo/ATTRIBUTIONS.md",
        "packages/kotlin/src/main/resources/META-INF/LICENSE",
    ] {
        assert!(
            files.iter().any(|file| file.path == Path::new(resource)),
            "missing {resource}"
        );
    }
}

#[test]
fn every_scaffolded_manifest_declares_the_configured_licence_and_publishes_the_files() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"Apache-2.0\"");
    let names = license_file_names(&config);

    let mut checked = BTreeSet::new();
    for file in scaffolded(&config) {
        match manifest::declared(&file.path, &file.content, None) {
            Declared::License(found) => {
                assert_eq!(found, "Apache-2.0", "{}", file.path.display());
                checked.insert(file.path.clone());
            }
            Declared::Missing => panic!("{} declares no licence:\n{}", file.path.display(), file.content),
            Declared::File | Declared::NotApplicable => {}
        }
        assert_eq!(
            manifest::unlisted(&file.path, &file.content, &names),
            Vec::<String>::new(),
            "{}:\n{}",
            file.path.display(),
            file.content
        );
    }

    for expected in [
        "crates/demo-ffi/Cargo.toml",
        "crates/demo-jni/Cargo.toml",
        "crates/demo-py/Cargo.toml",
        "crates/demo-node/Cargo.toml",
        "crates/demo-node/package.json",
        "crates/demo-node/npm/linux-x64-gnu/package.json",
        "crates/demo-wasm/package.json",
        "crates/demo-php/Cargo.toml",
        "composer.json",
        "packages/python/pyproject.toml",
        "packages/ruby/demo.gemspec",
        "packages/elixir/mix.exs",
        "packages/java/pom.xml",
        "packages/r/DESCRIPTION",
        "packages/r/src/rust/Cargo.toml",
        "packages/kotlin/build.gradle.kts",
        "packages/gleam/gleam.toml",
    ] {
        assert!(
            checked.contains(Path::new(expected)),
            "not checked: {expected}; checked {checked:?}"
        );
    }
}

#[test]
fn a_declared_licence_without_a_root_file_is_an_error() {
    let root = project(None);
    let config = config_with(root.path(), "license = \"MIT\"");

    let error = enforce(&config, &[Language::Python]).expect_err("no LICENSE");

    assert!(error.to_string().contains("has no LICENSE file"), "{error}");
}

#[test]
fn an_undeterminable_licence_is_an_error() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "");

    let error = enforce(&config, &[Language::Python]).expect_err("no licence");

    assert!(error.to_string().contains("no licence can be determined"), "{error}");
}

#[test]
fn the_cargo_workspace_licence_is_the_fallback() {
    let root = project(Some(MIT_TEXT));
    fs::write(
        root.path().join("Cargo.toml"),
        "[workspace.package]\nlicense = \"MIT\"\n",
    )
    .expect("Cargo.toml");
    let mut config = config_with(root.path(), "");

    apply_cargo_license_fallback(&mut config, root.path());

    assert_eq!(declared_license(&config).as_deref(), Some("MIT"));
}

#[test]
fn a_copy_follows_the_root_file_and_a_hand_written_one_is_kept() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    fs::create_dir_all(root.path().join("packages/go")).expect("go");
    fs::write(root.path().join("packages/go/LICENSE"), "hand written\n").expect("hand written");
    write_all(root.path(), &scaffolded(&config));

    fs::write(root.path().join("LICENSE"), "new terms\n").expect("LICENSE");
    fs::write(root.path().join("ATTRIBUTIONS.md"), "# New\n").expect("attributions");
    write_all(root.path(), &scaffolded(&config));

    let read = |path: &str| fs::read_to_string(root.path().join(path)).expect(path);
    assert_eq!(read("packages/python/LICENSE"), "new terms\n");
    assert_eq!(read("packages/python/ATTRIBUTIONS.md"), "# New\n");
    assert_eq!(read("packages/go/LICENSE"), "hand written\n");
}

#[test]
fn verify_reports_drift_wrong_and_missing_licences_and_a_different_root_text() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    let files = scaffolded(&config);
    write_all(root.path(), &files);
    let verify = |config: &ResolvedCrateConfig| {
        verify_license(config, LANGUAGES, &scaffolded(config), root.path()).expect("verify")
    };
    assert_eq!(verify(&config), Vec::<String>::new());

    fs::write(root.path().join("packages/python/LICENSE"), "stale\n").expect("stale");
    fs::create_dir_all(root.path().join("packages/node")).expect("node");
    fs::write(
        root.path().join("packages/node/package.json"),
        r#"{"name": "demo-web", "license": "GPL-3.0-only"}"#,
    )
    .expect("hand written");
    fs::write(
        root.path().join("crates/demo/Cargo.toml"),
        "[package]\nname = \"demo\"\ninclude = [\"/src/**\"]\n",
    )
    .expect("core manifest");
    let issues = verify(&config).join("\n");
    for expected in [
        "packages/python/LICENSE: differs from the root file",
        "packages/node/package.json: declares `GPL-3.0-only`, expected `MIT`",
        "crates/demo/Cargo.toml: declares no licence",
        "crates/demo/Cargo.toml: does not publish",
    ] {
        assert!(issues.contains(expected), "{expected} not in:\n{issues}");
    }

    let apache = config_with(root.path(), "license = \"Apache-2.0\"");
    let issues = verify(&apache).join("\n");
    assert!(issues.contains("LICENSE: the text is MIT"), "{issues}");
}

#[test]
fn each_manifest_format_is_read() {
    for (path, content, expected) in [
        ("demo.podspec", "s.license = { :type => 'MIT' }", "MIT"),
        (
            "demo.gemspec",
            "  spec.licenses = [\"MIT\", \"Apache-2.0\"]",
            "MIT OR Apache-2.0",
        ),
        ("composer.json", r#"{"name":"a/b","license":["MIT"]}"#, "MIT"),
        (
            "A.csproj",
            "<PackageId>a</PackageId><PackageLicenseExpression>MIT</PackageLicenseExpression>",
            "MIT",
        ),
        (
            "DESCRIPTION",
            "License: MIT | Apache License (== 2.0)\n",
            "MIT OR Apache-2.0",
        ),
        ("Cargo.toml", "[package]\nlicense.workspace = true\n", "MIT"),
    ] {
        assert_eq!(
            manifest::declared(Path::new(path), content, Some("MIT")),
            Declared::License(expected.to_string()),
            "{path}"
        );
    }
}

#[test]
fn a_packaged_archive_lists_the_licence_and_notice_files() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    let target = crate::publish::platform::RustTarget::parse("x86_64-unknown-linux-gnu").expect("target");
    let release = root.path().join("target/x86_64-unknown-linux-gnu/release");
    fs::create_dir_all(&release).expect("release");
    fs::write(release.join("demo"), "binary").expect("binary");
    let output = root.path().join("dist");
    fs::create_dir_all(&output).expect("dist");

    let artifact =
        crate::publish::package::cli::package_cli(&config, &target, root.path(), &output, "1.0.0").expect("package");

    let listing = std::process::Command::new("tar")
        .arg("tzf")
        .arg(&artifact.path)
        .output()
        .expect("tar");
    let listing = String::from_utf8_lossy(&listing.stdout);
    for name in ["LICENSE", "ATTRIBUTIONS.md", "GRAMMARS.md"] {
        assert!(
            listing.lines().any(|line| line.ends_with(&format!("/{name}"))),
            "{name} not in:\n{listing}"
        );
    }
}

fn issues_for(config: &ResolvedCrateConfig, root: &Path) -> String {
    verify_license(config, LANGUAGES, &scaffolded(config), root)
        .expect("verify")
        .join("\n")
}

fn put(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    fs::write(path, content).expect("write");
}

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).expect(path)
}

#[test]
fn a_workspace_only_root_pyproject_needs_no_licence() {
    for marker in [
        "classifiers = [\"Private :: Do Not Upload\"]\n",
        "[tool.setuptools]\npackages = []\n",
        "[tool.uv]\npackage = false\n",
    ] {
        let content = format!("[project]\nname = \"demo-workspace\"\n{marker}");
        assert_eq!(
            manifest::declared(Path::new("pyproject.toml"), &content, None),
            Declared::NotApplicable,
            "{content}"
        );
    }
    assert_eq!(
        manifest::declared(Path::new("pyproject.toml"), "[project]\nname = \"demo\"\n", None),
        Declared::Missing
    );
}

#[test]
fn nuget_items_point_at_each_file_where_it_lives_in_the_repository() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");

    let items = nuget_license_items(&config);

    assert!(items.contains("Include=\"../../../legal/GRAMMARS.md\""), "{items}");
    assert!(items.contains("Include=\"../../../LICENSE\""), "{items}");
}

#[test]
fn a_csproj_and_a_zon_that_leave_a_file_out_are_reported() {
    let names = ["LICENSE".to_string(), "GRAMMARS.md".to_string()];
    let csproj = "<PackageId>a</PackageId>\n<None Include=\"../../../LICENSE\" Pack=\"true\" PackagePath=\"/\" />";
    let zon = ".{\n    .paths = .{\n        \"src\",\n        \"LICENSE\",\n    },\n}\n";

    assert_eq!(
        manifest::unlisted(Path::new("A.csproj"), csproj, &names),
        ["GRAMMARS.md"]
    );
    assert_eq!(
        manifest::unlisted(Path::new("build.zig.zon"), zon, &names),
        ["GRAMMARS.md"]
    );
    assert_eq!(
        manifest::unlisted(Path::new("A.csproj"), "<PackageId>a</PackageId>", &names),
        names
    );
    assert_eq!(
        manifest::unlisted(Path::new("A.csproj"), "<IsPackable>false</IsPackable>", &names),
        Vec::<String>::new()
    );
}

#[test]
fn an_identical_copy_that_already_existed_follows_the_root_file() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    put(root.path(), "packages/go/LICENSE", MIT_TEXT);
    write_all(root.path(), &scaffolded(&config));

    put(root.path(), "LICENSE", "new terms\n");
    write_all(root.path(), &scaffolded(&config));

    assert_eq!(read(root.path(), "packages/go/LICENSE"), "new terms\n");
}

#[test]
fn a_hand_edit_to_a_written_copy_is_kept() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    write_all(root.path(), &scaffolded(&config));

    put(root.path(), "packages/python/LICENSE", "edited by hand\n");
    write_all(root.path(), &scaffolded(&config));
    put(root.path(), "LICENSE", "new terms\n");
    write_all(root.path(), &scaffolded(&config));

    assert_eq!(read(root.path(), "packages/python/LICENSE"), "edited by hand\n");
    assert_eq!(read(root.path(), "packages/go/LICENSE"), "new terms\n");
}

#[test]
fn a_configured_notice_follows_the_root_without_an_alef_toml() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    write_all(root.path(), &scaffolded(&config));

    put(root.path(), "legal/GRAMMARS.md", "# Newer notices\n");
    write_all(root.path(), &scaffolded(&config));

    assert_eq!(read(root.path(), "packages/go/GRAMMARS.md"), "# Newer notices\n");
}

#[test]
fn publishable_workspace_members_receive_the_files_and_nested_copies_are_checked() {
    let root = project(Some(MIT_TEXT));
    put(
        root.path(),
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/*\"]\nexclude = [\"crates/excluded\"]\n",
    );
    for (name, extra) in [
        ("demo-cli", ""),
        ("demo-private", "publish = false\n"),
        ("demo-other", "license = \"Apache-2.0\"\n"),
        ("excluded", ""),
    ] {
        put(
            root.path(),
            &format!("crates/{name}/Cargo.toml"),
            &format!("[package]\nname = \"{name}\"\n{extra}"),
        );
    }
    let config = config_with(root.path(), "license = \"MIT\"");

    let files = scaffolded(&config);

    let has = |path: &str| files.iter().any(|file| file.path == Path::new(path));
    assert!(has("crates/demo-cli/LICENSE"));
    for skipped in ["demo-private", "demo-other", "excluded"] {
        assert!(!has(&format!("crates/{skipped}/LICENSE")), "{skipped}");
    }

    write_all(root.path(), &files);
    put(root.path(), "packages/java/src/main/java/LICENSE", "stale\n");
    put(root.path(), "packages/java/third_party/x/LICENSE", "theirs\n");
    let issues = issues_for(&config, root.path());
    assert!(
        issues.contains("crates/demo-cli/Cargo.toml: declares no licence"),
        "{issues}"
    );
    assert!(
        issues.contains("packages/java/src/main/java/LICENSE: differs from the root file"),
        "{issues}"
    );
    assert!(!issues.contains("third_party"), "{issues}");
}

#[test]
fn a_licence_text_is_identified_from_its_head() {
    let bsd3 = "Copyright (c) X\n\nRedistribution and use in source and binary forms, with or without\n\
                modification, are permitted.\n3. Neither the name of X nor the names may be used to \
                endorse or promote products derived from this software.\n";
    let bsd3_names = bsd3.replace("Neither the name of X nor the names", "The names of X may not");
    let appendix = format!("{MIT_TEXT}{}\n{bsd3}", "filler ".repeat(600));

    assert_eq!(text::identify(bsd3), Some("BSD-3-Clause"));
    assert_eq!(text::identify(&bsd3_names), Some("BSD-3-Clause"));
    assert_eq!(text::identify(&appendix), Some("MIT"));
    let late = format!("Some other terms.\n{}\n{MIT_TEXT}", "filler ".repeat(600));
    assert_eq!(text::identify(&late), None);
}

#[test]
fn a_root_licence_text_is_accepted_when_any_file_matches_any_declared_term() {
    let root = project(Some(MIT_TEXT));
    put(
        root.path(),
        "LICENSE-APACHE",
        "Apache License\nVersion 2.0, January 2004\n",
    );
    for license in ["MIT AND Unicode-3.0", "(Apache-2.0 OR Zlib) AND Unicode-3.0"] {
        let config = config_with(root.path(), &format!("license = \"{license}\""));
        let issues = issues_for(&config, root.path());
        assert!(!issues.contains("the text is"), "{license}: {issues}");
    }
    let config = config_with(root.path(), "license = \"BSD-3-Clause\"");
    assert!(issues_for(&config, root.path()).contains("the text is"));
}

#[test]
fn an_adopted_copy_follows_the_root_file() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    put(root.path(), "packages/go/LICENSE", "hand written\n");
    let files = scaffolded(&config);
    write_all(root.path(), &files);
    let managed: Vec<_> = files
        .iter()
        .filter(|file| file.path == Path::new("packages/go/LICENSE"))
        .map(|file| crate::cli::commands::adopt::ManagedOutput {
            relative: file.path.clone(),
            content: file.content.clone(),
            create_once: false,
        })
        .collect();
    let options = crate::cli::commands::adopt::AdoptOptions {
        target: "packages/go/LICENSE".to_string(),
        base_dir: root.path().to_path_buf(),
        write: true,
        converged_only: false,
        clobber_create_once_seeds: false,
    };

    crate::cli::commands::adopt::run(&options, &managed).expect("adopt");
    write_all(root.path(), &scaffolded(&config));

    assert_eq!(read(root.path(), "packages/go/LICENSE"), MIT_TEXT);
}

#[test]
fn members_are_found_when_the_project_root_is_the_working_directory() {
    let root = TempDir::new().expect("tempdir");
    put(root.path(), "Cargo.toml", "[workspace]\nmembers = [\"crates/*\"]\n");
    put(
        root.path(),
        "crates/demo-cli/Cargo.toml",
        "[package]\nname = \"demo-cli\"\n",
    );
    let _cwd = crate::test_support::CwdGuard::enter(root.path());

    let found = super::members::publishable(Path::new("."), None);

    assert_eq!(found, BTreeSet::from([PathBuf::from("crates/demo-cli")]));
}

#[test]
fn a_copy_that_lost_its_digest_is_recovered_by_adopting_it() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    write_all(root.path(), &scaffolded(&config));
    fs::remove_file(root.path().join(".alef-generation.toml")).expect("lose the digests");
    fs::write(root.path().join("LICENSE"), "new terms\n").expect("LICENSE");
    let files = scaffolded(&config);
    write_all(root.path(), &files);
    assert_eq!(
        read(root.path(), "packages/go/LICENSE"),
        MIT_TEXT,
        "unproven copy is kept"
    );
    let copy: Vec<_> = files
        .into_iter()
        .filter(|file| file.path == Path::new("packages/go/LICENSE"))
        .collect();
    let managed = crate::cli::commands::adopt::managed_outputs(&copy, root.path());
    let options = crate::cli::commands::adopt::AdoptOptions {
        target: "packages/go/LICENSE".to_string(),
        base_dir: root.path().to_path_buf(),
        write: true,
        converged_only: false,
        clobber_create_once_seeds: false,
    };

    let report = crate::cli::commands::adopt::run(&options, &managed).expect("adopt");
    write_all(root.path(), &scaffolded(&config));

    assert_eq!(report.adopted, [PathBuf::from("packages/go/LICENSE")]);
    assert_eq!(read(root.path(), "packages/go/LICENSE"), "new terms\n");
}

#[test]
fn packages_node_receives_copies_only_when_it_is_a_publishable_package() {
    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    let copy = Path::new("packages/node/LICENSE");
    for (manifest, publishable) in [
        ("{\"name\": \"demo-web\"}", true),
        ("{\"name\": \"demo-web\", \"private\": true}", false),
        // The Node crate publishes under this name, so this directory never does. ~keep
        ("{\"name\": \"demo\"}", false),
        ("{\"type\": \"module\"}", false),
    ] {
        put(root.path(), "packages/node/package.json", manifest);

        let files = scaffolded(&config);
        let issues = issues_for(&config, root.path());

        assert_eq!(files.iter().any(|file| file.path == copy), publishable, "{manifest}");
        assert_eq!(
            issues.contains("packages/node/package.json: declares no licence"),
            publishable,
            "{manifest}: {issues}"
        );
    }
}

/// alef#1569: earlier releases stamped the create-once zon, so `verify` still reads its hash.
#[test]
fn a_marked_zon_gains_the_licence_paths_and_keeps_a_current_stamp() {
    use crate::core::hash;

    let root = project(Some(MIT_TEXT));
    let config = config_with(root.path(), "license = \"MIT\"");
    let path = "packages/zig/build.zig.zon";
    let body = "// This file is auto-generated by alef — DO NOT EDIT.\n.{\n    .minimum_zig_version = \"0.16.0\",\n    .paths = .{\n        \"build.zig\",\n        \"src\",\n    },\n}\n";
    let old = hash::inject_hash_line(body, &hash::compute_file_hash(body));
    let hand_added = old.replace(
        "\"src\",",
        "\"src\",\n        \"LICENSE\",\n        \"ATTRIBUTIONS.md\",",
    );

    for (name, before) in [("untouched", old.as_str()), ("hand-added", hand_added.as_str())] {
        put(root.path(), path, before);

        write_all(root.path(), &scaffolded(&config));

        let after = read(root.path(), path);
        assert!(after.contains(".minimum_zig_version = \"0.16.0\""), "{name}:\n{after}");
        assert_eq!(
            hash::extract_hash(&after),
            Some(hash::compute_file_hash(&after)),
            "{name}:\n{after}"
        );
        for file in ["LICENSE", "ATTRIBUTIONS.md"] {
            assert_eq!(after.matches(&format!("\"{file}\"")).count(), 1, "{name}:\n{after}");
        }
        assert!(!issues_for(&config, root.path()).contains("build.zig.zon"), "{name}");
    }
}
