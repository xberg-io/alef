//! alef#1247: a `thiserror` enum that bindings receive as data is bound as a value enum.

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;

const DERIVED: &str = "#[derive(Debug, thiserror::Error)]";
const PLAIN: &str = "#[derive(Debug)]";
const MESSAGE: &str = "#[error(\"bad input\")]";

fn try_extract(source: &str) -> anyhow::Result<ApiSurface> {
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
    super::super::extract(&config, &root.join("alef.toml"), true)
}

fn surface(api: &ApiSurface) -> serde_json::Value {
    serde_json::json!({ "types": api.types, "enums": api.enums, "errors": api.errors, "functions": api.functions })
}

fn names<'a>(items: impl Iterator<Item = &'a String>) -> Vec<&'a str> {
    items.map(String::as_str).collect()
}

#[test]
fn should_bind_a_payload_only_error_enum_exactly_as_a_plain_enum() {
    let source = |derive: &str, message: &str| {
        format!(
            "{derive} pub enum ConfigError {{ {message} Invalid }}\n#[derive(Debug)] pub enum BuildError {{ Config(ConfigError) }}\n"
        )
    };

    let api = try_extract(&source(DERIVED, MESSAGE)).expect("the reporter's source must extract");

    let control = try_extract(&source(PLAIN, "")).expect("the control source extracts");
    assert_eq!(surface(&api), surface(&control));
    assert_eq!(
        names(api.enums.iter().map(|item| &item.name)),
        ["ConfigError", "BuildError"]
    );
}

#[test]
fn should_bind_a_payload_only_error_enum_wrapped_by_another_error() {
    let api = try_extract(
        "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
         #[derive(Debug, thiserror::Error)] pub enum BuildError { #[error(transparent)] Config(#[from] ConfigError) }\n\
         pub fn build() -> Result<(), BuildError> { Ok(()) }\n",
    )
    .expect("a transparent wrapper must extract");

    assert_eq!(names(api.enums.iter().map(|item| &item.name)), ["ConfigError"]);
    assert_eq!(names(api.errors.iter().map(|item| &item.name)), ["BuildError"]);
    assert!(!api.errors[0].variants[0].fields[0].binding_excluded);
}

#[test]
fn should_keep_a_thrown_error_as_an_exception_and_drop_it_from_wrapping_error_variants() {
    let api = try_extract(
        "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
         #[derive(Debug, thiserror::Error)] pub enum BuildError { #[error(transparent)] Config(#[from] ConfigError) }\n\
         pub fn load() -> Result<(), ConfigError> { Ok(()) }\n\
         pub fn build() -> Result<(), BuildError> { Ok(()) }\n",
    )
    .expect("an error that is thrown and wrapped must extract");

    assert_eq!(
        names(api.errors.iter().map(|item| &item.name)),
        ["ConfigError", "BuildError"]
    );
    assert!(api.enums.is_empty());
    assert!(api.errors[1].variants[0].fields[0].binding_excluded);
}

#[test]
fn should_reject_an_error_enum_that_is_both_thrown_and_stored_as_data() {
    let error = try_extract(
        "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
         pub struct Report { pub failure: ConfigError }\n\
         pub fn load() -> Result<Report, ConfigError> { Err(ConfigError::Invalid) }\n",
    )
    .expect_err("one host name cannot be both an exception and a value");

    let message = format!("{error:#}");
    assert!(message.contains("field Report.failure"), "{message}");
    assert!(message.contains("lossy_sanitized_surface"), "{message}");
}

#[test]
fn should_leave_an_unreferenced_error_enum_as_an_exception() {
    let api = try_extract(
        "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
         pub fn load() -> Result<(), ConfigError> { Ok(()) }\n",
    )
    .expect("extract");

    assert_eq!(names(api.errors.iter().map(|item| &item.name)), ["ConfigError"]);
    assert!(api.enums.is_empty());
}

/// The reporter's types, with a function so that every backend converts them in both directions.
const REPRODUCER: &str = "#[derive(Debug, thiserror::Error)] pub enum ConfigError { #[error(\"bad\")] Invalid }\n\
     #[derive(Debug)] pub enum BuildError { Config(ConfigError) }\n\
     pub fn describe(failure: BuildError) -> BuildError { failure }\n";

fn generate(backend: &dyn crate::core::backend::Backend, source: &str) -> String {
    let api = try_extract(source).expect("the source extracts");
    let config = ResolvedCrateConfig {
        name: "sample".to_string(),
        ..Default::default()
    };
    let files = backend.generate_bindings(&api, &config).expect("bindings generate");
    files.into_iter().map(|file| file.content).collect()
}

#[test]
fn should_share_a_python_data_enum_that_is_neither_clone_nor_serde() {
    let generated = generate(&crate::backends::pyo3::Pyo3Backend, REPRODUCER);

    assert!(
        generated.contains("inner: std::sync::Arc<sample::BuildError>"),
        "{generated}"
    );
    assert!(
        generated.contains("impl From<&sample::ConfigError> for ConfigError"),
        "{generated}"
    );
    assert!(
        generated.contains("\"BuildError does not implement serde::Serialize\""),
        "the stand-in impl fails instead of forwarding to the core enum:\n{generated}"
    );
    assert!(
        !generated.contains("impl From<BuildError> for sample::BuildError"),
        "{generated}"
    );
}

#[test]
fn should_stand_in_a_variant_for_a_unit_enum_payload_without_default() {
    for backend in [
        &crate::backends::napi::NapiBackend as &dyn crate::core::backend::Backend,
        &crate::backends::wasm::WasmBackend,
    ] {
        let generated = generate(backend, REPRODUCER);

        assert!(
            generated.contains("Self::Config(sample::ConfigError::Invalid)"),
            "{}: {generated}",
            backend.name()
        );
    }
}

#[test]
fn should_fall_back_to_the_first_variant_of_an_elixir_data_enum_without_default() {
    let generated = generate(&crate::backends::rustler::RustlerBackend, REPRODUCER);

    assert!(
        generated.contains("_ => sample::BuildError::Config(val.config.unwrap_or_default().into())"),
        "{generated}"
    );
}
