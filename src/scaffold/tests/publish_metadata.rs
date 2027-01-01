//! Registry metadata in package manifests, both freshly scaffolded and backfilled into the
//! create-once manifests an existing project already has.

use super::*;

const METADATA: &str = r#"
[crates.package_metadata]
homepage = "https://example.com"
documentation = "https://example.com/docs"
issues = "https://example.com/issues"
changelog = "https://example.com/changelog"

[crates.readme.languages.csharp]
name = "C Sharp"
"#;

fn metadata_config() -> ResolvedCrateConfig {
    test_config_from_toml(METADATA)
}

fn file_content(files: &[GeneratedFile], path: &str) -> String {
    files
        .iter()
        .find(|file| file.path == Path::new(path))
        .unwrap_or_else(|| panic!("scaffold must emit {path}"))
        .content
        .clone()
}

fn json(content: &str) -> serde_json::Value {
    serde_json::from_str(content).unwrap_or_else(|error| panic!("invalid JSON: {error}\n{content}"))
}

/// Write `existing` at `path`, regenerate that one file, and return what is on disk afterwards.
fn regenerate_over(language: Language, path: &str, existing: &str) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    let full_path = directory.path().join(path);
    std::fs::create_dir_all(full_path.parent().expect("parent")).expect("create parent");
    std::fs::write(&full_path, existing).expect("write existing manifest");
    let mut files = scaffold(&test_api(), &metadata_config(), &[language]).expect("scaffold");
    files.retain(|file| file.path == Path::new(path));
    assert_eq!(files.len(), 1, "scaffold must emit {path}");
    crate::cli::pipeline::write_scaffold_files_report(&files, directory.path(), false).expect("regenerate");
    std::fs::read_to_string(full_path).expect("read regenerated manifest")
}

#[test]
fn gemspec_carries_the_configured_repository_links() {
    let files = scaffold(&test_api(), &metadata_config(), &[Language::Ruby]).expect("scaffold");
    let gemspec = files
        .iter()
        .find(|file| file.path.extension().is_some_and(|extension| extension == "gemspec"))
        .expect("gemspec");

    for (key, url) in [
        ("source_code_uri", "https://github.com/test/my-lib"),
        ("changelog_uri", "https://example.com/changelog"),
        ("bug_tracker_uri", "https://example.com/issues"),
        ("documentation_uri", "https://example.com/docs"),
    ] {
        let line = format!("  spec.metadata[\"{key}\"] = \"{url}\"\n");
        assert!(gemspec.content.contains(&line), "missing {key}: {}", gemspec.content);
    }
}

#[test]
fn gemspec_omits_unconfigured_links() {
    let files = scaffold(&test_api(), &minimal_config_from_toml(""), &[Language::Ruby]).expect("scaffold");
    let gemspec = files
        .iter()
        .find(|file| file.path.extension().is_some_and(|extension| extension == "gemspec"))
        .expect("gemspec");

    assert!(!gemspec.content.contains("_uri"), "{}", gemspec.content);
}

#[test]
fn csproj_packs_the_configured_readme() {
    let config = metadata_config();

    for csproj in [
        render_csharp_csproj(&config, "1.2.3"),
        render_csharp_runtime_csproj(&config, "1.2.3"),
    ] {
        assert!(
            csproj.contains("<PackageReadmeFile>README.md</PackageReadmeFile>"),
            "{csproj}"
        );
        assert!(
            csproj.contains(r#"<None Include="../README.md" Pack="true" PackagePath="/" />"#),
            "{csproj}"
        );
    }
}

#[test]
fn csproj_without_a_generated_readme_references_none() {
    let csproj = render_csharp_csproj(&test_config(), "1.2.3");

    assert!(!csproj.contains("README"), "{csproj}");
}

#[test]
fn regeneration_adds_missing_properties_to_an_existing_csproj() {
    let path = "packages/csharp/MyLib/MyLib.csproj";
    let fresh = render_csharp_csproj(&metadata_config(), "0.1.0");
    let old: String = fresh
        .lines()
        .filter(|line| {
            !["PackageReadmeFile", "PackageProjectUrl", "PackageTags", "README.md"]
                .iter()
                .any(|needle| line.contains(needle))
        })
        .map(|line| format!("{line}\n"))
        .collect();

    let migrated = regenerate_over(Language::Csharp, path, &old);

    for expected in [
        "<PackageReadmeFile>README.md</PackageReadmeFile>",
        "<PackageProjectUrl>https://example.com</PackageProjectUrl>",
        "<PackageTags>test</PackageTags>",
        r#"<None Include="../README.md" Pack="true" PackagePath="/" />"#,
    ] {
        assert_eq!(migrated.matches(expected).count(), 1, "{expected}: {migrated}");
    }
    assert_eq!(regenerate_over(Language::Csharp, path, &migrated), migrated);
}

/// A csproj from before the readme was packed, with `items` in place of the readme item.
fn csproj_without_readme(items: &str) -> String {
    format!(
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup>\n    <PackageId>MyLib</PackageId>\n  \
         </PropertyGroup>\n  <ItemGroup>\n{items}  </ItemGroup>\n</Project>\n"
    )
}

const MY_LIB_CSPROJ: &str = "packages/csharp/MyLib/MyLib.csproj";

fn readme_counts(csproj: &str, file_name: &str) -> (usize, usize) {
    let property = format!("<PackageReadmeFile>{file_name}</PackageReadmeFile>");
    let item = format!("/{file_name}\" Pack=\"true\" PackagePath=\"/\" />");
    (csproj.matches(&property).count(), csproj.matches(&item).count())
}

#[test]
fn a_renamed_readme_is_backfilled_as_property_and_item() {
    let config = test_config_from_toml(
        "[crates.readme.languages.csharp]\nname = \"C Sharp\"\noutput_path = \"docs/nuget.md\"\n",
    );
    let directory = tempfile::tempdir().expect("tempdir");
    let full_path = directory.path().join(MY_LIB_CSPROJ);
    std::fs::create_dir_all(full_path.parent().expect("parent")).expect("create parent");
    std::fs::write(&full_path, csproj_without_readme("")).expect("write csproj");
    let mut files = scaffold(&test_api(), &config, &[Language::Csharp]).expect("scaffold");
    files.retain(|file| file.path == Path::new(MY_LIB_CSPROJ));

    crate::cli::pipeline::write_scaffold_files_report(&files, directory.path(), false).expect("regenerate");

    let migrated = std::fs::read_to_string(full_path).expect("read csproj");
    assert_eq!(readme_counts(&migrated, "nuget.md"), (1, 1), "{migrated}");
    assert!(migrated.contains("\"../../../docs/nuget.md\""), "{migrated}");
}

#[test]
fn mentions_that_do_not_pack_the_readme_do_not_stop_the_item() {
    for items in [
        "    <!-- <None Include=\"../README.md\" Pack=\"true\" PackagePath=\"/\" /> -->\n",
        "    <None Include=\"../README.md\" />\n",
        "    <None Include=\"../README.md\" Pack=\"false\" PackagePath=\"/\" />\n",
        "    <None Include=\"../README.md\" Pack=\"true\" PackagePath=\"docs/\" />\n",
        "    <None Include=\"../OTHER-README.md\" Pack=\"true\" PackagePath=\"/\" />\n",
    ] {
        let migrated = regenerate_over(Language::Csharp, MY_LIB_CSPROJ, &csproj_without_readme(items));

        assert_eq!(
            migrated
                .matches("<PackageReadmeFile>README.md</PackageReadmeFile>")
                .count(),
            1,
            "{items}: {migrated}"
        );
        let added = "  <ItemGroup>\n    <None Include=\"../README.md\" Pack=\"true\" PackagePath=\"/\" />\n  \
                     </ItemGroup>\n</Project>\n";
        assert!(migrated.ends_with(added), "{items}: {migrated}");
    }
}

#[test]
fn a_readme_the_project_already_packs_only_gains_the_property() {
    for items in [
        "    <None Include=\"../../README.md\" Pack=\"true\" PackagePath=\"\\\" />\n",
        "    <None Include=\"../README.md\">\n      <Pack>True</Pack>\n      <PackagePath>/</PackagePath>\n    \
         </None>\n",
    ] {
        let migrated = regenerate_over(Language::Csharp, MY_LIB_CSPROJ, &csproj_without_readme(items));

        assert_eq!(
            migrated
                .matches("<PackageReadmeFile>README.md</PackageReadmeFile>")
                .count(),
            1,
            "{items}: {migrated}"
        );
        assert_eq!(migrated.matches("README.md\"").count(), 1, "{items}: {migrated}");
    }
}

#[test]
fn an_undeterminable_readme_item_adds_neither_property_nor_item() {
    for items in [
        "    <None Include=\"../*.md\" Pack=\"true\" PackagePath=\"/\" />\n",
        "    <None Include=\"$(ReadmePath)\" Pack=\"true\" PackagePath=\"/\" />\n",
        "    <None Include=\"../README.md\" Pack=\"true\" PackagePath=\"/\" Condition=\"'$(A)' == ''\" />\n",
        "    <None Include=\"../readme.md\" Pack=\"true\" PackagePath=\"/\" />\n",
    ] {
        let migrated = regenerate_over(Language::Csharp, MY_LIB_CSPROJ, &csproj_without_readme(items));

        assert!(!migrated.contains("PackageReadmeFile"), "{items}: {migrated}");
        assert_eq!(migrated.matches("<None ").count(), 1, "{items}: {migrated}");
    }
}

#[test]
fn pubspec_carries_topics_issue_tracker_and_documentation() {
    let files = scaffold(&test_api(), &metadata_config(), &[Language::Dart]).expect("scaffold");
    let pubspec = file_content(&files, "packages/dart/pubspec.yaml");

    assert!(
        pubspec.contains(
            "issue_tracker: https://example.com/issues\ndocumentation: https://example.com/docs\ntopics:\n  - test\n"
        ),
        "{pubspec}"
    );
}

#[test]
fn pubspec_topics_follow_the_pub_dev_rules() {
    let config = minimal_config_from_toml(
        r#"
[crates.package_metadata]
keywords = ["C++", "Document AI", "a", "9lives", "text_layout", "pdf", "pdf", "ocr", "rag", "zip"]
"#,
    );
    let files = scaffold(&test_api(), &config, &[Language::Dart]).expect("scaffold");
    let pubspec = file_content(&files, "packages/dart/pubspec.yaml");

    assert!(
        pubspec.contains("topics:\n  - document-ai\n  - ocr\n  - pdf\n  - rag\n  - text-layout\nenvironment:"),
        "{pubspec}"
    );
}

#[test]
fn regeneration_adds_missing_keys_to_an_existing_pubspec() {
    let path = "packages/dart/pubspec.yaml";
    let old = "name: my_lib\nversion: 0.0.1\ndocumentation: https://authored.example\nenvironment:\n  sdk: any\n";

    let migrated = regenerate_over(Language::Dart, path, old);

    assert_eq!(
        migrated,
        "name: my_lib\nversion: 0.0.1\ndocumentation: https://authored.example\n\
         issue_tracker: https://example.com/issues\ntopics:\n  - test\nenvironment:\n  sdk: any\n"
    );
    assert_eq!(regenerate_over(Language::Dart, path, &migrated), migrated);
}

#[test]
fn npm_platform_packages_have_a_description_and_readme() {
    let files = scaffold(&test_api(), &metadata_config(), &[Language::Node]).expect("scaffold");
    let directory = "crates/my-lib-node/npm/linux-x64-gnu";

    let manifest = json(&file_content(&files, &format!("{directory}/package.json")));
    assert_eq!(manifest["description"], "Test library (linux-x64-gnu native binary)");

    let readme = file_content(&files, &format!("{directory}/README.md"));
    assert!(readme.starts_with("# my-lib-linux-x64-gnu\n"), "{readme}");
    assert!(readme.contains("Test library"), "{readme}");
}

#[test]
fn regeneration_describes_an_existing_npm_platform_package() {
    let path = "crates/my-lib-node/npm/linux-x64-gnu/package.json";
    let old = "{\n  \"name\": \"my-lib-linux-x64-gnu\",\n  \"version\": \"0.0.1\",\n  \"homepage\": \
               \"https://authored.example\"\n}\n";

    let migrated = regenerate_over(Language::Node, path, old);
    let manifest = json(&migrated);

    assert_eq!(manifest["description"], "Test library (linux-x64-gnu native binary)");
    assert_eq!(manifest["homepage"], "https://authored.example");
    assert_eq!(manifest["bugs"]["url"], "https://example.com/issues");
    assert_eq!(manifest["keywords"], serde_json::json!(["test"]));
    assert_eq!(manifest["version"], "0.0.1");
    assert_eq!(regenerate_over(Language::Node, path, &migrated), migrated);
}

#[test]
fn regeneration_leaves_a_package_of_another_name_alone() {
    let path = "crates/my-lib-node/npm/linux-x64-gnu/package.json";
    let old = "{\n  \"name\": \"hand-written\"\n}\n";

    assert_eq!(regenerate_over(Language::Node, path, old), old);
}

#[test]
fn wasm_package_links_are_scaffolded_and_backfilled() {
    let path = "crates/my-lib-wasm/package.json";
    let files = scaffold(&test_api(), &metadata_config(), &[Language::Wasm]).expect("scaffold");
    let fresh = json(&file_content(&files, path));
    let name = fresh["name"].as_str().expect("name");
    let old = format!("{{\n  \"name\": \"{name}\",\n  \"version\": \"0.0.1\"\n}}\n");

    let migrated = json(&regenerate_over(Language::Wasm, path, &old));

    for manifest in [&fresh, &migrated] {
        assert_eq!(manifest["homepage"], "https://example.com");
        assert_eq!(manifest["bugs"]["url"], "https://example.com/issues");
        assert_eq!(manifest["keywords"], serde_json::json!(["test"]));
    }
}
