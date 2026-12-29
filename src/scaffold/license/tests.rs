use super::manifest::{self, Declared};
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
        r#"{"name": "demo", "license": "GPL-3.0-only"}"#,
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
