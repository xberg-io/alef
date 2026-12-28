use crate::backends::swift::gen_bindings::SwiftBackend;
use crate::codegen::generators::type_paths::build_type_path_lookup;
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, TypeDef};
use crate::test_support::cargo_artifacts::{add_dependency_search_paths, dependency_rlibs};
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

const SOURCE: &str = r#"
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    pub name: String,
    pub retries: u32,
    pub labels: HashMap<String, String>,
    pub tags: Option<Vec<String>>,
    pub limit: Option<Option<u32>>,
}
"#;

const CONSUMER: &str = r##"
fn main() {
    let recorded = Config::new("a".to_string(), 2);
    assert!(recorded.0.labels.is_empty());
    let full = Config::__CANONICAL__(
        "b".to_string(),
        3,
        r#"{"k":"v"}"#.to_string(),
        r#"["t"]"#.to_string(),
        "7".to_string(),
    );
    assert_eq!(full.0.labels["k"], "v");
    assert_eq!(full.0.tags, Some(vec!["t".to_string()]));
    let none = Config::__CANONICAL__("c".to_string(), 4, "{}".to_string(), "null".to_string(), "null".to_string());
    assert_eq!(none.0.tags, None);
    assert_eq!(full.0.limit, Some(Some(7)));
}
"##;

fn config_api(directory: &Path, history: &[&[&str]]) -> ApiSurface {
    let source = directory.join("lib.rs");
    std::fs::write(&source, SOURCE).unwrap();
    let mut api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    assert_eq!(api.types.len(), 1);
    api.types[0].version.constructor_history = history
        .iter()
        .map(|signature| signature.iter().map(|name| name.to_string()).collect())
        .collect();
    api
}

fn externs(ty: &TypeDef, excluded: &HashSet<String>) -> String {
    let names = HashSet::new();
    super::extern_block::emit_extern_block_for_type(
        ty,
        excluded,
        &Default::default(),
        &names,
        &names,
        super::default_construction::EnumKinds::new(&names, &names),
        &names,
        &names,
        &names,
    )
}

fn wrappers(api: &ApiSurface, excluded: &HashSet<String>) -> String {
    let names = HashSet::new();
    super::wrappers::emit_type_wrapper(
        &api.types[0],
        "sample_core",
        &build_type_path_lookup(api),
        &names,
        &names,
        &names,
        &names,
        &names,
        excluded,
        &names,
        &names,
        &names,
    )
}

fn initializer_count(externs: &str) -> usize {
    externs.matches("#[swift_bridge(init)]").count()
}

#[test]
fn a_map_field_keeps_recorded_and_canonical_initializers() {
    let directory = tempfile::tempdir().unwrap();
    let api = config_api(directory.path(), &[&["name", "retries"]]);
    let excluded = HashSet::new();

    let externs = externs(&api.types[0], &excluded);
    assert_eq!(initializer_count(&externs), 2, "{externs}");

    let canonical = crate::backends::swift::naming::constructor_history_symbol(1);
    let source = [
        "mod sample_core {",
        SOURCE,
        "}",
        &wrappers(&api, &excluded),
        &CONSUMER.replace("__CANONICAL__", &canonical),
    ]
    .join("\n");
    let source_path = directory.path().join("probe.rs");
    let binary = directory.path().join(if cfg!(windows) { "probe.exe" } else { "probe" });
    std::fs::write(&source_path, source).unwrap();
    let mut command = Command::new("rustc");
    add_dependency_search_paths(&mut command)
        .current_dir(directory.path())
        .arg("--edition=2024");
    for name in ["serde", "serde_json"] {
        let library = dependency_rlibs(name)
            .into_iter()
            .next()
            .expect("compiled Rust dependency");
        command.arg("--extern").arg(format!("{name}={}", library.display()));
    }
    let compiled = command.arg(&source_path).arg("-o").arg(&binary).output().unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let run = Command::new(binary).output().unwrap();
    assert!(run.status.success(), "{}", String::from_utf8_lossy(&run.stderr));
}

#[test]
fn an_excluded_map_field_does_not_duplicate_the_recorded_initializer() {
    let directory = tempfile::tempdir().unwrap();
    let api = config_api(directory.path(), &[&["name", "retries", "tags", "limit"]]);
    let excluded = HashSet::from(["Config.labels".to_string()]);

    let externs = externs(&api.types[0], &excluded);
    assert_eq!(initializer_count(&externs), 1, "{externs}");
    let wrappers = wrappers(&api, &excluded);
    assert_eq!(wrappers.matches("pub fn new").count(), 1, "{wrappers}");
}

#[test]
fn json_bridged_constructor_parameters_are_not_passed_as_native_swift_values() {
    let directory = tempfile::tempdir().unwrap();
    let mut api = config_api(directory.path(), &[]);
    api.types[0].fields.retain(|field| field.name == "limit");
    let config: crate::core::config::NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample_core\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    let config = config.resolve().unwrap().remove(0);

    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();

    let facade = files
        .iter()
        .find(|file| file.content.contains("func intoRust() throws -> RustBridge.Config"))
        .expect("first-class Config");
    assert!(
        !facade.content.contains("return RustBridge.Config("),
        "{}",
        facade.content
    );
}
