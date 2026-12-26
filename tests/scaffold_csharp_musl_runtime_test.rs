//! musl runtimes get their own C# native package: a glibc library does not load on musl (#1268).

use alef::core::config::NewAlefConfig;
use alef::{ApiSurface, Language};

/// The scaffolded `runtime.json.template` and meta `.csproj`.
fn scaffold(targets: &str) -> (serde_json::Value, String) {
    let source = format!(
        r#"
[workspace]
languages = ["csharp"]
{targets}

[[crates]]
name = "demo-lib"
sources = ["src/lib.rs"]

[crates.csharp]
namespace = "Demo"
"#
    );
    let parsed: NewAlefConfig = toml::from_str(&source).expect("config parses");
    let config = parsed.resolve().expect("config resolves").remove(0);
    let files = alef::scaffold::scaffold(&ApiSurface::default(), &config, &[Language::Csharp]).expect("scaffolds");
    let content = |suffix: &str| {
        files
            .iter()
            .find(|file| file.path.ends_with(suffix))
            .unwrap_or_else(|| panic!("{suffix} is scaffolded"))
            .content
            .clone()
    };
    let runtime = serde_json::from_str(&content("runtime.json.template")).expect("runtime.json template");
    (runtime, content("Demo/Demo.csproj"))
}

/// The package ids the meta package pulls in for `rid`, or the whole entry when it is no dependency.
fn dependencies(runtime: &serde_json::Value, rid: &str) -> Vec<String> {
    let entry = runtime["runtimes"][rid]
        .as_object()
        .unwrap_or_else(|| panic!("{rid} is missing: {runtime}"));
    entry
        .iter()
        .flat_map(|(key, value)| match value.as_object() {
            Some(packages) => packages.keys().cloned().collect(),
            None => vec![format!("{key}: {value}")],
        })
        .collect()
}

#[test]
fn each_musl_runtime_depends_on_its_own_package() {
    let (runtime, csproj) = scaffold("");

    for rid in ["linux-musl-x64", "linux-musl-arm64"] {
        assert_eq!(dependencies(&runtime, rid), [format!("Demo.runtime.{rid}")]);
        assert!(csproj.contains(&format!(";{rid};")), "{csproj}");
    }
    assert!(!runtime.to_string().contains("#import"), "{runtime}");
}

#[test]
fn a_disabled_musl_target_is_omitted_rather_than_imported() {
    let (runtime, csproj) = scaffold("[workspace.targets]\nlinux_x64_musl = false\n");

    assert!(runtime["runtimes"].get("linux-musl-x64").is_none(), "{runtime}");
    assert!(!csproj.contains("linux-musl-x64"), "{csproj}");
    assert_eq!(
        dependencies(&runtime, "linux-musl-arm64"),
        ["Demo.runtime.linux-musl-arm64"]
    );
}
