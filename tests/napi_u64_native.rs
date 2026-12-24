//! Generated Node bindings for `u64`/`usize`, built and called from Node (#1232, #1228).

#[path = "support/mise_task.rs"]
mod mise_task;

use alef::backends::napi::NapiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use alef::core::ir::{PrimitiveType, TypeRef};
use std::path::Path;
use std::process::Output;

const CORE: &str = include_str!("fixtures/napi_u64/core.rs.txt");

fn write(root: &Path, relative: &Path, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
    std::fs::write(path, content).expect("fixture file");
}

fn prepare(root: &Path, u64_as_bigint: bool) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), CORE);
    write(
        root,
        Path::new("crates/sample-core/Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
         [dependencies]\nserde={version='1',features=['derive']}\nserde_json='1'\n\
         thiserror='2'\nasync-trait='0.1'\n",
    );
    let raw: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["node"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]
error_type = "SampleCoreError"

[[crates.trait_bridges]]
trait_name = "Scorer"
register_fn = "register_scorer"
registry_getter = "sample_core::registry"

[crates.node]
u64_as_bigint = {u64_as_bigint}
"#
    ))
    .expect("configuration");
    let mut config = raw.resolve().expect("resolved configuration").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("node".into(), root.join("crates/sample-core-node/src"));
    let source = root.join("crates/sample-core/src/lib.rs");
    let mut api =
        alef::extract::extractor::extract(&[&source], "sample_core", "0.1.0", None).expect("public extraction");
    // The registry is the Rust side of the trait bridge, not part of the bound surface.
    api.types
        .retain(|typ| !["Lock", "Registry"].contains(&typ.name.as_str()));
    api.functions.retain(|function| function.name != "registry");
    // What the extraction pipeline makes of a homogeneous tuple field.
    let range = api
        .types
        .iter_mut()
        .filter(|typ| typ.name == "Stats")
        .flat_map(|typ| typ.fields.iter_mut())
        .find(|field| field.name == "range")
        .expect("the tuple field");
    range.ty = TypeRef::Vec(Box::new(TypeRef::Primitive(PrimitiveType::Usize)));
    range.sanitized = true;
    // The scaffold adds `napi-build` when the crate has a build script.
    write(
        root,
        Path::new("crates/sample-core-node/build.rs"),
        "fn main() { napi_build::setup(); }\n",
    );
    for file in alef::scaffold::scaffold(&api, &config, &[Language::Node]).expect("canonical scaffold") {
        if file.path.starts_with("crates/sample-core-node")
            || file.path.starts_with(root.join("crates/sample-core-node"))
        {
            write(root, &file.path, &file.content);
        }
    }
    for file in NapiBackend.generate_bindings(&api, &config).expect("complete bindings") {
        write(root, &file.path, &file.content);
    }
    let tasks = mise_task::fixture_config_with_tools(
        "[tasks.build]\nrun='cargo build --jobs 2'\n[tasks.probe]\nrun='node probe.cjs'\n",
        &["node"],
    );
    write(root, Path::new("crates/sample-core-node/mise.toml"), &tasks);
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn build_and_probe(u64_as_bigint: bool, probe: &str, expected: &str) {
    let directory = tempfile::tempdir().expect("native fixture");
    prepare(directory.path(), u64_as_bigint);
    let binding = directory.path().join("crates/sample-core-node");
    let built = mise_task::mise_run_without_lock(&binding, "build")
        .env_remove("CARGO_TARGET_DIR")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("native build");
    assert_success(&built);
    let library = format!(
        "target/debug/{}sample_core_node{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    std::fs::copy(binding.join(library), binding.join("index.node")).expect("native addon");
    write(&binding, Path::new("probe.cjs"), probe);
    let output = mise_task::mise_run_without_lock(&binding, "probe")
        .output()
        .expect("Node runtime");
    assert_success(&output);
    assert_eq!(String::from_utf8_lossy(&output.stdout), expected);
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn unsigned_results_are_exact_numbers_or_errors_in_node() {
    build_and_probe(
        false,
        include_str!("fixtures/napi_u64/numbers.cjs"),
        "u64 numbers: 37 checks passed\n",
    );
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn opted_in_u64_round_trips_as_bigint_in_node() {
    build_and_probe(
        true,
        include_str!("fixtures/napi_u64/bigint.cjs"),
        "u64 bigint: 38 checks passed\n",
    );
}
