//! Round trip of the generated C# records: a byte field Rust encodes as Base64, and a
//! `#[serde(flatten)]` map of `serde_json::Value`.

use alef::backends::csharp::CsharpBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FieldDef, TypeDef, TypeRef};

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

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn record(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("wire_lib::{name}"),
        fields,
        has_serde: true,
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let data = FieldDef {
        serde_with: Some("super::serde_helpers::base64_bytes".into()),
        ..field("data", TypeRef::Bytes)
    };
    let extensions = FieldDef {
        serde_flatten: true,
        ..field(
            "extensions",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json)),
        )
    };
    ApiSurface {
        crate_name: "wire_lib".into(),
        version: "0.1.0".into(),
        types: vec![
            record("Payload", vec![data, field("raw", TypeRef::Bytes)]),
            record("Problem", vec![field("title", TypeRef::String), extensions]),
        ],
        ..Default::default()
    }
}

#[test]
fn generated_records_round_trip_base64_bytes_and_flattened_maps() {
    let files = CsharpBackend
        .generate_bindings(&api(), &config())
        .expect("generate C# package");
    let source = |name: &str| {
        &files
            .iter()
            .find(|file| file.path.ends_with(name))
            .unwrap_or_else(|| panic!("{name} must be generated"))
            .content
    };
    let payload = source("Payload.cs");
    assert!(
        payload.contains("[JsonConverter(typeof(Base64ByteArrayJsonConverter))]\n"),
        "{payload}"
    );
    assert!(
        payload.contains("[JsonConverter(typeof(ByteArrayJsonConverter))]\n"),
        "an unmarked byte field keeps the integer array:\n{payload}"
    );
    let problem = source("Problem.cs");
    assert!(
        problem.contains("[JsonExtensionData]\n    public Dictionary<string, JsonElement> Extensions"),
        "{problem}"
    );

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
        "generated C# records must round-trip:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("wire shapes passed"),
        "the probe must have run"
    );
}

const CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <OutputType>Exe</OutputType>
    <NuGetAudit>false</NuGetAudit>
  </PropertyGroup>
</Project>
"#;

const PROBE: &str = r#"using System;
using System.Collections.Generic;
using System.Linq;
using System.Text.Json;
using Test;

var options = new JsonSerializerOptions { Converters = { new ByteArrayJsonConverter() } };

var payload = new Payload { Data = new byte[] { 104, 105 }, Raw = new byte[] { 1, 255 } };
var json = JsonSerializer.Serialize(payload, options);
Check(json == "{\"data\":\"aGk=\",\"raw\":[1,255]}", json);
var back = JsonSerializer.Deserialize<Payload>(json, options)!;
Check(back.Data.SequenceEqual(payload.Data) && back.Raw.SequenceEqual(payload.Raw), "bytes");

var wire = "{\"title\":\"t\",\"trace\":\"abc\"}";
var problem = JsonSerializer.Deserialize<Problem>(wire, options)!;
Check(problem.Extensions.Count == 1 && problem.Extensions["trace"].GetString() == "abc", "extensions");
var written = JsonSerializer.Serialize(problem, options);
Check(written == wire, written);

Console.WriteLine("wire shapes passed");

static void Check(bool condition, string detail)
{
    if (!condition)
    {
        throw new InvalidOperationException(detail);
    }
}
"#;
