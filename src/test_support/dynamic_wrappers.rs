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
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Inner {
    pub label: String,
    pub weight: u32,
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
}

impl Options {
    pub fn default() -> Self {
        Default::default()
    }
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
