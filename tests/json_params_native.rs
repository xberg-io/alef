//! Java and Zig pass a `serde_json::Value` parameter to the C ABI as a NUL-terminated copy (#1433).

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::java::JavaBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use ffi_cancel::{run, write};

const FIXTURE: &str = include_str!("fixtures/json_params/routes.rs.txt");
const JAVA_PROBE: &str = include_str!("fixtures/json_params/Probe.java");
const ZIG_PROBE: &str = include_str!("fixtures/json_params/probe.zig");
const POM: &str = include_str!("fixtures/ffi_cancel/pom.xml");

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

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn should_pass_json_parameters_from_java() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare(root, FIXTURE);
    let library = ffi_cancel::build_library(root, &api, &config);

    let project = root.join("probe");
    let mut files = JavaBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(JavaBackend.generate_public_api(&api, &config).expect("facade"));
    for file in files {
        let name = file.path.file_name().expect("Java file name");
        write(&project.join("src/sample").join(name), &file.content);
    }
    write(&project.join("src/Probe.java"), JAVA_PROBE);
    write(&project.join("pom.xml"), POM);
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

    assert_eq!(output.trim_end(), "json parameters: 12 checks passed");
}

#[test]
#[ignore = "requires Cargo FFI dependencies, Zig"]
fn should_pass_json_parameters_from_zig() {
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
    let extension = library
        .extension()
        .and_then(|extension| extension.to_str())
        .expect("library");
    std::fs::copy(
        root.join("crates/sample-core-ffi/include/sample.h"),
        project.join("sample.h"),
    )
    .expect("copy C header");
    std::fs::copy(&library, project.join(format!("libsample_ffi.{extension}"))).expect("copy native library");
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
    assert_eq!(stderr.trim_end(), "json parameters: 9 checks passed");
}
