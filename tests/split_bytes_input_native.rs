//! A free function taking a record with split byte transport receives the bytes as pointer and
//! length, not Base64 inside the JSON argument (#1269). The Go and C# programs run against the
//! built FFI library; the core tells which way its input arrived.
#![cfg(unix)]

use alef::backends::csharp::CsharpBackend;
use alef::backends::ffi::FfiBackend;
use alef::backends::go::GoBackend;
use alef::core::config::Language;
use std::process::Command;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;

const CORE: &str = r#"
use serde::{Deserialize, Serialize};

pub type Error = String;

mod base64_bytes {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(value: &Option<bytes::Bytes>, serializer: S) -> Result<S::Ok, S::Error> {
        match value {
            Some(bytes) => serializer.serialize_some(&STANDARD.encode(bytes)),
            None => serializer.serialize_none(),
        }
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<bytes::Bytes>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| STANDARD.decode(text).map(Into::into).map_err(serde::de::Error::custom))
            .transpose()
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Input {
    #[serde(default, with = "base64_bytes")]
    pub bytes: Option<bytes::Bytes>,
    #[serde(default)]
    pub mime_type: Option<String>,
    #[serde(default = "no_uri")]
    pub uri: String,
}

fn no_uri() -> String {
    String::new()
}

/// The URI's default comes from the container, not the field.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Located {
    #[serde(with = "base64_bytes")]
    pub bytes: Option<bytes::Bytes>,
    pub uri: String,
}

impl Default for Located {
    fn default() -> Self {
        Self {
            bytes: None,
            uri: "memory:".to_string(),
        }
    }
}

impl Located {
    pub fn from_json_with_bytes(bytes: bytes::Bytes, metadata_json: String) -> Result<Self, String> {
        let mut located: Self = serde_json::from_str(&metadata_json).map_err(|error| error.to_string())?;
        located.bytes = Some(bytes);
        Ok(located)
    }
}

pub async fn locate(input: Located) -> Result<String, String> {
    Ok(format!("{} {}", input.bytes.map_or(0, |bytes| bytes.len()), input.uri))
}

/// Parameters named like the locals of the split transport.
pub async fn extract_each(
    metadata: Input,
    fields: Input,
    err: Input,
    bytes_pointer: Input,
) -> Result<String, String> {
    let lengths: Vec<String> = [metadata, fields, err, bytes_pointer]
        .into_iter()
        .map(|input| input.bytes.map_or(0, |bytes| bytes.len()).to_string())
        .collect();
    Ok(lengths.join(","))
}

impl Input {
    pub fn from_json_with_bytes(bytes: bytes::Bytes, metadata_json: String) -> Result<Self, String> {
        let fields: serde_json::Value = serde_json::from_str(&metadata_json).map_err(|error| error.to_string())?;
        if fields.get("bytes").is_some() {
            return Err(format!("the metadata still carries the bytes: {metadata_json}"));
        }
        let mut input: Self = serde_json::from_value(fields).map_err(|error| error.to_string())?;
        input.mime_type = input.mime_type.map(|mime| format!("split:{mime}"));
        input.bytes = Some(bytes);
        Ok(input)
    }
}

pub async fn extract(input: Input) -> Result<String, String> {
    let length = input.bytes.map_or_else(|| "none".to_string(), |bytes| bytes.len().to_string());
    Ok(format!("{length} {}", input.mime_type.unwrap_or_default()))
}
"#;

const DEPENDENCIES: &str = "base64 = \"0.22\"\nbytes = { version = \"1\", features = [\"serde\"] }\n\
serde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n";

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi", "go", "csharp"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.scaffold]
repository = "https://example.invalid/sample"
authors = ["Sample <sample@example.invalid>"]
license = "MIT"
description = "Sample"

[crates.ffi]
prefix = "demo"
lib_name = "sample_core_ffi"

[crates.csharp]
namespace = "Sample"
"#;

/// Bytes, empty bytes and absent bytes; only the first two cross as pointer and length.
const EXPECTED: &str = "3 split:text/plain|0 split:text/plain|none text/plain|";

fn require(tool: &str, variable: &str) -> bool {
    let available = alef::core::tool_command(tool)
        .arg(if tool == "go" { "version" } else { "--version" })
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        available || std::env::var_os(variable).is_none(),
        "{variable} is set but {tool} is unavailable"
    );
    available
}

const GO_TEST: &str = r#"package PACKAGE

import "testing"

func TestExtractPassesBytesSplit(t *testing.T) {
	mime := "text/plain"
	got := ""
	for _, input := range []Input{
		{Bytes: []byte{1, 2, 3}, MimeType: &mime},
		{Bytes: []byte{}, MimeType: &mime},
		{MimeType: &mime},
	} {
		result, err := Extract(input)
		if err != nil {
			t.Fatal(err)
		}
		got += result + "|"
		if input.MimeType != &mime {
			t.Fatal("the caller's input was changed")
		}
	}
	if got != "EXPECTED" {
		t.Fatalf("got %q", got)
	}
}

func TestSplitBytesLocalsDoNotShadowParameters(t *testing.T) {
	one := Input{Bytes: []byte{1}}
	two := Input{Bytes: []byte{1, 2}}
	lengths, err := ExtractEach(one, two, one, two)
	if err != nil {
		t.Fatal(err)
	}
	if lengths != "1,2,1,2" {
		t.Fatalf("got %q", lengths)
	}
	located, err := Locate(Located{Bytes: []byte{1, 2, 3}})
	if err != nil {
		t.Fatal(err)
	}
	if located != "3 memory:" {
		t.Fatalf("got %q", located)
	}
}
"#;

const CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <OutputType>Exe</OutputType>
    <Nullable>enable</Nullable>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <NuGetAudit>false</NuGetAudit>
  </PropertyGroup>
  <ItemGroup>
    <None Include="LIBRARY" CopyToOutputDirectory="PreserveNewest" Link="%(Filename)%(Extension)" />
  </ItemGroup>
</Project>
"#;

const CSHARP_PROBE: &str = r#"using System;
using Sample;

var got = "";
foreach (var bytes in new[] { new byte[] { 1, 2, 3 }, Array.Empty<byte>(), null })
{
    got += await SampleCoreConverter.ExtractAsync(new Input { Bytes = bytes, MimeType = "text/plain" }) + "|";
}
if (got != "EXPECTED")
{
    throw new InvalidOperationException(got);
}
Console.WriteLine("split bytes passed");
"#;

#[test]
fn go_and_csharp_pass_input_bytes_without_json() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), CORE, DEPENDENCIES, ALEF_TOML);
    fixture.generate(Language::Ffi, &FfiBackend);
    let go_files = fixture.generate(Language::Go, &GoBackend);
    let csharp_files = fixture.generate(Language::Csharp, &CsharpBackend);
    let library_dir = fixture.build_ffi("ffi-split-bytes-input");

    if require("go", "ALEF_REQUIRE_GO") {
        let binding = go_files
            .iter()
            .find(|path| path.ends_with("binding.go"))
            .expect("Go binding");
        let package_dir = binding.parent().expect("Go package directory");
        let source = std::fs::read_to_string(binding).expect("binding source");
        let package = source
            .lines()
            .find_map(|line| line.strip_prefix("package "))
            .expect("package clause");
        let header = fixture.header_path();
        ffi_fixture::write(
            &package_dir
                .join("include")
                .join(header.file_name().expect("header name")),
            &std::fs::read_to_string(&header).expect("generated header"),
        );
        ffi_fixture::write(
            &package_dir.join("split_bytes_test.go"),
            &GO_TEST.replace("PACKAGE", package).replace("EXPECTED", EXPECTED),
        );
        ffi_fixture::run(
            Command::new("go")
                .args(["test", "-count=1", "-mod=mod", "."])
                .current_dir(package_dir)
                .env("GOWORK", "off")
                .env("CGO_LDFLAGS", format!("-L{0} -Wl,-rpath,{0}", library_dir.display())),
        );
    }

    if require("dotnet", "ALEF_REQUIRE_DOTNET") {
        assert!(!csharp_files.is_empty());
        let project = fixture.root.join("packages/csharp");
        let library = library_dir.join(format!(
            "{}sample_core_ffi{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        ));
        // The scaffolded package projects would compile the same sources a second time.
        for file in &csharp_files {
            if file.extension().is_some_and(|extension| extension == "csproj") {
                std::fs::remove_file(file).expect("remove scaffolded project");
            }
        }
        ffi_fixture::write(
            &project.join("Probe.csproj"),
            &CSPROJ.replace("LIBRARY", &library.display().to_string()),
        );
        ffi_fixture::write(&project.join("Probe.cs"), &CSHARP_PROBE.replace("EXPECTED", EXPECTED));
        let printed = ffi_fixture::run(Command::new("dotnet").arg("run").current_dir(&project));
        assert!(printed.contains("split bytes passed"), "{printed}");
    }
}
