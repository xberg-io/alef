//! Go and Zig send an absent optional argument to the C ABI as absent, not as zero.

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::go::GoBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use ffi_cancel::{run, write};
use std::path::Path;

const FIXTURE: &str = include_str!("fixtures/ffi_cancel/absent.rs.txt");
const GO_PROBE: &str = include_str!("fixtures/ffi_cancel/probe.go");
const ZIG_PROBE: &str = include_str!("fixtures/ffi_cancel/probe.zig");

const ZIG_BUILD: &str = r#"const std = @import("std");

pub fn build(b: *std.Build) void {
    const target = b.standardTargetOptions(.{});
    const optimize = b.standardOptimizeOption(.{});
    const translate_c = b.addTranslateC(.{
        .root_source_file = b.path("sample.h"),
        .target = target,
        .optimize = optimize,
    });
    const module = b.createModule(.{
        .root_source_file = b.path("probe.zig"),
        .target = target,
        .optimize = optimize,
        .link_libc = true,
    });
    module.addImport("c", translate_c.createModule());
    module.addLibraryPath(b.path("."));
    module.addRPath(b.path("."));
    module.linkSystemLibrary("sample_ffi", .{});
    const probe = b.addExecutable(.{ .name = "probe", .root_module = module });
    b.step("run", "Run the probe").dependOn(&b.addRunArtifact(probe).step);
}
"#;

/// The name the generated bindings link: `libsample_ffi`, whatever Cargo called the artifact.
fn linked_library_name(built: &Path) -> String {
    let extension = built
        .extension()
        .and_then(|extension| extension.to_str())
        .expect("library");
    format!("libsample_ffi.{extension}")
}

/// Copy the FFI crate's C header and the library itself.
fn stage_native(root: &Path, library: &Path, include: &Path, lib: &Path) {
    std::fs::create_dir_all(include).expect("header directory");
    std::fs::create_dir_all(lib).expect("library directory");
    let header = root.join("crates/sample-core-ffi/include/sample.h");
    std::fs::copy(header, include.join("sample.h")).expect("copy C header");
    std::fs::copy(library, lib.join(linked_library_name(library))).expect("copy native library");
}

#[test]
#[ignore = "requires Cargo FFI dependencies, Go"]
fn should_send_absent_arguments_as_absent_from_go() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare(root, FIXTURE);
    let library = ffi_cancel::build_library(root, &api, &config);

    let module = root.join("probe");
    for file in GoBackend.generate_bindings(&api, &config).expect("bindings") {
        if file.path.ends_with("binding.go") {
            write(&module.join("binding.go"), &file.content);
        }
    }
    let platform = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "macos-arm64",
        ("linux", "x86_64") => "linux-x86_64",
        ("linux", "aarch64") => "linux-aarch64",
        other => panic!("no cgo link directive for {other:?}"),
    };
    stage_native(
        root,
        &library,
        &module.join("include"),
        &module.join(".lib").join(platform),
    );
    write(&module.join("go.mod"), "module samplecore\n\ngo 1.26\n");
    write(&module.join("cmd/probe/main.go"), GO_PROBE);

    let output = run(alef::core::tool_command("go")
        .args(["run", "./cmd/probe"])
        .current_dir(&module));
    assert_eq!(output.trim_end(), "absent arguments: 27 checks passed");
}

#[test]
#[ignore = "requires Cargo FFI dependencies, Zig"]
fn should_send_absent_arguments_as_absent_from_zig() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare(root, FIXTURE);
    let library = ffi_cancel::build_library(root, &api, &config);

    let project = root.join("probe");
    for file in ZigBackend.generate_bindings(&api, &config).expect("bindings") {
        if file.path.extension().is_some_and(|extension| extension == "zig") {
            write(
                &project.join(file.path.file_name().expect("Zig file name")),
                &file.content,
            );
        }
    }
    stage_native(root, &library, &project, &project);
    write(&project.join("probe.zig"), ZIG_PROBE);
    write(&project.join("build.zig"), ZIG_BUILD);

    let output = alef::core::tool_command("zig")
        .args(["build", "run"])
        .current_dir(&project)
        .output()
        .expect("spawns");
    // `std.debug.print` writes to stderr.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{stderr}");
    assert_eq!(stderr.trim_end(), "absent arguments: 25 checks passed");
}
