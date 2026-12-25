//! Shapes that generated uncompilable bindings around a data enum.

use crate::core::backend::Backend;
use crate::core::config::{Language, ResolvedCrateConfig};

fn generate(backend: &dyn Backend, source: &str) -> anyhow::Result<String> {
    let dir = tempfile::tempdir().expect("create fixture directory");
    let _cwd = crate::test_support::CwdGuard::enter(dir.path());
    let root = std::env::current_dir().expect("read fixture directory");
    let manifest = root.join("Cargo.toml");
    std::fs::write(&manifest, "[package]\nname = \"sample\"\nversion = \"1.0.0\"\n").expect("write manifest");
    let path = root.join("lib.rs");
    std::fs::write(&path, source).expect("write fixture source");
    let config = ResolvedCrateConfig {
        name: "sample".to_string(),
        sources: vec![path],
        version_from: manifest.to_string_lossy().into_owned(),
        languages: vec![Language::Python],
        ..Default::default()
    };
    let api = super::super::extract(&config, &root.join("alef.toml"), true)?;
    let files = backend.generate_bindings(&api, &config)?;
    Ok(files.into_iter().map(|file| file.content).collect())
}

const DERIVED: &str = "#[derive(Clone, serde::Serialize, serde::Deserialize)]";

fn describe(derives: &str) -> String {
    format!(
        "{derives} pub enum Kind {{ Fast }}\n{derives} pub enum Build {{ Config(Kind) }}\n\
         pub fn describe(failure: Build) -> String {{ String::new() }}\n"
    )
}

#[test]
fn should_decode_a_php_enum_parameter_without_default_or_throw() {
    let generated = generate(&crate::backends::php::PhpBackend, &describe(DERIVED)).expect("PHP generates");

    assert!(generated.contains("panic!(\"invalid `failure`: {e}\")"), "{generated}");
    assert!(generated.contains("__alef_catch_panic(|| Ok("), "{generated}");
}

#[test]
fn should_refuse_a_php_enum_parameter_that_has_no_serde_and_no_default() {
    let error = generate(&crate::backends::php::PhpBackend, &describe("")).expect_err("PHP cannot decode it");

    assert!(
        error
            .to_string()
            .contains("PHP cannot pass `Build` as parameter `failure`"),
        "{error}"
    );
}

#[test]
fn should_refuse_a_c_parameter_that_moves_an_enum_without_clone() {
    let error = generate(&crate::backends::ffi::FfiBackend, &describe("")).expect_err("the handle cannot be copied");

    assert!(
        error.to_string().contains("cannot pass `Build` by value to `describe`"),
        "{error}"
    );
}

#[test]
fn should_accept_a_borrowed_c_parameter_of_an_enum_without_clone() {
    let source = "pub enum Kind { Fast }\npub enum Build { Config(Kind) }\n\
         pub fn describe(failure: &Build) -> String { String::new() }\n";

    let generated = generate(&crate::backends::ffi::FfiBackend, source).expect("a borrow needs no clone");

    assert!(!generated.contains("failure_rs_owned"), "{generated}");
}

#[test]
fn should_move_a_python_exception_off_the_name_of_a_type() {
    let source = "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
         #[derive(Debug, thiserror::Error)] pub enum RunError { #[error(transparent)] Config(#[from] ConfigError) }\n\
         #[derive(Debug)] pub enum Build { Config(ConfigError) }\n\
         pub fn run() -> Result<(), RunError> { Ok(()) }\n";

    let generated = generate(&crate::backends::pyo3::Pyo3Backend, source).expect("Python generates");

    assert!(
        generated.contains("create_exception!(_sample, RunConfigError, RunError)"),
        "{generated}"
    );
    assert!(
        !generated.contains("create_exception!(_sample, ConfigError"),
        "{generated}"
    );
}

#[test]
fn should_keep_the_python_exception_name_when_no_type_holds_it() {
    let source = "#[derive(Debug, thiserror::Error)] pub enum RunError { #[error(\"bad\")] Config }\n\
         pub fn run() -> Result<(), RunError> { Ok(()) }\n";

    let generated = generate(&crate::backends::pyo3::Pyo3Backend, source).expect("Python generates");

    assert!(
        generated.contains("create_exception!(_sample, ConfigError, RunError)"),
        "{generated}"
    );
}

#[test]
fn should_move_a_php_exception_off_the_name_of_a_type() {
    let source = "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
         #[derive(Debug, thiserror::Error)] pub enum RunError { #[error(transparent)] Config(#[from] ConfigError) }\n\
         #[derive(Debug)] pub enum Build { Config(ConfigError) }\n\
         pub fn run() -> Result<(), RunError> { Ok(()) }\n";

    let generated = generate(&crate::backends::php::PhpBackend, source).expect("PHP generates");

    assert!(generated.contains("RunConfigError"), "{generated}");
}

#[test]
fn should_refuse_a_c_parameter_that_moves_a_struct_without_clone() {
    let source = "pub struct Job { pub id: u32 }\npub fn run(job: Job) -> u32 { job.id }\n";

    let error = generate(&crate::backends::ffi::FfiBackend, source).expect_err("the handle cannot be copied");

    assert!(
        error.to_string().contains("cannot pass `Job` by value to `run`"),
        "{error}"
    );
}

#[test]
fn should_move_a_c_parameter_that_implements_clone_by_hand() {
    let source = "pub struct Job { pub id: u32 }\n\
         impl Clone for Job { fn clone(&self) -> Self { Job { id: self.id } } }\n\
         pub fn run(job: Job) -> u32 { job.id }\n";

    let generated = generate(&crate::backends::ffi::FfiBackend, source).expect("a hand-written Clone counts");

    assert!(generated.contains(".clone()"), "{generated}");
}

#[test]
fn should_throw_on_an_optional_php_enum_argument_that_is_not_one() {
    let source = "#[derive(Clone, serde::Serialize, serde::Deserialize)] pub enum Kind { Fast }\n\
         #[derive(Clone, serde::Serialize, serde::Deserialize)] pub enum Build { Config(Kind) }\n\
         pub fn describe(failure: Option<Build>) -> String { String::new() }\n";

    let generated = generate(&crate::backends::php::PhpBackend, source).expect("PHP generates");

    assert!(
        generated.contains(".or_else(|_| serde_json::from_str(s))"),
        "{generated}"
    );
    assert!(generated.contains("panic!(\"invalid `failure`: {e}\")"), "{generated}");
    assert!(generated.contains("__alef_catch_panic(|| Ok("), "{generated}");
}

const RUBY_ERRORS: &str = "#[derive(Debug, thiserror::Error)] pub enum RunError { #[error(\"bad\")] Config }\n\
     pub fn run() -> Result<(), RunError> { Ok(()) }\n";

#[test]
fn should_move_a_ruby_exception_off_the_name_of_a_class() {
    let source = format!("pub struct ConfigError {{ pub reason: String }}\n{RUBY_ERRORS}");

    let generated = generate(&crate::backends::magnus::MagnusBackend, &source).expect("Ruby generates");

    assert!(generated.contains("define_error(\"RunConfigError\""), "{generated}");
}

#[test]
fn should_keep_the_ruby_exception_name_beside_an_enum_without_a_class() {
    let source = format!("pub enum ConfigError {{ Missing }}\n{RUBY_ERRORS}");

    let generated = generate(&crate::backends::magnus::MagnusBackend, &source).expect("Ruby generates");

    assert!(generated.contains("define_error(\"ConfigError\""), "{generated}");
}

#[test]
fn should_escape_a_zig_parameter_named_after_a_keyword() {
    let source = "pub fn describe(error: String) -> String { error }\n";

    let generated = generate(&crate::backends::zig::ZigBackend, source).expect("Zig generates");

    assert!(generated.contains("error_: []const u8"), "{generated}");
    assert!(!generated.contains("(error: []const u8"), "{generated}");
}
