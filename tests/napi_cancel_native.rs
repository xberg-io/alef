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
const CONVERTED_CORE: &str = include_str!("fixtures/napi_cancel/converted_stream_core.rs.txt");
const CONVERTED_PROBE: &str = include_str!("fixtures/napi_cancel/converted_stream_probe.cjs");
const BRIDGE_CORE: &str = include_str!("fixtures/napi_cancel/converted_bridge_core.rs.txt");
const BRIDGE_PROBE: &str = include_str!("fixtures/napi_cancel/converted_bridge_probe.cjs");
const SERVICE_CORE: &str = include_str!("fixtures/napi_cancel/service_core.rs.txt");
const SERVICE_PROBE: &str = include_str!("fixtures/napi_cancel/service_probe.cjs");
const SYNC_SERVICE_CORE: &str = include_str!("fixtures/napi_cancel/service_sync_core.rs.txt");
const SYNC_SERVICE_PROBE: &str = include_str!("fixtures/napi_cancel/service_sync_probe.cjs");
const LARGE_OPTION_FIELDS: usize = 1000;
const LARGE_PROBE: &str = include_str!("fixtures/napi_cancel/large_future_probe.cjs");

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

[[crates.adapters]]
name = "count"
pattern = "streaming"
core_path = "count"
owner_type = "Napper"
item_type = "Tick"
error_type = "TickError"
[[crates.adapters.params]]
name = "from"
type = "u32"
[[crates.adapters.params]]
name = "step"
type = "u64"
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
    assert!(
        declarations
            .content
            .contains("export declare function count(engine: Napper, from: number, step: number, signal?: AbortSignal"),
        "{}",
        declarations.content
    );
    assert_eq!(
        declarations.content.matches("signal?: AbortSignal").count(),
        8,
        "{}",
        declarations.content
    );
    write_tasks(root);
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

/// Build the addon of a prepared fixture and leave it where `load_as` names it.
fn build_addon(binding: &Path, load_as: &str) {
    let built = mise_task::mise_run_without_lock(binding, "build")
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
    std::fs::copy(binding.join(library), binding.join(load_as)).expect("native addon");
}

/// Run the probe, which awaits calls that last a minute unless cancellation works.
fn run_probe(binding: &Path, probe: &str) -> String {
    write(binding, Path::new("probe.cjs"), probe);
    let output = mise_task::mise_run_without_lock(binding, "probe")
        .output()
        .expect("Node runtime");
    assert_success(&output);
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn write_tasks(root: &Path) {
    let tasks = mise_task::fixture_config_with_tools(
        "[tasks.build]\nrun='cargo build --jobs 2'\n[tasks.probe]\nrun='node probe.cjs'\n",
        &["node"],
    );
    write(root, Path::new("crates/sample-core-node/mise.toml"), &tasks);
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn abort_signal_cancels_running_calls_in_node() {
    let directory = tempfile::tempdir().expect("native fixture");
    prepare(directory.path());
    let binding = directory.path().join("crates/sample-core-node");
    build_addon(&binding, "index.node");
    assert_eq!(run_probe(&binding, PROBE), "cancellation: 26 checks passed\n");
}

/// A crate whose only streaming method takes a parameter the binding converts fallibly (#1261).
fn prepare_converted_stream(root: &Path) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), CONVERTED_CORE);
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

[[crates.adapters]]
name = "ticks"
pattern = "streaming"
core_path = "ticks"
owner_type = "Napper"
item_type = "Tick"
error_type = "TickError"
[[crates.adapters.params]]
name = "from"
type = "u64"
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
    let mut files = NapiBackend.generate_bindings(&api, &config).expect("complete bindings");
    files.extend(NapiBackend.generate_type_stubs(&api, &config).expect("type stubs"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    write_tasks(root);
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn a_stream_with_a_converted_parameter_builds_and_cancels_in_node() {
    let directory = tempfile::tempdir().expect("native fixture");
    prepare_converted_stream(directory.path());
    let binding = directory.path().join("crates/sample-core-node");
    build_addon(&binding, "index.node");
    assert_eq!(run_probe(&binding, CONVERTED_PROBE), "converted stream: cancelled\n");
}

fn prepare_converted_bridge(root: &Path) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), BRIDGE_CORE);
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

[[crates.trait_bridges]]
trait_name = "Callback"
type_alias = "CallbackHandle"
bind_via = "options_field"
options_type = "WorkConfig"
options_field = "hook"
context_type = "NodeContext"
result_type = "VisitResult"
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
    let mut files = NapiBackend.generate_bindings(&api, &config).expect("complete bindings");
    files.extend(NapiBackend.generate_type_stubs(&api, &config).expect("type stubs"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    write_tasks(root);
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn a_callback_in_converted_options_is_called_in_node() {
    let directory = tempfile::tempdir().expect("native fixture");
    prepare_converted_bridge(directory.path());
    let binding = directory.path().join("crates/sample-core-node");
    build_addon(&binding, "index.node");
    assert_eq!(run_probe(&binding, BRIDGE_PROBE), "converted bridge: called\n");
}

/// A core whose options are large: the export's future holds each argument by value, both as the binding
/// struct it is passed and as the core struct it converts that into. Four of them fit Node's default
/// stack as an export and overflowed it as a sibling; one struct with more fields crashes rustc. ~keep
fn large_options_core() -> String {
    let fields: String = (0..LARGE_OPTION_FIELDS)
        .map(|index| format!("    pub field{index}: Option<String>,\n"))
        .collect();
    format!(
        "#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]\n#[serde(default)]\n\
         pub struct Options {{\n{fields}}}\n\n\
         pub async fn heavy(first: Options, second: Options, third: Options, fourth: Options) -> u32 {{\n    \
         tokio::time::sleep(std::time::Duration::from_millis(1)).await;\n    \
         let values = [first, second, third, fourth].into_iter().filter_map(|options| options.field0);\n    \
         values.map(|value| value.len() as u32).sum()\n}}\n"
    )
}

/// A crate whose only export has a future too large to be copied around the JavaScript thread (#1402).
fn prepare_large_future(root: &Path) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), &large_options_core());
    write(
        root,
        Path::new("crates/sample-core/Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
         [dependencies]\ntokio={version='1',features=['time']}\n\
         serde={version='1',features=['derive']}\n",
    );
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages=['node']\n[[crates]]\nname='sample-core'\nsources=['crates/sample-core/src/lib.rs']\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolved configuration").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("node".into(), root.join("crates/sample-core-node/src"));
    let source = root.join("crates/sample-core/src/lib.rs");
    let api = alef::extract::extractor::extract(&[&source], "sample_core", "0.1.0", None).expect("public extraction");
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
    write_tasks(root);
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn a_large_future_is_cancellable_on_the_default_node_stack() {
    let directory = tempfile::tempdir().expect("native fixture");
    prepare_large_future(directory.path());
    let binding = directory.path().join("crates/sample-core-node");
    build_addon(&binding, "index.node");
    assert_eq!(run_probe(&binding, LARGE_PROBE), "large future: ok\n");
}

/// The generated service package as Node loads it: `index-wrapper.cjs`, `index.js`, `service.cjs`.
fn prepare_service(root: &Path, core: &str, service_options: &str) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), core);
    write(
        root,
        Path::new("crates/sample-core/Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
         [dependencies]\ntokio={version='1',features=['time']}\n\
         serde={version='1',features=['derive']}\n",
    );
    let configuration = r#"
[workspace]
languages = ["node"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]
version_from = "crates/sample-core/Cargo.toml"

[[crates.services]]
owner_type = "App"
constructor = "new"
[[crates.services.registrations]]
method = "route"
callback_param = "handler"
callback_bound = "Handler"
callback_contract = "Handler"
[[crates.services.entrypoints]]
method = "run"
kind = "run"
[[crates.services.entrypoints]]
method = "drain"
kind = "run"
[[crates.handler_contracts]]
trait_name = "Handler"
dispatch_method = "call"
wire_request_type = "Request"
wire_response_type = "Response"
"#;
    // Extraction reads the sources from here; the manifests name them relative to the workspace. ~keep
    let core = root.join("crates/sample-core").to_string_lossy().replace('\\', "/");
    let configuration = &configuration.replace(
        "constructor = \"new\"\n",
        &format!("constructor = \"new\"\n{service_options}"),
    );
    let absolute = configuration.replace("crates/sample-core/", &format!("{core}/"));
    write(root, Path::new("alef.toml"), &absolute);
    let raw: NewAlefConfig = toml::from_str(&absolute).expect("configuration");
    let mut config = raw.resolve().expect("resolved configuration").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("node".into(), root.join("crates/sample-core-node/src"));
    let api = alef::cli::pipeline::extract(&config, &root.join("alef.toml"), true).expect("service extraction");
    let raw: NewAlefConfig = toml::from_str(configuration).expect("configuration");
    let relative = raw.resolve().expect("resolved configuration").remove(0);
    config.sources = relative.sources;
    config.version_from = relative.version_from;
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
    let mut files = NapiBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(NapiBackend.generate_type_stubs(&api, &config).expect("type stubs"));
    files.extend(NapiBackend.generate_service_api(&api, &config).expect("service API"));
    for file in files {
        write(root, &file.path, &file.content);
    }
    write_tasks(root);
}

/// Build the service package of `core` and return what `probe` prints against it.
fn run_service(core: &str, service_options: &str, probe: &str) -> String {
    let directory = tempfile::tempdir().expect("native fixture");
    prepare_service(directory.path(), core, service_options);
    let binding = directory.path().join("crates/sample-core-node");
    let platform = match std::env::consts::OS {
        "macos" => "darwin",
        "windows" => "win32",
        other => other,
    };
    let architecture = match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    let abi = match platform {
        "linux" => "-gnu",
        "win32" => "-msvc",
        _ => "",
    };
    build_addon(
        &binding,
        &format!("sample-core-node.{platform}-{architecture}{abi}.node"),
    );
    run_probe(&binding, probe)
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn abort_signal_cancels_service_entry_points_in_node() {
    assert_eq!(
        run_service(SERVICE_CORE, "", SERVICE_PROBE),
        "service cancellation: 15 checks passed\n"
    );
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn a_service_with_only_sync_entry_points_builds_and_runs_in_node() {
    // A configured accessor leaves the owner unlocked, so nothing else in the bindings is `async`.
    let options = "host_app_inner_accessor = \"Box::new(sample_core::App::new())\"\n";
    assert_eq!(
        run_service(SYNC_SERVICE_CORE, options, SYNC_SERVICE_PROBE),
        "sync service: ok\n"
    );
}
