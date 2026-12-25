//! The generated C# error dispatch, compiled and run: each native code reaches its exception class.

use alef::backends::csharp::CsharpBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::process::Command;

fn config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["csharp", "ffi"]
[[crates]]
name = "fixture"
sources = ["src/lib.rs"]
[crates.csharp]
namespace = "Fixture"
[crates.ffi]
prefix = "fixture"
"#,
    )
    .unwrap();
    config.resolve().unwrap().remove(0)
}

fn surface() -> ApiSurface {
    serde_json::from_value(serde_json::json!({
        "crate_name": "fixture", "version": "0.1.0", "types": [], "functions": [], "enums": [],
        "errors": [
            {"name": "RequestError", "rust_path": "fixture::RequestError", "doc": "", "variants": [
                {"name": "TooManyRedirects", "error_code": 100, "doc": "", "message_template": "loop", "is_unit": true}]},
            {"name": "PolicyError", "exception_base": "RequestError", "rust_path": "fixture::PolicyError",
             "doc": "", "variants": [
                {"name": "TooManyRedirects", "error_code": 101, "doc": "", "message_template": "loop", "is_unit": true}]}
        ]
    }))
    .unwrap()
}

const PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <Nullable>enable</Nullable>
  </PropertyGroup>
</Project>
"#;

/// Stands in for the P/Invoke class: the dispatch reads the last error through these two calls.
const PROBE: &str = r#"
using System;
using System.Runtime.InteropServices;
using Fixture;

namespace Fixture
{
    internal static class NativeMethods
    {
        internal static int Code;
        internal static int LastErrorCode() => Code;
        internal static IntPtr LastErrorContext() => Marshal.StringToCoTaskMemUTF8("native context");
    }
}

internal static class Probe
{
    private static void Main()
    {
        foreach (var code in new[] { 1, 2, 5, 6, 7, 100, 101, 987 })
        {
            NativeMethods.Code = code;
            var error = FixtureException.FromLastError("fallback");
            var native = error is FixtureException typed ? typed.Code.ToString() : "-";
            Console.WriteLine($"{code} {error.GetType().Name} {native} {error.Message}");
        }
    }
}
"#;

#[test]
fn generated_dispatch_maps_every_native_code_to_its_exception_class() {
    let directory = tempfile::tempdir().unwrap();
    let mut exceptions = 0;
    for file in CsharpBackend.generate_bindings(&surface(), &config()).unwrap() {
        let name = file.path.file_name().unwrap().to_string_lossy().into_owned();
        if name.ends_with("Exception.cs") || (name.starts_with('I') && name.ends_with("Error.cs")) {
            std::fs::write(directory.path().join(name), file.content).unwrap();
            exceptions += 1;
        }
    }
    assert!(exceptions > 0, "no exception classes were generated");
    std::fs::write(directory.path().join("Probe.csproj"), PROJECT).unwrap();
    std::fs::write(directory.path().join("Probe.cs"), PROBE).unwrap();

    let output = Command::new("dotnet")
        .args(["run"])
        .current_dir(directory.path())
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success(),
        "{printed}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        printed
            .lines()
            .filter(|line| !line.contains("warning"))
            .collect::<Vec<_>>(),
        [
            "1 FixtureException 1 native context",
            "2 PolicyErrorException 2 native context",
            "5 OperationCanceledException - native context",
            "6 NativeArgumentException 6 native context",
            "7 NativeJsonException 7 native context",
            "100 TooManyRedirectsException 100 native context",
            "101 TooManyRedirectsException 101 native context",
            "987 FixtureException 987 native context",
        ]
    );
}
