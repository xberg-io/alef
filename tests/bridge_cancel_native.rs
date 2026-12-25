//! An async function with an options-field bridge compiles, runs and can be cancelled (#1244).

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::csharp::CsharpBackend;
use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use alef::core::config::ResolvedCrateConfig;
use alef::core::ir::ApiSurface;
use ffi_cancel::{run, write};
use std::path::{Path, PathBuf};

const BRIDGE: &str = include_str!("fixtures/ffi_cancel/bridge.rs.txt");

const CONFIG: &str = r#"
[[crates.trait_bridges]]
trait_name = "Callback"
type_alias = "CallbackHandle"
bind_via = "options_field"
options_type = "WorkConfig"
options_field = "hook"
context_type = "NodeContext"
result_type = "VisitResult"
"#;

const JAVA_PROBE: &str = include_str!("fixtures/ffi_cancel/BridgeProbe.java");
const CSHARP_PROBE: &str = include_str!("fixtures/ffi_cancel/BridgeProbe.cs");

const CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <OutputType>Exe</OutputType>
    <NuGetAudit>false</NuGetAudit>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
  </PropertyGroup>
</Project>
"#;

/// Build the cdylib over the bridge fixture and return what a host needs to load it.
fn bridge_library(root: &Path) -> (ApiSurface, ResolvedCrateConfig, PathBuf) {
    let (api, mut config) = ffi_cancel::prepare_with(root, BRIDGE, CONFIG);
    config.ffi.as_mut().expect("FFI configuration").visitor_callbacks = true;
    let library = ffi_cancel::build_library(root, &api, &config);
    (api, config, library)
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn java_cancels_an_async_call_with_an_options_field_bridge() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config, library) = bridge_library(root);

    let project = root.join("probe");
    let mut files = JavaBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(JavaBackend.generate_public_api(&api, &config).expect("facade"));
    for file in files {
        let name = file.path.file_name().expect("Java file name");
        write(&project.join("src/sample").join(name), &file.content);
    }
    write(&project.join("src/Probe.java"), JAVA_PROBE);
    write(&project.join("pom.xml"), include_str!("fixtures/ffi_cancel/pom.xml"));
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
    assert_eq!(output.trim_end(), "bridge cancellation: 10 checks passed");
}

#[test]
#[ignore = "requires Cargo FFI dependencies and the .NET SDK"]
fn csharp_cancels_an_async_call_with_an_options_field_bridge() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config, library) = bridge_library(root);

    let project = root.join("probe");
    let mut files = CsharpBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(CsharpBackend.generate_public_api(&api, &config).expect("facade"));
    for file in files {
        let name = file.path.file_name().expect("C# file name");
        if Path::new(name).extension().is_some_and(|extension| extension == "cs") {
            write(&project.join(name), &file.content);
        }
    }
    write(&project.join("Probe.cs"), CSHARP_PROBE);
    write(&project.join("Probe.csproj"), CSPROJ);
    let output = run(alef::core::tool_command("dotnet")
        .arg("run")
        .env("SAMPLE_FFI_LIBRARY", &library)
        .current_dir(&project));
    assert_eq!(output.trim_end(), "bridge cancellation: 10 checks passed");
}
