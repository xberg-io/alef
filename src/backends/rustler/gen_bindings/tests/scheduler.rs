//! End-to-end coverage of the BEAM scheduler each generated NIF is pinned to.
//!
//! Rustler defaults a NIF to a normal scheduler thread. Every process scheduled onto that thread
//! waits until the NIF returns, so a free function that parses, converts, extracts or downloads on
//! a normal scheduler stalls unrelated work for as long as it runs. These tests exercise the
//! generator, not the generated crate: they assert the `#[rustler::nif(schedule = ...)]` attribute
//! emitted for each function shape.

use super::{RustlerBackend, test_api};
use crate::core::backend::Backend;
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::new_config::NewAlefConfig;
use crate::core::ir::{ApiSurface, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

fn config_with_elixir(extra: &str) -> ResolvedCrateConfig {
    let toml = format!(
        r#"
[workspace]
languages = ["elixir"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.elixir]
app_name = "my_lib"
{extra}
"#
    );
    let cfg: NewAlefConfig = toml::from_str(&toml).expect("test config must parse");
    cfg.resolve().expect("test config must resolve").remove(0)
}

fn generated_native(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    RustlerBackend
        .generate_bindings(api, config)
        .expect("native binding generation must succeed")
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("expected native lib.rs")
        .content
        .clone()
}

fn string_param(name: &str) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty: TypeRef::String,
        ..ParamDef::default()
    }
}

fn process_function() -> FunctionDef {
    FunctionDef {
        name: "process".to_string(),
        rust_path: "my_lib::process".to_string(),
        params: vec![string_param("source"), string_param("config")],
        return_type: TypeRef::String,
        error_type: Some("ProcessError".to_string()),
        ..FunctionDef::default()
    }
}

fn zero_arg_function(name: &str) -> FunctionDef {
    FunctionDef {
        name: name.to_string(),
        rust_path: format!("my_lib::{name}"),
        return_type: TypeRef::Vec(Box::new(TypeRef::String)),
        ..FunctionDef::default()
    }
}

fn download_function() -> FunctionDef {
    FunctionDef {
        name: "download_language".to_string(),
        rust_path: "my_lib::download_language".to_string(),
        params: vec![string_param("name")],
        return_type: TypeRef::Bytes,
        ..FunctionDef::default()
    }
}

/// Regression test for a shipped defect: `process(source, config)` in
/// tree-sitter-language-pack takes only `String` parameters and parses a whole source file, yet it
/// was emitted as a plain `#[rustler::nif]`.
#[test]
fn string_parameter_free_function_is_pinned_to_the_dirty_cpu_scheduler() {
    let mut api = test_api();
    api.functions = vec![process_function()];

    let content = generated_native(&api, &config_with_elixir(""));

    assert!(
        content.contains("#[rustler::nif(schedule = \"DirtyCpu\")]\npub fn process("),
        "a parsing free function must not run on a normal scheduler:\n{content}"
    );
}

/// `manifest_languages()` takes no parameters and still reads and parses a manifest, so an empty
/// signature is not evidence that the call is cheap.
#[test]
fn zero_parameter_free_function_is_pinned_to_the_dirty_cpu_scheduler() {
    let mut api = test_api();
    api.functions = vec![zero_arg_function("manifest_languages")];

    let content = generated_native(&api, &config_with_elixir(""));

    assert!(
        content.contains("#[rustler::nif(schedule = \"DirtyCpu\")]\npub fn manifest_languages("),
        "a zero-argument free function still calls into the core crate:\n{content}"
    );
}

/// A download blocks on the network without burning a CPU core. `[crates.elixir] io_bound_functions`
/// is how a consumer says so; it outranks the CPU-bound default.
#[test]
fn io_bound_function_listed_in_config_is_pinned_to_the_dirty_io_scheduler() {
    let mut api = test_api();
    api.functions = vec![download_function(), process_function()];

    let content = generated_native(
        &api,
        &config_with_elixir("io_bound_functions = [\"download_language\"]"),
    );

    assert!(
        content.contains("#[rustler::nif(schedule = \"DirtyIo\")]\npub fn download_language("),
        "a download must run on the dirty IO scheduler:\n{content}"
    );
    assert!(
        content.contains("#[rustler::nif(schedule = \"DirtyCpu\")]\npub fn process("),
        "listing one function as IO-bound must not move the others:\n{content}"
    );
}

/// `crawlconfig_validate` is a free NIF generated from `CrawlConfig::validate`, and its body calls
/// `obj.validate()` on a value deserialized at the NIF edge. The generator cannot see that body
/// either: validation compiles user-supplied path regexes and stats the browser executable, so a
/// value method is core work of the same order as a delegated free function. The end-to-end path
/// (not just the unit classifier) must pin it to the dirty CPU scheduler.
#[test]
fn non_opaque_value_method_that_delegates_runs_on_the_dirty_cpu_scheduler() {
    let mut api = test_api();
    api.types = vec![TypeDef {
        name: "Config".to_string(),
        rust_path: "my_lib::Config".to_string(),
        has_default: true,
        has_serde: true,
        methods: vec![MethodDef {
            name: "validate".to_string(),
            receiver: Some(ReceiverKind::Ref),
            return_type: TypeRef::Unit,
            error_type: Some("ValidationError".to_string()),
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    }];

    let content = generated_native(&api, &config_with_elixir(""));

    assert!(
        content.contains("#[rustler::nif(schedule = \"DirtyCpu\")]\npub fn config_validate("),
        "a value method that calls into the core must not block a normal scheduler:\n{content}"
    );
}

/// The explicit normal-scheduler list applies to a value-method NIF by its generated name, so a
/// consumer can keep a genuinely cheap accessor off the dirty scheduler.
#[test]
fn value_method_listed_as_normal_stays_on_the_normal_scheduler() {
    let mut api = test_api();
    api.types = vec![TypeDef {
        name: "Config".to_string(),
        rust_path: "my_lib::Config".to_string(),
        has_default: true,
        has_serde: true,
        methods: vec![MethodDef {
            name: "validate".to_string(),
            receiver: Some(ReceiverKind::Ref),
            return_type: TypeRef::Unit,
            error_type: Some("ValidationError".to_string()),
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    }];

    let content = generated_native(
        &api,
        &config_with_elixir("normal_scheduler_functions = [\"config_validate\"]"),
    );

    assert!(
        content.contains("#[rustler::nif]\npub fn config_validate("),
        "an explicitly trivial value method must stay on the normal scheduler:\n{content}"
    );
}

/// `[crates.elixir] normal_scheduler_functions` is the escape hatch for a free function that only
/// reads a value: it outranks the CPU-bound default.
#[test]
fn trivial_accessor_listed_as_normal_stays_on_the_normal_scheduler() {
    let mut api = test_api();
    api.functions = vec![zero_arg_function("version")];

    let content = generated_native(&api, &config_with_elixir("normal_scheduler_functions = [\"version\"]"));

    assert!(
        content.contains("#[rustler::nif]\npub fn version("),
        "an explicitly trivial accessor must stay on the normal scheduler:\n{content}"
    );
}

/// An async free function is emitted as a sync wrapper around a blocking runtime call, already
/// scheduled on the dirty CPU scheduler. It must keep that attribute and must never be moved to
/// the IO pool by the classification above.
#[test]
fn async_free_function_keeps_its_existing_scheduler_attribute() {
    let mut api = test_api();
    api.functions = vec![FunctionDef {
        name: "convert".to_string(),
        rust_path: "my_lib::convert".to_string(),
        params: vec![string_param("source")],
        return_type: TypeRef::String,
        error_type: Some("ConvertError".to_string()),
        is_async: true,
        ..FunctionDef::default()
    }];

    let content = generated_native(&api, &config_with_elixir("io_bound_functions = [\"convert\"]"));

    assert!(
        content.contains("#[rustler::nif(schedule = \"DirtyCpu\")]\npub fn convert_async("),
        "the async wrapper's existing attribute must not change:\n{content}"
    );
    assert!(
        !content.contains("DirtyIo"),
        "an async NIF must not gain a dirty IO attribute:\n{content}"
    );
}
