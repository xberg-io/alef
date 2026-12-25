//! Generated C# bindings cancel a running call through a `CancellationToken` (#1244).

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::csharp::CsharpBackend;
use alef::core::backend::Backend;
use ffi_cancel::{run, write};

const SHAPES: &str = include_str!("fixtures/ffi_cancel/shapes.rs.txt");
/// Factories, capsule pointers and byte results, which only these hosts give a token.
const WRAPPERS: &str = include_str!("fixtures/ffi_cancel/wrappers.rs.txt");
const PROBE: &str = include_str!("fixtures/ffi_cancel/Probe.cs");

const CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <OutputType>Exe</OutputType>
    <NuGetAudit>false</NuGetAudit>
  </PropertyGroup>
</Project>
"#;

#[test]
#[ignore = "requires Cargo FFI dependencies and the .NET SDK"]
fn cancellation_token_cancels_running_calls_in_csharp() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare(root, &format!("{SHAPES}{WRAPPERS}"));
    let library = ffi_cancel::build_library(root, &api, &config);

    let project = root.join("probe");
    for file in CsharpBackend.generate_bindings(&api, &config).expect("bindings") {
        let name = file.path.file_name().expect("C# file name");
        // The package's build properties are not C# sources and do not apply to this probe.
        if file.path.extension().is_some_and(|extension| extension == "cs") {
            write(&project.join(name), &file.content);
        }
    }
    write(&project.join("Probe.cs"), PROBE);
    write(&project.join("Probe.csproj"), CSPROJ);
    // The probe starts calls that run for a minute unless cancellation works, and gives up sooner.
    let output = run(alef::core::tool_command("dotnet")
        .arg("run")
        .env("SAMPLE_FFI_LIBRARY", &library)
        .current_dir(&project));
    assert_eq!(output.trim_end(), "cancellation: 154 checks passed");
}
