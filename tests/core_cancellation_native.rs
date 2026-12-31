//! Cancelling a call from the host signals the core's own per-call token (#1389, #1390, #1391).
//!
//! The fixture's native work runs on its own thread: dropping the future cannot stop it, so each
//! probe passes only when the work observes the token. The probes need the host toolchains and are
//! ignored by default; the generation tests above them are not.

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;
#[path = "support/mise_task.rs"]
mod mise_task;
#[path = "support/python_native.rs"]
mod python_native;

use alef::backends::csharp::CsharpBackend;
use alef::backends::ffi::FfiBackend;
use alef::backends::java::JavaBackend;
use alef::backends::napi::NapiBackend;
use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use ffi_cancel::{run, write};
use std::path::Path;

const CORE: &str = include_str!("fixtures/core_cancellation/core.rs.txt");
const CONFIG: &str = r#"
[crates.core_cancellation]
token = "sample_core::CancelSignal"
options = "sample_core::ScanOptions"

[crates.core_cancellation.functions]
scan = "sample_core::scan_with_options"
scan_batch = "sample_core::scan_batch_with_options"
scan_limited = "sample_core::scan_limited_with_options"
"#;
const PASSED: &str = "core cancellation: passed";

const CORE_MANIFEST: &str = "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nserde={version='1',features=['derive']}\nthiserror='2'\ntokio={version='1',features=['time']}\n\
    [lints.rust]\nunexpected_cfgs={level='warn',check-cfg=['cfg(alef)']}\n";

fn prepare(root: &Path, language: &str) -> (ApiSurface, ResolvedCrateConfig) {
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, CORE);
    write(&root.join("crates/sample-core/Cargo.toml"), CORE_MANIFEST);
    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages=['{language}']\n[[crates]]\nname='sample-core'\n\
         sources=['crates/sample-core/src/lib.rs']\n\
         [crates.python]\nmodule_name='sample_core_module'\n{CONFIG}"
    ))
    .expect("configuration");
    let mut config = raw.resolve().expect("resolved configuration").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let mut api =
        alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    // The pipeline drops skipped items before any backend sees them.
    api.functions.retain(|function| !function.binding_excluded);
    (api, config)
}

/// Every configured function of the generated `lib.rs` is called through its macro.
fn assert_calls_go_through_the_token(backend: &dyn Backend, language: &str) {
    let directory = tempfile::tempdir().expect("fixture directory");
    let (api, config) = prepare(directory.path(), language);
    let source = lib_rs(backend, &api, &config);
    for function in ["scan", "scan_batch", "scan_limited"] {
        assert!(
            source.contains(&format!("alef_core_cancel_{function}!(")),
            "{function}: {source}"
        );
    }
}

fn lib_rs(backend: &dyn Backend, api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    backend
        .generate_bindings(api, config)
        .expect("bindings")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("native source")
        .content
}

#[test]
fn python_bindings_call_the_configured_functions_through_the_token() {
    assert_calls_go_through_the_token(&Pyo3Backend, "python");
}

#[test]
fn node_bindings_call_the_configured_functions_through_the_token() {
    assert_calls_go_through_the_token(&NapiBackend, "node");
}

/// Java and C# call the functions through this library.
#[test]
fn ffi_bindings_call_the_configured_functions_through_the_token() {
    assert_calls_go_through_the_token(&FfiBackend, "ffi");
}

/// A real function and its stub under the opposite feature share one exported symbol.
#[test]
fn a_function_with_a_stub_under_another_cfg_is_routed_through_the_token() {
    let directory = tempfile::tempdir().expect("fixture directory");
    for (language, backend) in [
        ("ffi", &FfiBackend as &dyn Backend),
        ("python", &Pyo3Backend),
        ("node", &NapiBackend),
    ] {
        let (mut api, config) = prepare(directory.path(), language);
        let real = api
            .functions
            .iter_mut()
            .find(|function| function.name == "scan")
            .expect("scan");
        real.cfg = Some("feature = \"reader\"".to_string());
        real.rust_path = "sample_core::reader::scan".to_string();
        let mut stub = real.clone();
        stub.cfg = Some("not(feature = \"reader\")".to_string());
        stub.rust_path = "sample_core::scan".to_string();
        stub.params[0].name = "_label".to_string();
        api.functions.insert(0, stub);

        let source = lib_rs(backend, &api, &config);

        assert!(source.contains("alef_core_cancel_scan!("), "{language}: {source}");
        // Defined in every build that can expand it.
        let definition = source.find("macro_rules! alef_core_cancel_scan ").expect("macro");
        let attributes = &source[source[..definition].rfind("\n\n").expect("blank line")..definition];
        assert!(!attributes.contains("cfg("), "{language}: {attributes}");
    }
}

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn cancelling_an_asyncio_task_signals_the_core_token() {
    const BINDING_MANIFEST: &str = "[package]\nname='sample-py'\nversion='0.1.0'\nedition='2024'\n\
        [dependencies]\nsample-core={path='../crates/sample-core'}\n\
        serde={version='1',features=['derive']}\nserde_json='1'\n\
        pyo3={version='0.29',features=['auto-initialize']}\n\
        pyo3-async-runtimes={version='0.29',features=['tokio-runtime']}\n\
        tokio={version='1',features=['full']}\n[workspace]\n";
    const HARNESS: &str = r#"
#[cfg(test)]
mod cancel_tests {
    use super::*;
    #[test]
    fn probe() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "sample_core").unwrap();
            sample_core_module(&module).unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals.set_item("native", module).unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
"#;
    let directory = tempfile::tempdir().expect("fixture directory");
    let root = directory.path();
    let (api, config) = prepare(root, "python");
    let mut source = Pyo3Backend
        .generate_bindings(&api, &config)
        .expect("bindings")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("native source")
        .content;
    source.push_str(HARNESS);
    let binding = root.join("sample-py");
    write(&binding.join("Cargo.toml"), BINDING_MANIFEST);
    write(&binding.join("src/lib.rs"), &source);
    write(
        &binding.join("src/probe.py"),
        include_str!("fixtures/core_cancellation/probe.py.txt"),
    );

    let mut command = std::process::Command::new("cargo");
    python_native::configure_python(&mut command);
    let output = run(command
        .args(["test", "--", "--nocapture"])
        .current_dir(&binding)
        .env("CARGO_TARGET_DIR", root.join("target"))
        .env("RUSTC_WRAPPER", ""));
    assert!(output.contains(PASSED), "{output}");
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn an_abort_signal_signals_the_core_token() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, mut config) = prepare(root, "node");
    config
        .output_paths
        .insert("node".into(), root.join("crates/sample-core-node/src"));
    let binding = root.join("crates/sample-core-node");
    write(&binding.join("build.rs"), "fn main() { napi_build::setup(); }\n");
    for file in alef::scaffold::scaffold(&api, &config, &[Language::Node]).expect("scaffolds") {
        if file.path.starts_with("crates/sample-core-node") || file.path.starts_with(&binding) {
            write(&root.join(&file.path), &file.content);
        }
    }
    for file in NapiBackend.generate_bindings(&api, &config).expect("bindings") {
        write(&root.join(&file.path), &file.content);
    }
    for file in NapiBackend.generate_type_stubs(&api, &config).expect("type stubs") {
        write(&root.join(&file.path), &file.content);
    }
    let tasks = mise_task::fixture_config_with_tools(
        "[tasks.build]\nrun='cargo build --jobs 2'\n[tasks.probe]\nrun='node probe.cjs'\n",
        &["node"],
    );
    write(&binding.join("mise.toml"), &tasks);
    run(mise_task::mise_run_without_lock(&binding, "build")
        .env_remove("CARGO_TARGET_DIR")
        .env("RUSTC_WRAPPER", ""));
    let library = format!(
        "target/debug/{}sample_core_node{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    std::fs::copy(binding.join(library), binding.join("index.node")).expect("native addon");
    write(
        &binding.join("probe.cjs"),
        include_str!("fixtures/core_cancellation/probe.cjs"),
    );
    let output = run(&mut mise_task::mise_run_without_lock(&binding, "probe"));
    assert!(output.contains(PASSED), "{output}");
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn a_native_cancellation_token_signals_the_core_token_in_java() {
    const POM: &str = include_str!("fixtures/ffi_cancel/pom.xml");
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare_with(root, CORE, CONFIG);
    let library = ffi_cancel::build_library(root, &api, &config);
    let project = root.join("probe");
    let mut files = JavaBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(JavaBackend.generate_public_api(&api, &config).expect("facade"));
    for file in files {
        let name = file.path.file_name().expect("Java file name");
        write(&project.join("src/sample").join(name), &file.content);
    }
    write(
        &project.join("src/Probe.java"),
        include_str!("fixtures/core_cancellation/Probe.java"),
    );
    write(&project.join("pom.xml"), POM);
    run(alef::core::tool_command("mvn")
        .args(["--batch-mode", "--quiet", "compile", "dependency:build-classpath"])
        .arg("-Dmdep.outputFile=classpath.txt")
        .current_dir(&project));
    let dependencies = std::fs::read_to_string(project.join("classpath.txt")).expect("classpath");
    let classpath = std::env::join_paths(
        std::iter::once(project.join("target/classes")).chain(std::env::split_paths(dependencies.trim())),
    )
    .expect("classpath entries");
    let output = run(alef::core::tool_command("java")
        .arg("--enable-native-access=ALL-UNNAMED")
        .arg(format!("-Dsample_ffi.library.path={}", library.display()))
        .arg("-cp")
        .arg(classpath)
        .arg("Probe"));
    assert!(output.contains(PASSED), "{output}");
}

#[test]
#[ignore = "requires Cargo FFI dependencies and the .NET SDK"]
fn a_cancellation_token_signals_the_core_token_in_csharp() {
    const CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <OutputType>Exe</OutputType>
    <NuGetAudit>false</NuGetAudit>
  </PropertyGroup>
</Project>
"#;
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare_with(root, CORE, CONFIG);
    let library = ffi_cancel::build_library(root, &api, &config);
    let project = root.join("probe");
    for file in CsharpBackend.generate_bindings(&api, &config).expect("bindings") {
        if file.path.extension().is_some_and(|extension| extension == "cs") {
            write(
                &project.join(file.path.file_name().expect("C# file name")),
                &file.content,
            );
        }
    }
    write(
        &project.join("Probe.cs"),
        include_str!("fixtures/core_cancellation/Probe.cs"),
    );
    write(&project.join("Probe.csproj"), CSPROJ);
    let output = run(alef::core::tool_command("dotnet")
        .arg("run")
        .env("SAMPLE_FFI_LIBRARY", &library)
        .current_dir(&project));
    assert!(output.contains(PASSED), "{output}");
}
