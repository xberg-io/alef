//! `[crates.ffi] abi_version`: the Go, Java, C# and Zig bindings refuse a native library built for
//! another C ABI, and nothing about it is emitted when the setting is absent.
//!
//! One library is built with ABI version 7. Each language then loads it through bindings generated
//! for version 7 (accepted) and version 8 (refused).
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
use ffi_fixture::{Fixture, output, run, write};

const CORE: &str = r#"
pub fn double(value: u32) -> u32 {
    value * 2
}
"#;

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

[crates.java]
package = "com.example"

[crates.csharp]
namespace = "Sample"
"#;

const BUILT_FOR: u32 = 7;
const OTHER: u32 = 8;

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

/// The library and header of the FFI crate built for ABI version [`BUILT_FOR`].
fn native_library() -> &'static NativeLibrary {
    static LIBRARY: OnceLock<NativeLibrary> = OnceLock::new();
    LIBRARY.get_or_init(|| {
        let directory = tempfile::tempdir().expect("tempdir");
        let fixture = fixture(directory.path(), Some(BUILT_FOR));
        fixture.generate(Language::Ffi, &FfiBackend);
        let library_dir = fixture.build_ffi("ffi-abi-version-probe");
        NativeLibrary {
            library: std::fs::read(library_dir.join(library_file_name())).expect("built library"),
            header: std::fs::read_to_string(fixture.header_path()).expect("generated header"),
        }
    })
}

fn fixture(root: &Path, abi_version: Option<u32>) -> Fixture {
    let mut fixture = Fixture::new(root, CORE, "", ALEF_TOML);
    fixture.config.ffi.as_mut().expect("[crates.ffi]").abi_version = abi_version;
    fixture
}

/// Write the built library into `directory` and return its path.
fn install_library(directory: &Path) -> PathBuf {
    std::fs::create_dir_all(directory).expect("library directory");
    let path = directory.join(library_file_name());
    std::fs::write(&path, &native_library().library).expect("library copy");
    // A program linked against the library on Linux looks for it under its SONAME. ~keep
    if cfg!(target_os = "linux") {
        let soname = alef::codegen::c_consumer::versioned_so_name("libsample_core_ffi", BUILT_FOR);
        std::fs::write(directory.join(soname), &native_library().library).expect("library copy under its SONAME");
    }
    path
}

fn only_file(files: &[PathBuf], name: &str) -> PathBuf {
    let found: Vec<_> = files.iter().filter(|path| path.ends_with(name)).collect();
    assert_eq!(found.len(), 1, "expected one {name} in {files:?}");
    found[0].clone()
}

fn failure_text(command: &mut Command) -> String {
    let output = output(command);
    assert!(!output.status.success(), "{command:?} unexpectedly succeeded");
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// Every file of every backend, concatenated per language.
fn emitted(abi_version: Option<u32>) -> Vec<(&'static str, String)> {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixture = fixture(directory.path(), abi_version);
    let backends: [(&str, &dyn Backend); 5] = [
        ("ffi", &FfiBackend),
        ("go", &GoBackend),
        ("java", &JavaBackend),
        ("csharp", &CsharpBackend),
        ("zig", &ZigBackend),
    ];
    backends
        .into_iter()
        .map(|(language, backend)| {
            let files = backend
                .generate_bindings(&fixture.api, &fixture.config)
                .expect("generates");
            assert!(!files.is_empty(), "{language} generated nothing");
            (language, files.into_iter().map(|file| file.content).collect())
        })
        .collect()
}

#[test]
fn should_emit_the_abi_version_surface_only_when_it_is_configured() {
    let expected: [(&str, &[&str]); 5] = [
        (
            "ffi",
            &[
                "#define DEMO_KIT_ABI_VERSION 7",
                "pub extern \"C\" fn demo_kit_abi_version() -> u32",
            ],
        ),
        ("go", &["if loaded := uint32(C.demo_kit_abi_version()); loaded != 7 {"]),
        ("java", &["verifyAbiVersion();", "if (loaded != 7) {"]),
        (
            "csharp",
            &["if (loaded != 7u)", "EntryPoint = \"demo_kit_abi_version\""],
        ),
        (
            "zig",
            &[
                "if (c.DEMO_KIT_ABI_VERSION != 7) {",
                "if (c.demo_kit_abi_version() != 7) return error.AbiVersionMismatch;",
                "    _require_abi_version();\n",
            ],
        ),
    ];
    let configured = emitted(Some(BUILT_FOR));
    let unset = emitted(None);
    for (((language, needles), (_, with)), (_, without)) in expected.iter().zip(&configured).zip(&unset) {
        for needle in *needles {
            assert!(with.contains(needle), "{language} is missing `{needle}`:\n{with}");
        }
        let lower = without.to_lowercase();
        for trace in ["abi_version", "abiversion", "abi version", "abicheck"] {
            assert!(
                !lower.contains(trace),
                "{language} mentions `{trace}` when unset:\n{without}"
            );
        }
    }
}

#[test]
fn should_refuse_to_start_a_go_program_against_another_abi_version() {
    for expected in [BUILT_FOR, OTHER] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        let fixture = fixture(root, Some(expected));
        let files = fixture.generate(Language::Go, &GoBackend);
        let check = only_file(&files, "abi_version.go");
        let package_dir = check.parent().expect("package directory");
        let source = std::fs::read_to_string(&check).expect("abi_version.go");
        let package = source
            .lines()
            .find_map(|line| line.strip_prefix("package "))
            .expect("package clause");
        write(&package_dir.join("include/demo_kit.h"), &native_library().header);
        install_library(&root.join("native"));
        write(
            &package_dir.join("probe_test.go"),
            &format!(
                "package {package}\n\nimport \"testing\"\n\nfunc TestProbe(t *testing.T) {{ t.Log(\"loaded\") }}\n"
            ),
        );
        let library_dir = root.join("native");
        let mut go = Command::new("go");
        go.args(["test", "-count=1", "-v", "-mod=mod", "."])
            .current_dir(package_dir)
            .env("GOWORK", "off")
            .env("CGO_LDFLAGS", format!("-L{0} -Wl,-rpath,{0}", library_dir.display()))
            .env("DYLD_LIBRARY_PATH", &library_dir)
            .env("LD_LIBRARY_PATH", &library_dir);
        if expected == BUILT_FOR {
            let printed = run(&mut go);
            assert!(printed.contains("--- PASS: TestProbe"), "{printed}");
        } else {
            let printed = failure_text(&mut go);
            let message = format!("panic: {package}: native library ABI version 7, bindings expect 8");
            assert!(printed.contains(&message), "{printed}");
        }
    }
}

const JAVA_PROBE: &str = r#"
public final class Probe {
    public static void main(String[] args) throws Exception {
        try {
            Class.forName("NATIVE_CLASS");
            System.out.println("loaded");
        } catch (ExceptionInInitializerError error) {
            System.out.println(error.getCause().getMessage());
        }
    }
}
"#;

#[test]
fn should_refuse_to_initialize_the_java_binding_against_another_abi_version() {
    for expected in [BUILT_FOR, OTHER] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        let fixture = fixture(root, Some(expected));
        let files = fixture.generate(Language::Java, &JavaBackend);
        let native_lib = files
            .iter()
            .find(|path| std::fs::read_to_string(path).is_ok_and(|content| content.contains("void verifyAbiVersion()")))
            .expect("the class that loads the library")
            .clone();
        let class_name = native_lib.file_stem().expect("class name").to_string_lossy();
        let package_dir = native_lib.parent().expect("package directory");
        let source_root = package_dir.ancestors().nth(2).expect("source root");
        let probe = root.join("probe/Probe.java");
        write(
            &probe,
            &JAVA_PROBE.replace("NATIVE_CLASS", &format!("com.example.{class_name}")),
        );
        let classes = root.join("probe/classes");
        run(Command::new("javac")
            .arg("-d")
            .arg(&classes)
            .arg("-sourcepath")
            .arg(source_root)
            .arg(&native_lib)
            .arg(&probe));
        let library = install_library(&root.join("native"));
        let printed = run(Command::new("java")
            .arg("--enable-native-access=ALL-UNNAMED")
            .arg(format!("-Dsample_core_ffi.library.path={}", library.display()))
            .arg("-cp")
            .arg(&classes)
            .arg("Probe"));
        if expected == BUILT_FOR {
            assert_eq!(printed, "loaded\n");
        } else {
            assert_eq!(printed, "native library ABI version 7, bindings expect 8\n");
        }
    }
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
try
{
    System.Console.WriteLine(Sample.CLASS.Double(21));
}
catch (System.TypeInitializationException error)
{
    System.Console.WriteLine(error.InnerException!.Message);
}
"#;

#[test]
fn should_refuse_the_first_csharp_call_against_another_abi_version() {
    for expected in [BUILT_FOR, OTHER] {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        let fixture = fixture(root, Some(expected));
        let files = fixture.generate(Language::Csharp, &CsharpBackend);
        let check = only_file(&files, "NativeAbiCheck.cs");
        let sources = check.parent().expect("source directory");
        let class_name = files
            .iter()
            .find(|path| std::fs::read_to_string(path).is_ok_and(|content| content.contains(" Double(uint value)")))
            .expect("the public wrapper class")
            .file_stem()
            .expect("class name")
            .to_string_lossy()
            .into_owned();
        let library = install_library(&root.join("native"));
        let project = root.join("probe/Probe.csproj");
        write(
            &project,
            &CSHARP_PROJECT
                .replace("SOURCES", &sources.display().to_string())
                .replace("LIBRARY", &library.display().to_string()),
        );
        write(
            &root.join("probe/Probe.cs"),
            &CSHARP_PROBE.replace("CLASS", &class_name),
        );
        let printed = run(Command::new("dotnet")
            .args(["run", "--project"])
            .arg(&project)
            .current_dir(root.join("probe")));
        let printed: Vec<_> = printed.lines().filter(|line| !line.contains("warning")).collect();
        if expected == BUILT_FOR {
            assert_eq!(printed, ["42"]);
        } else {
            assert_eq!(printed, ["native library ABI version 7, bindings expect 8"]);
        }
    }
}

const ZIG_PROBE: &str = r#"const std = @import("std");
const bindings = @import("bindings");

test "load check" {
    CHECK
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
    probe.addLibraryPath(b.path("."));
    probe.addRPath(b.path("."));
    probe.linkSystemLibrary("sample_core_ffi", .{});

    const tests = b.addTest(.{ .root_module = probe });
    b.step("test", "Run the load check").dependOn(&b.addRunArtifact(tests).step);
}
"#;

/// Build and run a Zig test that runs `check` against bindings generated for `bindings_version`,
/// with a header that declares `header_version`.
fn zig_probe(root: &Path, bindings_version: u32, header_version: u32, check: &str) -> Command {
    let fixture = fixture(root, Some(bindings_version));
    let files = fixture.generate(Language::Zig, &ZigBackend);
    let bindings = files
        .iter()
        .find(|path| std::fs::read_to_string(path).is_ok_and(|content| content.contains("pub fn checkAbiVersion()")))
        .expect("Zig bindings")
        .clone();
    let probe = root.join("probe");
    let define = format!("#define DEMO_KIT_ABI_VERSION {BUILT_FOR}");
    assert!(native_library().header.contains(&define), "{}", native_library().header);
    let header = native_library()
        .header
        .replace(&define, &format!("#define DEMO_KIT_ABI_VERSION {header_version}"));
    write(&probe.join("demo_kit.h"), &header);
    write(&probe.join("probe.zig"), &ZIG_PROBE.replace("CHECK", check));
    write(
        &probe.join("build.zig"),
        &ZIG_BUILD.replace("BINDINGS", &bindings.display().to_string()),
    );
    install_library(&probe);
    let mut zig = Command::new("zig");
    zig.args(["build", "test", "--summary", "all"]).current_dir(probe);
    zig
}

#[test]
fn should_accept_the_matching_abi_version_in_zig() {
    let directory = tempfile::tempdir().expect("tempdir");
    run(&mut zig_probe(
        directory.path(),
        BUILT_FOR,
        BUILT_FOR,
        "try bindings.checkAbiVersion();",
    ));
}

#[test]
fn should_return_abi_version_mismatch_in_zig_when_the_library_is_another_version() {
    // The header agrees with the bindings, so only the loaded library differs.
    let directory = tempfile::tempdir().expect("tempdir");
    run(&mut zig_probe(
        directory.path(),
        OTHER,
        OTHER,
        "try std.testing.expectError(error.AbiVersionMismatch, bindings.checkAbiVersion());",
    ));
}

#[test]
fn should_not_compile_zig_bindings_against_a_header_of_another_abi_version() {
    let directory = tempfile::tempdir().expect("tempdir");
    let printed = failure_text(&mut zig_probe(
        directory.path(),
        OTHER,
        BUILT_FOR,
        "try bindings.checkAbiVersion();",
    ));
    assert!(
        printed.contains("the C header and these bindings were generated for different ABI versions"),
        "{printed}"
    );
}

/// Zig has no load hook, so the generated entry points check the version themselves.
const ZIG_CALL: &str = "try std.testing.expectEqual(@as(u32, 42), bindings.double(21));";

#[test]
fn should_check_the_abi_version_on_a_zig_call_and_accept_the_matching_library() {
    let directory = tempfile::tempdir().expect("tempdir");
    run(&mut zig_probe(directory.path(), BUILT_FOR, BUILT_FOR, ZIG_CALL));
}

#[test]
fn should_panic_on_a_zig_call_into_a_library_of_another_abi_version() {
    let directory = tempfile::tempdir().expect("tempdir");
    let printed = failure_text(&mut zig_probe(directory.path(), OTHER, OTHER, ZIG_CALL));
    assert!(
        printed.contains("native library ABI version 7, bindings expect 8"),
        "{printed}"
    );
}
