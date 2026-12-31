//! Generated e2e manifests must survive the tools that maintain them: a dependency bump by
//! `alef update` (alef#1422) and `go mod tidy` (alef#1421).

use std::path::Path;

use alef::core::backend::GeneratedFile;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{FunctionDef, ParamDef, TypeRef};

/// A scratch directory under `target/`: `e2e.output` must be relative to the working directory.
fn package_dir() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("e2e-manifest-")
        .tempdir_in("target")
        .expect("tempdir under target")
}

fn relative(path: &Path) -> std::path::PathBuf {
    let cwd = std::env::current_dir().expect("working directory");
    path.strip_prefix(cwd)
        .map(Path::to_path_buf)
        .unwrap_or_else(|_| path.to_path_buf())
}

/// The configuration takes POSIX paths, on Windows too.
fn posix(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn generate(root: &Path, language: &str, assertion: &str) -> Vec<GeneratedFile> {
    let fixtures = root.join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(
        fixtures.join("case.json"),
        format!(r#"{{"id":"runs","description":"runs","input":{{"path":"a.txt"}},"assertions":[{assertion}]}}"#),
    )
    .expect("fixture");
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = '{fixtures}'
output = '{output}'

[crates.e2e.call]
function = "extract"
result_var = "result"
result_is_simple = true

[[crates.e2e.call.args]]
name = "path"
field = "input.path"
type = "string"
"#,
        fixtures = posix(&root.join("fixtures")),
        output = posix(&relative(root).join("e2e"))
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let functions = [FunctionDef {
        name: "extract".into(),
        return_type: TypeRef::String,
        params: vec![ParamDef {
            name: "path".into(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    }];
    let (files, error) = alef::e2e::generate_e2e(
        &resolved,
        &e2e,
        Some(&[language.to_string()]),
        &[],
        &[],
        &functions,
        &[],
    )
    .expect("generation succeeds");
    assert!(error.is_none(), "{error:?}");
    files
}

fn content<'a>(files: &'a [GeneratedFile], suffix: &str) -> &'a str {
    &files
        .iter()
        .find(|file| file.path.ends_with(suffix))
        .unwrap_or_else(|| panic!("{suffix} is generated"))
        .content
}

const NOT_EMPTY: &str = r#"{"type":"not_empty","field":"content"}"#;

#[test]
fn a_committed_newer_tool_pin_survives_regeneration() {
    for language in ["node", "wasm"] {
        let dir = package_dir();
        let package = dir.path().join("e2e").join(language).join("package.json");
        std::fs::create_dir_all(package.parent().expect("parent")).expect("package dir");
        std::fs::write(
            &package,
            r#"{"devDependencies":{"@types/node":"^99.1.0","vitest":"^0.0.1","sample":"^99.0.0"}}"#,
        )
        .expect("committed manifest");

        let files = generate(dir.path(), language, NOT_EMPTY);

        let rendered: serde_json::Value =
            serde_json::from_str(content(&files, "package.json")).expect("package.json parses");
        let dev = &rendered["devDependencies"];
        assert_eq!(
            dev["@types/node"], "^99.1.0",
            "{language}: a newer committed pin is kept"
        );
        assert_ne!(dev["vitest"], "^0.0.1", "{language}: an older committed pin is raised");
        let under_test = dev
            .as_object()
            .expect("devDependencies")
            .iter()
            .find(|(name, _)| !["@types/node", "vitest", "rollup"].contains(&name.as_str()))
            .expect("package under test");
        assert_ne!(
            under_test.1, "^99.0.0",
            "{language}: the package under test is not floored"
        );
    }
}

#[test]
fn a_committed_range_that_cannot_be_compared_is_kept() {
    for committed in ["^4.0.0 || ^5.0.0", ">=4.0.0 <5.0.0"] {
        let dir = package_dir();
        let package = dir.path().join("e2e/node/package.json");
        std::fs::create_dir_all(package.parent().expect("parent")).expect("package dir");
        std::fs::write(&package, format!(r#"{{"devDependencies":{{"vitest":"{committed}"}}}}"#))
            .expect("committed manifest");

        let files = generate(dir.path(), "node", NOT_EMPTY);

        let rendered: serde_json::Value =
            serde_json::from_str(content(&files, "package.json")).expect("package.json parses");
        assert_eq!(rendered["devDependencies"]["vitest"], committed);
    }
}

#[test]
fn a_go_suite_without_testify_imports_does_not_require_it() {
    let dir = package_dir();
    let files = generate(dir.path(), "go", r#"{"type":"not_error"}"#);

    let imports_testify = files
        .iter()
        .any(|file| file.content.contains("github.com/stretchr/testify/"));
    assert!(!imports_testify, "the fixture must not need testify");
    let go_mod = content(&files, "go.mod");
    assert!(!go_mod.contains("testify") && !go_mod.contains("objx"), "{go_mod}");
    // `go mod tidy` writes a lone requirement on one line and drops an empty block.
    assert!(go_mod.contains("\nrequire "), "{go_mod}");
    assert!(!go_mod.contains("require ("), "{go_mod}");
}

#[test]
fn a_go_suite_importing_testify_requires_it() {
    let dir = package_dir();
    let files = generate(dir.path(), "go", r#"{"type":"matches_regex","value":"x"}"#);

    assert!(
        files
            .iter()
            .any(|file| file.content.contains("github.com/stretchr/testify/assert")),
        "the fixture must need testify"
    );
    assert!(content(&files, "go.mod").contains("github.com/stretchr/testify v"));
}
