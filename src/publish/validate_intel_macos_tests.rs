use super::*;
use std::fs;

fn issues_for(lang: Language, files: &[(&str, &str)]) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    for (path, content) in files {
        let path = dir.path().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    let mut issues = Vec::new();
    validate_intel_macos_leftovers(lang, "pkg", dir.path(), &mut issues);
    issues
}

#[test]
fn node_leftovers_are_each_named() {
    let issues = issues_for(
        Language::Node,
        &[
            (
                "package.json",
                r#"{"napi":{"targets":["x86_64-apple-darwin"]},"optionalDependencies":{"sample-darwin-x64":"1.0.0"}}"#,
            ),
            ("npm/darwin-x64/package.json", "{}"),
        ],
    );

    assert_eq!(issues.len(), 3, "{issues:?}");
    assert!(issues[0].contains("pkg/npm/darwin-x64"), "{issues:?}");
    assert!(issues[1].contains("napi.targets"), "{issues:?}");
    assert!(
        issues[2].contains("optionalDependencies.sample-darwin-x64"),
        "{issues:?}"
    );
}

#[test]
fn ruby_and_csharp_leftovers_are_named() {
    let ruby = issues_for(Language::Ruby, &[("Rakefile", "CROSS_PLATFORMS = %w[x86_64-darwin]\n")]);
    assert_eq!(ruby.len(), 1, "{ruby:?}");
    assert!(
        ruby[0].contains("pkg/Rakefile") && ruby[0].contains("x86_64-darwin"),
        "{ruby:?}"
    );

    let csharp = issues_for(
        Language::Csharp,
        &[(
            "Sample/Sample.csproj",
            "<RuntimeIdentifiers>linux-x64;osx-x64</RuntimeIdentifiers>",
        )],
    );
    assert_eq!(csharp.len(), 1, "{csharp:?}");
    assert!(csharp[0].contains("pkg/Sample/Sample.csproj"), "{csharp:?}");
}

#[test]
fn apple_silicon_manifests_are_clean() {
    let issues = issues_for(
        Language::Node,
        &[(
            "package.json",
            r#"{"napi":{"targets":["aarch64-apple-darwin"]},"optionalDependencies":{"sample-darwin-arm64":"1.0.0"}}"#,
        )],
    );
    assert!(issues.is_empty(), "{issues:?}");
}
