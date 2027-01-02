//! One minimal project for the fixtures that run the generated wrapper tests of the dynamic
//! backends (Python, Node, Ruby, PHP, R, Elixir) with the real toolchain.

use std::path::Path;
use std::process::Command;

use crate::core::backend::GeneratedFile;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;

const SOURCE: &str = r#"
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Color {
    #[default]
    DeepRed,
    SkyBlue,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Shape {
    Dot,
    Circle { radius: f64 },
    Blob { data: Vec<u8>, items: Vec<serde_json::Value> },
    Meta { extra: serde_json::Value },
    Group { colors: Vec<Color> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Mode {
    Fast,
    Slow,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Inner {
    pub label: String,
    pub weight: u32,
    #[serde(rename = "type")]
    pub kind: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    pub name: String,
    pub retries: u32,
    pub color: Color,
    pub tags: Vec<String>,
    pub inner: Option<Inner>,
    pub shape: Option<Shape>,
    pub extra: serde_json::Value,
    pub data: Vec<u8>,
    pub shapes: Option<Vec<Shape>>,
}

impl Options {
    pub fn default() -> Self {
        Default::default()
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Limits {
    pub max: u32,
}

impl Limits {
    pub fn default() -> Self {
        Default::default()
    }
}

pub fn limit(limits: Limits) -> u32 {
    limits.max
}

pub struct Session {
    name: String,
}

impl Session {
    pub fn new(name: String) -> Self {
        Self { name }
    }
    pub fn push(&self, values: Vec<String>, flag: bool) -> u32 {
        let _ = (flag, &self.name);
        values.len() as u32
    }
}

pub fn render(options: Options) -> String {
    options.name
}

pub fn build(title: String, count: u32, label: Option<String>) -> String {
    format!("{title}{count}{label:?}")
}

pub fn draw(title: String, shapes: Option<Vec<Shape>>, caption: Option<String>) -> String {
    format!("{title}{}{caption:?}", shapes.map_or(0, |shapes| shapes.len()))
}

pub fn outline(name: String) -> Option<Vec<Shape>> {
    (!name.is_empty()).then(Vec::new)
}

pub fn modes() -> Vec<Mode> {
    Vec::new()
}

pub fn toggle(first: bool, second: bool) -> bool {
    first && !second
}

pub fn delete(name: String) -> String {
    name
}

pub async fn fetch(url: String) -> String {
    url
}
"#;

pub(crate) fn surface() -> ApiSurface {
    let directory = tempfile::tempdir().expect("source directory");
    let source = directory.path().join("lib.rs");
    std::fs::write(&source, SOURCE).expect("write source");
    crate::extract::extractor::extract(&[&source], "demo", "0.1.0", None).expect("extract")
}

/// A `demo` crate generating `language`, with `table` appended to the config.
pub(crate) fn config(language: &str, table: &str) -> ResolvedCrateConfig {
    let toml = format!(
        "[workspace]\nlanguages = [\"{language}\"]\n[[crates]]\nname = \"demo\"\nsources = []\n\
         [crates.{language}]\nwrapper_tests = true\n{table}"
    );
    let parsed: NewAlefConfig = toml::from_str(&toml).expect("config parses");
    parsed.resolve().expect("config resolves").remove(0)
}

pub(crate) fn write(root: &Path, files: &[GeneratedFile]) {
    for file in files {
        let path = root.join(&file.path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
        std::fs::write(path, &file.content).expect("write generated file");
    }
}

fn run(program: &Path, args: &[&str], directory: &Path) -> (bool, String) {
    let output = Command::new(program)
        .args(args)
        .current_dir(directory)
        .output()
        .expect("execute the toolchain");
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8_lossy(&text).into_owned())
}

/// The suite passes on the generated wrappers, and fails on each of them broken in one way.
///
/// `breakages` are `(file, text, replacement)`; the text must occur in the file.
pub(crate) fn assert_suite_catches(program: &Path, args: &[&str], directory: &Path, breakages: &[(&Path, &str, &str)]) {
    let (passed, output) = run(program, args, directory);
    assert!(passed, "the generated suite must pass:\n{output}");
    for (file, text, replacement) in breakages {
        let original = std::fs::read_to_string(file).expect("read wrapper");
        assert!(
            original.contains(text),
            "`{text}` is not in {}:\n{original}",
            file.display()
        );
        std::fs::write(file, original.replacen(text, replacement, 1)).expect("break wrapper");
        let (passed, output) = run(program, args, directory);
        std::fs::write(file, original).expect("restore wrapper");
        assert!(
            !passed,
            "replacing `{text}` with `{replacement}` must fail the suite:\n{output}"
        );
    }
}

/// A gate CI does not require lets its fixture pass by skipping.
#[test]
fn ci_requires_every_toolchain_of_the_generated_wrapper_fixtures() {
    let parsed: serde_json::Value = serde_saphyr::from_str(super::ci_workflow::CI_WORKFLOW).expect("CI workflow YAML");
    let steps = parsed["jobs"]["test"]["steps"].as_array().expect("test job steps");
    let step = steps
        .iter()
        .find(|step| {
            step["run"]
                .as_str()
                .is_some_and(|run| run.contains("_and_catch_broken_wrappers"))
        })
        .expect("a step of the test job runs the wrapper fixtures");
    for gate in [
        super::toolchain::PYTHON,
        super::toolchain::NODE,
        super::toolchain::PHP,
        super::toolchain::R,
        super::toolchain::ELIXIR_SCRIPT,
        super::toolchain::RSPEC,
    ] {
        assert_eq!(
            step["env"][gate.require_env()].as_str(),
            Some("1"),
            "{}",
            gate.require_env()
        );
    }
    assert!(
        steps
            .iter()
            .any(|step| step["uses"].as_str().is_some_and(|uses| uses.contains("setup-php"))),
        "the test job must install PHP"
    );
}
