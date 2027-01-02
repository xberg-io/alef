use crate::backends::swift::gen_bindings::SwiftBackend;
use crate::codegen::generators::type_paths::build_type_path_lookup;
use crate::core::backend::Backend;
use crate::core::ir::{ApiSurface, CoreWrapper, FieldDef, TypeDef, TypeRef};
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
    )
    .built();
    assert_eq!(full.0.labels["k"], "v");
    assert_eq!(full.0.tags, Some(vec!["t".to_string()]));
    let none = Config::__CANONICAL__("c".to_string(), 4, "{}".to_string(), "null".to_string(), "null".to_string()).built();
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

pub(super) fn externs(ty: &TypeDef, excluded: &HashSet<String>) -> String {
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

pub(super) fn wrappers(api: &ApiSurface, excluded: &HashSet<String>) -> String {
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

/// Canonical and recorded initializers. One that can reject its input is a static function that
/// Swift calls `new`, instead of a `#[swift_bridge(init)]`.
pub(super) fn initializer_count(externs: &str) -> usize {
    externs
        .lines()
        .map(str::trim)
        .filter(|line| {
            *line == "#[swift_bridge(init)]"
                || line.starts_with("#[swift_bridge(associated_to = ")
                    && (!line.contains("swift_name") || line.contains(r#"swift_name = "new""#))
        })
        .count()
}

#[test]
fn a_map_field_keeps_recorded_and_canonical_initializers() {
    let directory = tempfile::tempdir().unwrap();
    let api = config_api(directory.path(), &[&["name", "retries"]]);
    let excluded = HashSet::new();

    let externs = externs(&api.types[0], &excluded);
    assert_eq!(initializer_count(&externs), 2, "{externs}");
    // The canonical signature rejects its JSON text. Swift calls it `new`, not by its symbol.
    assert!(
        externs.contains(r#"#[swift_bridge(associated_to = Config, swift_name = "new")]"#),
        "{externs}"
    );

    let canonical = crate::backends::swift::naming::constructor_history_symbol(1);
    let consumer = CONSUMER.replace("__CANONICAL__", &canonical);
    compile_and_run(directory.path(), &[SOURCE, &wrappers(&api, &excluded), &consumer]);
}

/// The bridge items a rejecting constructor names, and `built()`, which reads the wrapper out of
/// either constructor signature.
pub(super) fn bridge_stubs(wrappers: &str) -> String {
    let mut stubs = String::from(
        "#[derive(Debug)]\npub struct AlefBridgeError(String);\n\
         impl From<String> for AlefBridgeError {\n    fn from(message: String) -> Self {\n        Self(message)\n    }\n}\n\
         trait Built<T> {\n    fn built(self) -> T;\n}\n",
    );
    stubs.push_str(super::bridge_error::CATCH_PANIC_DEFINITION);
    for line in wrappers.lines() {
        if let Some((name, _)) = line.strip_prefix("pub struct ").and_then(|rest| rest.split_once('(')) {
            stubs.push_str(&format!(
                "impl Built<{name}> for {name} {{\n    fn built(self) -> {name} {{\n        self\n    }}\n}}\n\
                 impl Built<{name}> for Result<{name}, AlefBridgeError> {{\n    fn built(self) -> {name} {{\n        \
                 self.unwrap_or_else(|error| panic!(\"{{}}\", error.0))\n    }}\n}}\n"
            ));
        }
    }
    stubs
}

/// Compiles `core` as the `sample_core` module beside the emitted wrappers and runs `main`.
pub(super) fn compile_and_run(directory: &Path, parts: &[&str; 3]) {
    let [core, wrappers, main] = parts;
    let stubs = bridge_stubs(wrappers);
    let source = ["mod sample_core {", core, "}", &stubs, wrappers, main].join("\n");
    let source_path = directory.join("probe.rs");
    let binary = directory.join(if cfg!(windows) { "probe.exe" } else { "probe" });
    std::fs::write(&source_path, source).unwrap();
    let mut command = Command::new("rustc");
    add_dependency_search_paths(&mut command)
        .current_dir(directory)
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

#[test]
fn a_recorded_zero_argument_initializer_is_declared_beside_its_wrapper() {
    let directory = tempfile::tempdir().unwrap();
    let api = config_api(directory.path(), &[&[], &["name"]]);
    let excluded = HashSet::new();

    let externs = externs(&api.types[0], &excluded);
    let wrappers = wrappers(&api, &excluded);

    assert!(externs.contains("fn new() -> Config;"), "{externs}");
    assert!(wrappers.contains("pub fn new() -> Config"), "{wrappers}");
    assert_eq!(initializer_count(&externs), 3, "{externs}");
    assert_eq!(wrappers.matches("-> Config {").count(), 2, "{wrappers}");
    assert_eq!(
        wrappers.matches("-> Result<Config, AlefBridgeError> {").count(),
        1,
        "{wrappers}"
    );
}

#[test]
fn a_json_parameter_that_cannot_be_proven_to_decode_gets_no_initializer() {
    let map = |value: TypeRef| TypeRef::Map(Box::new(TypeRef::String), Box::new(value));
    let named = || TypeRef::Named("Foreign".to_string());
    let field = |ty: TypeRef| FieldDef {
        name: "extra".to_string(),
        ty,
        ..Default::default()
    };
    let cases = [
        ("map of a user type", field(map(named()))),
        (
            "optional list of a user type",
            FieldDef {
                optional: true,
                ..field(TypeRef::Vec(Box::new(named())))
            },
        ),
        ("map of bytes", field(map(TypeRef::Bytes))),
        (
            "sanitized map",
            FieldDef {
                sanitized: true,
                ..field(map(TypeRef::String))
            },
        ),
        (
            "Arc map",
            FieldDef {
                core_wrapper: CoreWrapper::Arc,
                ..field(map(TypeRef::String))
            },
        ),
        (
            "map of Arc",
            FieldDef {
                vec_inner_core_wrapper: CoreWrapper::Arc,
                ..field(map(TypeRef::String))
            },
        ),
    ];
    let directory = tempfile::tempdir().unwrap();
    let api = config_api(directory.path(), &[&["name"]]);
    for (case, extra) in cases {
        let mut ty = api.types[0].clone();
        ty.fields.retain(|field| field.name == "name");
        ty.fields.push(extra);

        let externs = externs(&ty, &HashSet::new());

        assert_eq!(initializer_count(&externs), 1, "{case}: {externs}");
        assert!(externs.contains("fn new(name: String) -> Config;"), "{case}: {externs}");
    }
}

#[test]
fn nested_newtype_parameters_are_decoded_before_they_are_wrapped() {
    const NEWTYPES: &str = r#"
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Index(pub u32);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Table {
    pub rows: Vec<Vec<Index>>,
    pub parent: Option<Option<Index>>,
}
"#;
    const CALL: &str = r##"
fn main() {
    let table = Table::new("[[1,2]]".to_string(), "3".to_string()).built();
    assert_eq!(table.0.rows[0][1].0, 2);
    assert_eq!(table.0.parent.flatten().map(|index| index.0), Some(3));
}
"##;
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, NEWTYPES).unwrap();
    let mut api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    api.types.retain(|ty| ty.name == "Table");

    let wrappers = wrappers(&api, &HashSet::new());

    compile_and_run(directory.path(), &[NEWTYPES, &wrappers, CALL]);
}

pub(super) fn extracted(source_text: &str) -> ApiSurface {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, source_text).unwrap();
    crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap()
}

#[test]
fn a_type_without_fields_declares_no_initializer_it_does_not_define() {
    let mut api = extracted("#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]\npub struct Config {}\n");
    api.types[0].version.constructor_history = vec![vec![]];
    assert!(api.types[0].fields.is_empty() && api.types[0].has_default);

    let externs = externs(&api.types[0], &HashSet::new());

    assert!(!externs.contains("fn new("), "{externs}");
    assert!(!wrappers(&api, &HashSet::new()).contains("fn new("));
}

#[test]
fn a_field_borrowing_static_text_gets_no_initializer() {
    for borrowed in [
        "std::collections::HashMap<&'static str, &'static str>",
        "Option<Vec<&'static str>>",
        "&'static [&'static str]",
        "&'static str",
    ] {
        let mut api = extracted(&format!(
            "#[derive(Clone, Default)]\npub struct Config {{\n    pub name: String,\n    pub extra: {borrowed},\n}}\n"
        ));
        api.types[0].version.constructor_history = vec![vec!["name".to_string()]];

        let externs = externs(&api.types[0], &HashSet::new());

        assert_eq!(initializer_count(&externs), 1, "{borrowed}: {externs}");
        assert!(
            externs.contains("fn new(name: String) -> Config;"),
            "{borrowed}: {externs}"
        );
    }
}

#[test]
fn a_json_parameter_of_a_type_with_lifetimes_gets_no_initializer() {
    let mut api = extracted(
        "#[derive(Clone, Default)]\npub struct Config<'a> {\n    pub name: String,\n    \
         pub extra: std::collections::HashMap<&'a str, &'a str>,\n}\n",
    );
    assert!(api.types[0].has_lifetime_params);
    api.types[0].version.constructor_history = vec![vec!["name".to_string()]];

    let externs = externs(&api.types[0], &HashSet::new());

    assert_eq!(initializer_count(&externs), 1, "{externs}");
}
