//! #1654: every default of a generated R wrapper can be evaluated.

use alef::backends::extendr::ExtendrBackend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::process::Command;

const CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Derived { pub name: String }

#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Manual { pub name: String }

impl Default for Manual {
    fn default() -> Self { Self { name: String::new() } }
}

impl Manual {
    pub fn default() -> Self { <Self as Default>::default() }
}

pub fn derived(options: Derived) -> String { options.name }
pub fn manual(options: Manual) -> String { options.name }
"#;

/// Sources the wrappers with `.Call` replaced, then evaluates each default where R would.
const EVALUATE: &str = r#"
env <- new.env()
env$.Call <- function(symbol, ...) symbol
sys.source(commandArgs(TRUE)[1], envir = env)
for (name in c("derived", "manual")) {
  defaults <- formals(env[[name]])
  for (i in seq_along(defaults)) {
    if (nzchar(deparse1(defaults[[i]]))) cat(name, eval(defaults[[i]], env), "\n")
  }
}
"#;

#[test]
#[ignore = "requires R"]
fn should_evaluate_every_default_of_the_generated_wrappers() {
    let dir = tempfile::tempdir().expect("tempdir");
    let root = dir.path();
    let source = root.join("lib.rs");
    std::fs::write(&source, CORE).expect("source");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.1.0", None).expect("extracts");
    let config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages = [\"r\"]\n[[crates]]\nname = \"sample\"\nsources = []\n\
         [crates.r]\npackage_name = \"sample\"\n",
    )
    .expect("configuration")
    .resolve()
    .expect("resolves")
    .remove(0);
    let wrappers = ExtendrBackend
        .generate_public_api(&api, &config)
        .expect("generates the API")
        .into_iter()
        .find(|file| file.path.ends_with("extendr-wrappers.R"))
        .expect("extendr-wrappers.R");

    let generated = root.join("extendr-wrappers.R");
    std::fs::write(&generated, &wrappers.content).expect("wrappers");
    let script = root.join("evaluate.R");
    std::fs::write(&script, EVALUATE).expect("script");
    let output = Command::new("Rscript")
        .arg(&script)
        .arg(&generated)
        .output()
        .expect("runs Rscript");

    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stderr),
        wrappers.content
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "manual wrap__Manual__default"
    );
}
