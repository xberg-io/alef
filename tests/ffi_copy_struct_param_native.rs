//! A `Copy` struct parameter crosses the C ABI as an `AlefHandle`, not as the `int32_t` of a
//! fieldless enum (#1490). The C, C# and Go programs run against the built FFI library.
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

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Point {
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Axis {
    Horizontal,
    Vertical,
}

pub fn coordinate(point: Point, axis: Axis) -> u32 {
    match axis {
        Axis::Horizontal => point.x,
        Axis::Vertical => point.y,
    }
}

pub fn total(point: Option<Point>) -> u32 {
    point.map_or(7, |point| point.x + point.y)
}
"#;

const DEPENDENCIES: &str = "serde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n";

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

const C_PROBE: &str = r#"
#include <stdio.h>
#include "demo.h"

int main(void) {
    uint64_t point = demo_point_from_json("{\"x\": 3, \"y\": 4}");
    if (point == 0) return 1;
    printf("%u %u %u\n", demo_coordinate(point, 1), demo_total(point), demo_total(0));
    demo_point_free(point);
    return 0;
}
"#;

const GO_TEST: &str = r#"package PACKAGE

import (
	"reflect"
	"testing"
)

func TestCopyStructParameter(t *testing.T) {
	point := Point{X: 3, Y: 4}
	got, err := Coordinate(point, AxisVertical)
	if err != nil {
		t.Fatal(err)
	}
	if value := reflect.Indirect(reflect.ValueOf(got)).Uint(); value != 4 {
		t.Fatalf("got %d", value)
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

var point = new Point { X = 3, Y = 4 };
var got = $"{SampleCoreConverter.Coordinate(point, Axis.Vertical)} {SampleCoreConverter.Total(point)} {SampleCoreConverter.Total(null)}";
if (got != "4 7 7")
{
    throw new InvalidOperationException(got);
}
Console.WriteLine("copy struct passed");
"#;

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

#[test]
fn c_csharp_and_go_pass_a_copy_struct_as_a_handle() {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = ffi_fixture::Fixture::new(directory.path(), CORE, DEPENDENCIES, ALEF_TOML);
    fixture.generate(Language::Ffi, &FfiBackend);
    let go_files = fixture.generate(Language::Go, &GoBackend);
    let csharp_files = fixture.generate(Language::Csharp, &CsharpBackend);
    let library_dir = fixture.build_ffi("ffi-copy-struct-param");

    let printed = ffi_fixture::run_c_consumer(&fixture, &library_dir, "sample_core_ffi", C_PROBE);
    assert_eq!(printed, "4 7 7\n");

    if require("dotnet", "ALEF_REQUIRE_DOTNET") {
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
        ffi_fixture::write(&project.join("Probe.cs"), CSHARP_PROBE);
        let printed = ffi_fixture::run(Command::new("dotnet").arg("run").current_dir(&project));
        assert!(printed.contains("copy struct passed"), "{printed}");
    }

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
            &package_dir.join("copy_struct_test.go"),
            &GO_TEST.replace("PACKAGE", package),
        );
        ffi_fixture::run(
            Command::new("go")
                .args(["test", "-count=1", "-mod=mod", "."])
                .current_dir(package_dir)
                .env("GOWORK", "off")
                .env("CGO_LDFLAGS", format!("-L{0} -Wl,-rpath,{0}", library_dir.display())),
        );
    }
}
