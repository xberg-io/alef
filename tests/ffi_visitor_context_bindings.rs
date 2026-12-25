//! Visitor callbacks over the C ABI: a context with string fields reaches Go, Java, C# and Zig
//! visitors, and a configuration that cannot produce a visitor is rejected at generation time.
#![cfg(unix)]

use alef::backends::csharp::CsharpBackend;
use alef::backends::ffi::FfiBackend;
use alef::backends::go::GoBackend;
use alef::backends::java::JavaBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use alef::core::config::Language;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

#[path = "support/ffi_fixture.rs"]
mod ffi_fixture;
use ffi_fixture::{Fixture, run, write};

const CORE: &str = r#"
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub type Error = String;

/// A tuple newtype that only offers `AsRef<str>`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Label(pub String);

impl AsRef<str> for Label {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

/// A tuple newtype that only offers `Deref`.
#[derive(Clone, Serialize, Deserialize)]
pub struct Name(pub String);

impl std::ops::Deref for Name {
    type Target = String;

    fn deref(&self) -> &String {
        &self.0
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct NodeInfo {
    pub tag: String,
    pub parent: Option<String>,
    pub label: Label,
    pub alias: Option<Label>,
    pub name: Name,
    pub title: Option<Name>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub enum Outcome {
    #[default]
    Continue,
    Skip,
}

pub trait Walker: Send {
    fn visit_node(&mut self, context: &NodeInfo) -> Outcome {
        let _ = context;
        Outcome::Continue
    }
}

pub type WalkerHandle = Arc<Mutex<dyn Walker + Send>>;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct RunOptions {
    pub retries: u32,
    #[serde(skip)]
    pub walker: Option<WalkerHandle>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Report {
    pub outcome: String,
}

pub fn run(options: Option<RunOptions>) -> Result<Report, String> {
    let Some(walker) = options.and_then(|options| options.walker) else {
        return Ok(Report { outcome: "no walker".to_string() });
    };
    let node = NodeInfo {
        tag: "div".to_string(),
        parent: Some("body".to_string()),
        label: Label("label".to_string()),
        alias: Some(Label("alias".to_string())),
        name: Name("name".to_string()),
        title: None,
    };
    let outcome = walker.lock().map_err(|error| error.to_string())?.visit_node(&node);
    let outcome = match outcome {
        Outcome::Continue => "continue".to_string(),
        Outcome::Skip => "skip".to_string(),
    };
    Ok(Report { outcome })
}

/// The same walk for an options function that does not return a struct.
pub fn describe(options: Option<RunOptions>) -> Result<String, String> {
    run(options).map(|report| report.outcome)
}
"#;

const DEPENDENCIES: &str = "serde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n";

const ALEF_TOML: &str = r#"
[workspace]
languages = ["ffi", "go", "java", "csharp", "zig"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.scaffold]
repository = "https://example.invalid/sample"
authors = ["Sample <sample@example.invalid>"]
license = "MIT"
description = "Sample"

[crates.ffi]
prefix = "demo_kit"
lib_name = "sample_core_ffi"
visitor_callbacks = true

[crates.java]
package = "com.example"

[crates.csharp]
namespace = "Sample"

[[crates.trait_bridges]]
trait_name = "Walker"
type_alias = "WalkerHandle"
param_name = "walker"
bind_via = "options_field"
options_type = "RunOptions"
options_field = "walker"
context_type = "NodeInfo"
result_type = "Outcome"
"#;

fn generation_error(core: &str) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = Fixture::new(directory.path(), core, DEPENDENCIES, ALEF_TOML);
    match FfiBackend.generate_bindings(&fixture.api, &fixture.config) {
        Ok(_) => panic!("generation must fail"),
        Err(error) => format!("{error:#}"),
    }
}

fn replaced(from: &str, to: &str) -> String {
    let core = CORE.replace(from, to);
    assert_ne!(core, CORE, "the fixture no longer contains {from}");
    core
}

#[test]
fn should_reject_a_result_enum_with_several_unit_variants_and_no_default() {
    let core = replaced(
        "#[derive(Clone, Default, Serialize, Deserialize)]\npub enum Outcome {\n    #[default]\n",
        "#[derive(Clone, Serialize, Deserialize)]\npub enum Outcome {\n",
    );
    assert_eq!(
        generation_error(&core),
        "trait bridge `Walker` result_type `Outcome` must have exactly one #[default] unit variant, \
         or exactly one unit variant, to derive the default callback result"
    );
}

#[test]
fn should_reject_a_context_type_with_no_field_that_can_cross_the_c_abi() {
    let start = CORE.find("pub struct NodeInfo {").expect("context struct");
    let end = start + CORE[start..].find("\n}").expect("end of struct");
    let node_start = CORE.find("    let node = NodeInfo {").expect("context value");
    let node_end = node_start + CORE[node_start..].find("\n    };").expect("end of value");
    let core = format!(
        "{}pub struct NodeInfo {{\n    pub weights: Vec<f64>,{}{}    let node = NodeInfo {{\n        weights: Vec::new(),{}",
        &CORE[..start],
        &CORE[end..node_start],
        "",
        &CORE[node_end..]
    );
    assert_eq!(
        generation_error(&core),
        "trait bridge `Walker` context_type `NodeInfo` has no field that can cross the C ABI; visitor callbacks \
         need at least one String, Option<String>, bool, integer or fieldless enum field"
    );
}

#[test]
fn should_reject_a_visitor_trait_with_no_callback_over_the_context() {
    let core = replaced(
        "fn visit_node(&mut self, context: &NodeInfo) -> Outcome {\n        let _ = context;",
        "fn visit_node(&mut self, context: &NodeInfo) -> u32 {\n        let _ = context;",
    );
    let error = generation_error(&core);
    assert!(
        error.starts_with(
            "[crates.ffi] visitor_callbacks = true, but no visitor can be generated for trait bridge `Walker`"
        ),
        "{error}"
    );
}

#[test]
fn should_reject_a_visitor_function_whose_return_the_host_wrappers_cannot_decode() {
    let core = replaced(
        "pub fn describe(options: Option<RunOptions>) -> Result<String, String> {\n    run(options).map(|report| report.outcome)",
        "pub fn describe(options: Option<RunOptions>) -> Result<u32, String> {\n    run(options).map(|_| 1)",
    );
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = Fixture::new(directory.path(), &core, DEPENDENCIES, ALEF_TOML);
    for (language, backend) in [
        ("go", &GoBackend as &dyn Backend),
        ("java", &JavaBackend),
        ("csharp", &CsharpBackend),
    ] {
        let Err(error) = backend.generate_bindings(&fixture.api, &fixture.config) else {
            panic!("{language} generation must fail");
        };
        assert_eq!(
            format!("{error:#}"),
            format!(
                "function `describe` takes `RunOptions`, which carries the `Walker` visitor, but the {language} \
                 binding can only run a visitor for a function returning a struct or String; exclude the function \
                 for {language} or change its return type"
            )
        );
    }
}

/// What every host visitor must receive for the node `run` visits, and what `run` makes of `Skip`.
const SEEN: &str = "seen=div|body|label|alias|name|- outcome=skip described=skip";

fn library_file_name() -> String {
    format!(
        "{}sample_core_ffi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    )
}

struct NativeLibrary {
    library: Vec<u8>,
    header: String,
}

fn native_library() -> &'static NativeLibrary {
    static LIBRARY: OnceLock<NativeLibrary> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let directory = tempfile::tempdir().expect("tempdir");
        let fixture = Fixture::new(directory.path(), CORE, DEPENDENCIES, ALEF_TOML);
        fixture.generate(Language::Ffi, &FfiBackend);
        let library_dir = fixture.build_ffi("ffi-visitor-context-probe");
        NativeLibrary {
            library: std::fs::read(library_dir.join(library_file_name())).expect("built library"),
            header: std::fs::read_to_string(fixture.header_path()).expect("generated header"),
        }
    })
}

/// Generate `language` under `root` and put the built library in `root/native`.
fn host(root: &Path, language: Language, backend: &dyn Backend) -> (Vec<PathBuf>, PathBuf) {
    let files = Fixture::new(root, CORE, DEPENDENCIES, ALEF_TOML).generate(language, backend);
    let library = root.join("native").join(library_file_name());
    std::fs::create_dir_all(root.join("native")).expect("library directory");
    std::fs::write(&library, &native_library().library).expect("library copy");
    (files, library)
}

fn directory_of(files: &[PathBuf], name: &str) -> PathBuf {
    let found = files
        .iter()
        .find(|path| path.ends_with(name))
        .unwrap_or_else(|| panic!("no {name} in {files:?}"));
    found.parent().expect("parent directory").to_path_buf()
}

const GO_PROBE: &str = r#"package PACKAGE

import (
	"fmt"
	"testing"
)

type recorder struct {
	BaseVisitor
	seen *string
}

func orDash(value *string) string {
	if value == nil {
		return "-"
	}
	return *value
}

func (r recorder) VisitNode(node NodeInfo) Outcome {
	*r.seen = fmt.Sprintf("%s|%s|%s|%s|%s|%s", node.Tag, orDash(node.Parent), node.Label,
		orDash(node.Alias), node.Name, orDash(node.Title))
	return OutcomeSkip()
}

func TestProbe(t *testing.T) {
	seen := ""
	report, err := Run(&RunOptions{Walker: recorder{seen: &seen}})
	if err != nil {
		t.Fatal(err)
	}
	described, err := Describe(&RunOptions{Walker: recorder{seen: &seen}})
	if err != nil {
		t.Fatal(err)
	}
	fmt.Printf("seen=%s outcome=%s described=%s\n", seen, report.Outcome, described)
}
"#;

#[test]
fn should_pass_string_context_fields_to_a_go_visitor() {
    let directory = tempfile::tempdir().expect("tempdir");
    let (files, library) = host(directory.path(), Language::Go, &GoBackend);
    let package_dir = directory_of(&files, "visitor.go");
    let source = std::fs::read_to_string(package_dir.join("visitor.go")).expect("visitor.go");
    let package = source
        .lines()
        .find_map(|line| line.strip_prefix("package "))
        .expect("package clause");
    write(&package_dir.join("include/demo_kit.h"), &native_library().header);
    write(
        &package_dir.join("probe_test.go"),
        &GO_PROBE.replace("PACKAGE", package),
    );
    let library_dir = library.parent().expect("library directory");
    let printed = run(Command::new("go")
        .args(["test", "-count=1", "-v", "-mod=mod", "."])
        .current_dir(&package_dir)
        .env("GOWORK", "off")
        .env("CGO_LDFLAGS", format!("-L{}", library_dir.display()))
        .env("DYLD_LIBRARY_PATH", library_dir)
        .env("LD_LIBRARY_PATH", library_dir));
    assert!(printed.contains(SEEN), "{printed}");
    assert!(printed.contains("--- PASS: TestProbe"), "{printed}");
}

const JAVA_PROBE: &str = r#"package com.example;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.Objects;
import org.junit.jupiter.api.Test;

class ProbeTest {
    @Test
    void visitorReceivesTheContext() throws Exception {
        var seen = new StringBuilder();
        var walker = new Walker() {
            @Override
            public Outcome visitNode(final NodeInfo node) {
                seen.append(String.join("|", node.tag(), Objects.toString(node.parent(), "-"), node.label(),
                    Objects.toString(node.alias(), "-"), node.name(), Objects.toString(node.title(), "-")));
                return Outcome.skip();
            }
        };
        var report = SampleCoreRs.run(RunOptions.builder().withWalker(walker).build());
        var outcome = report.outcome();
        var first = seen.toString();
        var described = SampleCoreRs.describe(RunOptions.builder().withWalker(walker).build());
        assertEquals("EXPECTED", "seen=" + first + " outcome=" + outcome + " described=" + described);
    }
}
"#;

#[test]
fn should_pass_string_context_fields_to_a_java_visitor() {
    let directory = tempfile::tempdir().expect("tempdir");
    let (files, library) = host(directory.path(), Language::Java, &JavaBackend);
    let package_dir = directory_of(&files, "VisitorBridge.java");
    let project = directory.path().join("probe");
    for file in std::fs::read_dir(&package_dir).expect("Java package") {
        let file = file.expect("directory entry").path();
        let content = std::fs::read_to_string(&file).expect("Java source");
        write(
            &project
                .join("src/main/java/com/example")
                .join(file.file_name().expect("file name")),
            &content,
        );
    }
    write(
        &project.join("src/test/java/com/example/ProbeTest.java"),
        &JAVA_PROBE.replace("EXPECTED", SEEN),
    );
    write(
        &project.join("pom.xml"),
        include_str!("fixtures/java_visitor_probe_pom.xml"),
    );
    run(alef::core::tool_command("mvn")
        .args(["-q", "test"])
        .arg(format!("-Dprobe.library={}", library.display()))
        .current_dir(&project));
    let report = std::fs::read_to_string(project.join("target/surefire-reports/TEST-com.example.ProbeTest.xml"))
        .expect("Surefire XML report");
    assert!(report.contains("tests=\"1\""), "{report}");
}

const CSHARP_PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <AllowUnsafeBlocks>true</AllowUnsafeBlocks>
    <EnableDefaultCompileItems>false</EnableDefaultCompileItems>
  </PropertyGroup>
  <ItemGroup>
    <Compile Include="Probe.cs" />
    <Compile Include="SOURCES/**/*.cs" />
    <None Include="LIBRARY" CopyToOutputDirectory="PreserveNewest" Link="%(Filename)%(Extension)" />
  </ItemGroup>
</Project>
"#;

const CSHARP_PROBE: &str = r#"
var walker = new Recorder();
var report = Sample.SampleCoreConverter.Run(new Sample.RunOptions { Walker = walker });
var described = Sample.SampleCoreConverter.Describe(new Sample.RunOptions { Walker = walker });
System.Console.WriteLine($"seen={walker.Seen} outcome={report.Outcome} described={described}");

sealed class Recorder : Sample.IWalker
{
    public string Seen = "";

    public Sample.Outcome VisitNode(Sample.NodeInfo node)
    {
        Seen = string.Join("|", node.Tag, node.Parent ?? "-", node.Label, node.Alias ?? "-", node.Name, node.Title ?? "-");
        return new Sample.Outcome.Skip();
    }
}
"#;

#[test]
fn should_pass_string_context_fields_to_a_csharp_visitor() {
    let directory = tempfile::tempdir().expect("tempdir");
    let (files, library) = host(directory.path(), Language::Csharp, &CsharpBackend);
    let sources = directory_of(&files, "TraitBridges.cs");
    let project = directory.path().join("probe/Probe.csproj");
    write(
        &project,
        &CSHARP_PROJECT
            .replace("SOURCES", &sources.display().to_string())
            .replace("LIBRARY", &library.display().to_string()),
    );
    write(&directory.path().join("probe/Probe.cs"), CSHARP_PROBE);
    let printed = run(Command::new("dotnet")
        .args(["run", "--project"])
        .arg(&project)
        .current_dir(directory.path().join("probe")));
    assert_eq!(printed.lines().last(), Some(SEEN), "{printed}");
}

const ZIG_PROBE: &str = r#"const std = @import("std");
const bindings = @import("bindings");
const c = bindings.c;

var seen: [256]u8 = undefined;
var seen_len: usize = 0;

fn text(value: [*c]const u8) []const u8 {
    return if (value == null) "-" else std.mem.span(value);
}

fn visit(ctx: [*c]const c.DemoKitContext, _: ?*anyopaque, _: [*c][*c]u8, _: [*c]usize) callconv(.c) i32 {
    const node = ctx.*;
    const written = std.fmt.bufPrint(&seen, "{s}|{s}|{s}|{s}|{s}|{s}", .{
        text(node.tag), text(node.parent), text(node.label),
        text(node.alias), text(node.name), text(node.title),
    }) catch return 0;
    seen_len = written.len;
    return 1;
}

test "a visitor receives the context" {
    std.testing.refAllDecls(bindings);
    var callbacks = std.mem.zeroes(c.DemoKitVisitorCallbacks);
    callbacks.visit_node = visit;
    const options = c.demo_kit_run_options_from_json("{\"retries\":0}");
    try std.testing.expect(options != 0);
    defer c.demo_kit_run_options_free(options);
    c.demo_kit_options_set_walker(options, bindings.walker_handle_from_callbacks(callbacks));
    const report = c.demo_kit_run(options);
    try std.testing.expect(report != 0);
    defer c.demo_kit_report_free(report);
    const json = c.demo_kit_report_to_json(report);
    defer c.demo_kit_free_string(json);
    try std.testing.expectEqualStrings("div|body|label|alias|name|-", seen[0..seen_len]);
    try std.testing.expectEqualStrings("{\"outcome\":\"skip\"}", std.mem.span(json));
}
"#;

const ZIG_BUILD: &str = r#"const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const translate_c = b.addTranslateC(.{
        .root_source_file = b.path("demo_kit.h"),
        .target = target,
        .optimize = optimize,
    });
    const bindings = b.createModule(.{
        .root_source_file = .{ .cwd_relative = "BINDINGS" },
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    bindings.addImport("c", translate_c.createModule());
    const probe = b.createModule(.{
        .root_source_file = b.path("probe.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    probe.addImport("bindings", bindings);
    probe.addLibraryPath(b.path("../native"));
    probe.linkSystemLibrary("sample_core_ffi", .{});
    probe.addRPath(b.path("../native"));
    const tests = b.addTest(.{ .root_module = probe });
    b.step("test", "Run the probe").dependOn(&b.addRunArtifact(tests).step);
}
"#;

#[test]
fn should_pass_string_context_fields_to_a_zig_visitor() {
    let directory = tempfile::tempdir().expect("tempdir");
    let (files, _) = host(directory.path(), Language::Zig, &ZigBackend);
    let bindings = files
        .iter()
        .find(|path| path.ends_with("sample_core.zig"))
        .expect("Zig bindings");
    let probe = directory.path().join("probe");
    write(&probe.join("demo_kit.h"), &native_library().header);
    write(&probe.join("probe.zig"), ZIG_PROBE);
    write(
        &probe.join("build.zig"),
        &ZIG_BUILD.replace("BINDINGS", &bindings.display().to_string()),
    );
    run(Command::new("zig")
        .args(["build", "test", "--summary", "all"])
        .current_dir(probe));
}
