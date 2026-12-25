//! Generated Node bindings cancel a running call through an `AbortSignal` (#1244).

#[path = "support/mise_task.rs"]
mod mise_task;

use alef::backends::napi::NapiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Output;

const CORE: &str = include_str!("fixtures/napi_cancel/core.rs.txt");
const PROBE: &str = include_str!("fixtures/napi_cancel/probe.cjs");

fn write(root: &Path, relative: &Path, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
    std::fs::write(path, content).expect("fixture file");
}

fn prepare(root: &Path) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), CORE);
    write(
        root,
        Path::new("crates/sample-core/Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
         [dependencies]\ntokio={version='1',features=['time']}\n\
         futures-util='0.3'\nserde={version='1',features=['derive']}\n",
    );
    let raw: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["node"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.node.extra_dependencies]
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
futures-util = "0.3"

[[crates.adapters]]
name = "ticks"
pattern = "streaming"
core_path = "ticks"
owner_type = "Napper"
item_type = "Tick"
error_type = "TickError"
[[crates.adapters.params]]
name = "request"
type = "TickRequest"
"#,
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolved configuration").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("node".into(), root.join("crates/sample-core-node/src"));
    let source = root.join("crates/sample-core/src/lib.rs");
    let api = alef::extract::extractor::extract(&[&source], "sample_core", "0.1.0", None).expect("public extraction");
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
    let bindings = NapiBackend.generate_bindings(&api, &config).expect("complete bindings");
    assert!(
        bindings.iter().any(|file| file.content.contains("alef_run_local(vec!")),
        "the `&mut self` export must run on the blocking pool"
    );
    for file in bindings {
        write(root, &file.path, &file.content);
    }
    let stubs = NapiBackend.generate_type_stubs(&api, &config).expect("type stubs");
    for file in &stubs {
        write(root, &file.path, &file.content);
    }
    let declarations = stubs
        .iter()
        .find(|file| file.path.ends_with("index.d.ts"))
        .expect("index.d.ts");
    assert_eq!(
        declarations.content.matches("signal?: AbortSignal").count(),
        6,
        "{}",
        declarations.content
    );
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

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn abort_signal_cancels_running_calls_in_node() {
    let directory = tempfile::tempdir().expect("native fixture");
    prepare(directory.path());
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
    write(&binding, Path::new("probe.cjs"), PROBE);
    // The probe awaits calls that run for a minute unless cancellation works, so a hang fails too.
    let output = mise_task::mise_run_without_lock(&binding, "probe")
        .output()
        .expect("Node runtime");
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "cancellation: 23 checks passed\n"
    );
}
