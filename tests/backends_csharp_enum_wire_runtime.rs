//! The generated C# library builds with warnings as errors, and the options its wrappers marshal
//! with read and write the JSON serde writes.

mod jvm_wire_support;

use alef::backends::csharp::CsharpBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use jvm_wire_support::api;

fn config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["csharp", "ffi"]

[[crates]]
name = "wire_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.csharp]
namespace = "Test"
"#,
    )
    .expect("valid C# config");
    config.resolve().expect("resolved C# config").remove(0)
}

#[test]
fn generated_enums_and_renamed_fields_round_trip_the_serde_wire_shape() {
    let dotnet = || alef::core::tool_command("dotnet");
    if !dotnet()
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        assert!(
            std::env::var_os("ALEF_REQUIRE_DOTNET").is_none(),
            "ALEF_REQUIRE_DOTNET is set but dotnet is unavailable"
        );
        return;
    }
    let files = CsharpBackend
        .generate_bindings(&api(), &config())
        .expect("generate C# package");
    let directory = tempfile::tempdir().expect("temporary .NET project");
    for file in &files {
        let path = directory.path().join(&file.path);
        std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture directory");
        std::fs::write(path, &file.content).expect("write generated file");
    }
    let project = directory.path().join("packages/csharp");
    std::fs::create_dir_all(&project).expect("create project directory");
    std::fs::write(project.join("Probe.csproj"), CSPROJ).expect("write project");
    std::fs::write(project.join("Probe.cs"), PROBE).expect("write probe");

    let output = dotnet().arg("run").current_dir(&project).output().expect("run dotnet");
    assert!(
        output.status.success(),
        "generated C# must build and round-trip:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("enum wire shapes passed"),
        "the probe must have run"
    );
}

const CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <OutputType>Exe</OutputType>
    <Nullable>enable</Nullable>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <TreatWarningsAsErrors>true</TreatWarningsAsErrors>
    <AnalysisLevel>latest</AnalysisLevel>
    <NuGetAudit>false</NuGetAudit>
  </PropertyGroup>
</Project>
"#;

const PROBE: &str = r#"using System;
using System.Collections.Generic;
using System.Linq;
using System.Reflection;
using System.Text.Json;
using Test;

var wrapper = typeof(Holder).Assembly.GetTypes()
    .Single(type => type.GetMethod("EchoKebab") is not null && type.IsAbstract && type.IsSealed);

// The wrappers read with `JsonOptions` and write with `JsonSerializationOptions`.
JsonSerializerOptions Options(string name) => (JsonSerializerOptions)wrapper
    .GetField(name, BindingFlags.NonPublic | BindingFlags.Static)!
    .GetValue(null)!;
var read = Options("JsonOptions");
var write = Options("JsonSerializationOptions");

RoundTrip<Measure>("{\"number\":7}");
RoundTrip<Measure>("{\"text\":\"seven\"}");
RoundTrip<Shape>("\"empty\"");
RoundTrip<Shape>("{\"camel\":{\"maxDepth\":3}}");
RoundTrip<Shape>("{\"wrapped\":{\"maxDepth\":4}}");
RoundTrip<Shape>("{\"sized\":{\"max_depth\":5}}");
RoundTrip<Tagged>("{\"kind\":\"dash\"}");
RoundTrip<Kebab>("\"dark-blue\"");
RoundTrip<Dictionary<Kebab, int>>("{\"pale-red\":1}");
RoundTrip<Camel>("{\"maxDepth\":7}");
RoundTrip<Holder>("{\"measure\":{\"number\":7},\"tagged\":{\"kind\":\"dot\"},\"kebab\":\"pale-red\"}");

void RoundTrip<T>(string wire)
{
    var value = JsonSerializer.Deserialize<T>(wire, read)!;
    var written = JsonSerializer.Serialize(value, write);
    if (written != wire)
    {
        throw new InvalidOperationException($"{typeof(T).Name}: {wire} was written as {written}");
    }
}

Console.WriteLine("enum wire shapes passed");
"#;
