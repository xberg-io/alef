//! Trait-bridge methods with `Option<primitive>` and `Duration` parameters and returns, and byte
//! buffer returns, compile, and each value, or its absence, crosses the C ABI (#1277, #1284, #1286).

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::csharp::CsharpBackend;
use alef::backends::go::GoBackend;
use alef::backends::java::JavaBackend;
use alef::backends::zig::ZigBackend;
use alef::core::backend::Backend;
use alef::core::config::ResolvedCrateConfig;
use alef::core::ir::ApiSurface;
use ffi_cancel::{run, write};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/ffi_trait_optional/core.rs.txt");
const JAVA_PROBE: &str = include_str!("fixtures/ffi_trait_optional/Probe.java");
const CSHARP_PROBE: &str = include_str!("fixtures/ffi_trait_optional/Probe.cs");
const ZIG_PROBE: &str = include_str!("fixtures/ffi_trait_optional/main.zig");
const GO_PROBE: &str = include_str!("fixtures/ffi_trait_optional/probe_test.go.txt");
const RETURNS_CORE: &str = include_str!("fixtures/ffi_trait_returns/core.rs.txt");
const RETURNS_JAVA_PROBE: &str = include_str!("fixtures/ffi_trait_returns/Probe.java");
const RETURNS_CSHARP_PROBE: &str = include_str!("fixtures/ffi_trait_returns/Probe.cs");
const RETURNS_ZIG_PROBE: &str = include_str!("fixtures/ffi_trait_returns/main.zig");
const RETURNS_GO_PROBE: &str = include_str!("fixtures/ffi_trait_returns/probe_test.go.txt");
const BYTES_CORE: &str = include_str!("fixtures/ffi_trait_bytes/core.rs.txt");
const BYTES_JAVA_PROBE: &str = include_str!("fixtures/ffi_trait_bytes/Probe.java");
const BYTES_CSHARP_PROBE: &str = include_str!("fixtures/ffi_trait_bytes/Probe.cs");
const BYTES_ZIG_PROBE: &str = include_str!("fixtures/ffi_trait_bytes/main.zig");
const BYTES_GO_PROBE: &str = include_str!("fixtures/ffi_trait_bytes/probe_test.go.txt");
const USER_DATA_CORE: &str = include_str!("fixtures/ffi_trait_user_data/core.rs.txt");
const USER_DATA_GO_PROBE: &str = include_str!("fixtures/ffi_trait_user_data/probe_test.go.txt");
const SUM_PARAMS_CORE: &str = include_str!("fixtures/ffi_trait_sum_params/core.rs.txt");
const SUM_PARAMS_GO_PROBE: &str = include_str!("fixtures/ffi_trait_sum_params/probe_test.go.txt");
const CONFIG: &str = r#"
[[crates.trait_bridges]]
trait_name = "Scorer"
super_trait = "Plugin"
register_fn = "register_scorer"
registry_getter = "sample_core::registry"
"#;

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>sample</groupId>
  <artifactId>optional-probe</artifactId>
  <version>1.0.0</version>
  <properties>
    <maven.compiler.release>25</maven.compiler.release>
    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>
  </properties>
  <dependencies>
    <dependency>
      <groupId>org.jspecify</groupId>
      <artifactId>jspecify</artifactId>
      <version>1.0.1</version>
    </dependency>
    <dependency>
      <groupId>com.fasterxml.jackson.core</groupId>
      <artifactId>jackson-databind</artifactId>
      <version>2.23.1</version>
    </dependency>
    <dependency>
      <groupId>com.fasterxml.jackson.datatype</groupId>
      <artifactId>jackson-datatype-jdk8</artifactId>
      <version>2.23.1</version>
    </dependency>
  </dependencies>
  <build>
    <sourceDirectory>src</sourceDirectory>
  </build>
</project>
"#;

const CSPROJ: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net8.0</TargetFramework>
    <RollForward>Major</RollForward>
    <OutputType>Exe</OutputType>
    <NuGetAudit>false</NuGetAudit>
  </PropertyGroup>
</Project>
"#;

/// The values each host must print: every argument present, then every optional one absent.
const EXPECTED: &str = "false 0 -7 2.5 1500 20|null null null null 0 null";

/// What Rust reads back: every optional return present, then absent, then the direct scalars.
const RETURNS_EXPECTED: &str =
    "Some(5) Some(-7) Some(\"tag\") Some(20)|None None None None|1500 1600 7 2.5 3000000000 true";

/// What Rust reads back: buffers with NUL and high bytes, empty ones, absent ones and a host error.
const BYTES_EXPECTED: &str = "[1, 0, 255] [2, 0] [] Some([])|[9, 0]|Some([3]) Some([4, 0, 4])|None None|failed: true";

/// A core crate, the probes of its hosts and what each of them must print.
struct Case {
    core: &'static str,
    java: &'static str,
    csharp: &'static str,
    zig: &'static str,
    go: &'static str,
    expected: &'static str,
}

const PARAMS: Case = Case {
    core: CORE,
    java: JAVA_PROBE,
    csharp: CSHARP_PROBE,
    zig: ZIG_PROBE,
    go: GO_PROBE,
    expected: EXPECTED,
};

const RETURNS: Case = Case {
    core: RETURNS_CORE,
    java: RETURNS_JAVA_PROBE,
    csharp: RETURNS_CSHARP_PROBE,
    zig: RETURNS_ZIG_PROBE,
    go: RETURNS_GO_PROBE,
    expected: RETURNS_EXPECTED,
};

const BYTES: Case = Case {
    core: BYTES_CORE,
    java: BYTES_JAVA_PROBE,
    csharp: BYTES_CSHARP_PROBE,
    zig: BYTES_ZIG_PROBE,
    go: BYTES_GO_PROBE,
    expected: BYTES_EXPECTED,
};

fn native(root: &Path, core: &str) -> (ApiSurface, ResolvedCrateConfig, PathBuf) {
    let (mut api, mut config) = ffi_cancel::prepare_with(root, core, CONFIG);
    config.error_type = Some("ScoreError".to_string());
    api.types
        .retain(|typ| !["Lock", "Registry"].contains(&typ.name.as_str()));
    api.functions.retain(|function| function.name != "registry");
    let built = ffi_cancel::build_library(root, &api, &config);
    // The Go and C# packages load the library under its prefix-derived name.
    let linked = format!(
        "{}sample_ffi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let library = built.with_file_name(linked);
    std::fs::copy(&built, &library).expect("library copy");
    (api, config, library)
}

fn run_java_host(case: &Case) {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config, library) = native(root, case.core);
    let project = root.join("probe");
    let mut files = JavaBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(JavaBackend.generate_public_api(&api, &config).expect("facade"));
    for file in files {
        let name = file.path.file_name().expect("Java file name");
        write(&project.join("src/sample").join(name), &file.content);
    }
    write(&project.join("src/Probe.java"), case.java);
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
    assert_eq!(output.trim_end(), case.expected);
}

#[test]
fn the_ffi_crate_compiles_with_returned_scalars_and_optionals() {
    let directory = tempfile::tempdir().expect("native fixture");
    let (_, _, library) = native(directory.path(), RETURNS.core);
    assert!(library.is_file());
}

#[test]
fn the_ffi_crate_compiles_with_returned_byte_buffers() {
    let directory = tempfile::tempdir().expect("native fixture");
    let (_, _, library) = native(directory.path(), BYTES.core);
    assert!(library.is_file());
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_java_host_receives_optional_scalars_and_durations() {
    run_java_host(&PARAMS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_java_host_returns_scalars_and_optionals() {
    run_java_host(&RETURNS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_java_host_returns_byte_buffers() {
    run_java_host(&BYTES);
}

fn run_csharp_host(case: &Case) {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config, library) = native(root, case.core);
    let project = root.join("probe");
    for file in CsharpBackend.generate_bindings(&api, &config).expect("bindings") {
        if file.path.extension().is_some_and(|extension| extension == "cs") {
            write(
                &project.join(file.path.file_name().expect("C# file name")),
                &file.content,
            );
        }
    }
    write(&project.join("Probe.cs"), case.csharp);
    write(&project.join("Probe.csproj"), CSPROJ);
    let output = run(alef::core::tool_command("dotnet")
        .arg("run")
        .env("SAMPLE_FFI_LIBRARY", &library)
        .current_dir(&project));
    assert_eq!(output.trim_end(), case.expected);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and the .NET SDK"]
fn native_csharp_host_receives_optional_scalars_and_durations() {
    run_csharp_host(&PARAMS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and the .NET SDK"]
fn native_csharp_host_returns_scalars_and_optionals() {
    run_csharp_host(&RETURNS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and the .NET SDK"]
fn native_csharp_host_returns_byte_buffers() {
    run_csharp_host(&BYTES);
}

fn run_go_host(case: &Case) {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config, library) = native(root, case.core);
    let mut package = None;
    for file in GoBackend.generate_bindings(&api, &config).expect("bindings") {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("trait_bridges.go") {
            package = path.parent().map(Path::to_path_buf);
        }
    }
    let package = package.expect("Go trait bridge");
    let header = root.join("crates/sample-core-ffi/include");
    for entry in std::fs::read_dir(header).expect("include directory") {
        let entry = entry.expect("header");
        let content = std::fs::read_to_string(entry.path()).expect("header");
        write(&package.join("include").join(entry.file_name()), &content);
    }
    let bridges = std::fs::read_to_string(package.join("trait_bridges.go")).expect("bridge");
    let name = bridges
        .lines()
        .find_map(|line| line.strip_prefix("package "))
        .expect("package clause");
    write(&package.join("probe_test.go"), &case.go.replace("PACKAGE", name));
    if !package.ancestors().any(|dir| dir.join("go.mod").exists()) {
        write(&package.join("go.mod"), "module example.invalid/sample\n\ngo 1.24\n");
    }
    let directory = library.parent().expect("library directory");
    let output = run(alef::core::tool_command("go")
        .args(["test", "-mod=mod", "-count=1", "-v", "."])
        .current_dir(&package)
        .env("GOWORK", "off")
        .env("CGO_LDFLAGS", format!("-L{d} -Wl,-rpath,{d}", d = directory.display())));
    assert!(output.contains(case.expected), "{output}");
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Go"]
fn native_go_host_receives_optional_scalars_and_durations() {
    run_go_host(&PARAMS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Go"]
fn native_go_host_returns_scalars_and_optionals() {
    run_go_host(&RETURNS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Go"]
fn native_go_host_returns_byte_buffers() {
    run_go_host(&BYTES);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Go"]
fn native_go_host_decodes_containers_of_sealed_interfaces() {
    run_go_host(&Case {
        core: SUM_PARAMS_CORE,
        java: "",
        csharp: "",
        zig: "",
        go: SUM_PARAMS_GO_PROBE,
        expected: "2 samplecore.ShapeCircle true samplecore.ShapeSquare",
    });
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Go"]
fn native_go_host_survives_stack_growth_and_rejects_undecodable_parameters() {
    run_go_host(&Case {
        core: USER_DATA_CORE,
        java: "",
        csharp: "",
        zig: "",
        go: USER_DATA_GO_PROBE,
        expected: "2 tags, depth 20000",
    });
}

fn run_zig_host(case: &Case) {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config, library) = native(root, case.core);
    for file in ZigBackend.generate_bindings(&api, &config).expect("bindings") {
        write(&root.join(&file.path), &file.content);
    }
    write(&root.join("main.zig"), case.zig);
    // Written straight to a file: `translate-c` spun for minutes on a captured pipe.
    let translated = std::fs::File::create(root.join("c.zig")).expect("c.zig");
    let status = alef::core::tool_command("zig")
        .args(["translate-c", "crates/sample-core-ffi/include/sample.h", "-lc"])
        .current_dir(root)
        .stdout(translated)
        .status()
        .expect("runs zig");
    assert!(status.success(), "translate-c: {status}");
    let libraries = library.parent().expect("library directory");
    run(alef::core::tool_command("zig")
        .args(["build-exe", "--dep", "sample", "-Mroot=main.zig", "--dep", "c"])
        .args([
            "-Msample=packages/zig/src/sample_core.zig",
            "-Mc=c.zig",
            "-lc",
            "-lsample_ffi",
            "-femit-bin=probe",
        ])
        .arg(format!("-L{}", libraries.display()))
        .arg("-rpath")
        .arg(libraries)
        .current_dir(root));
    let output = Command::new(root.join("probe")).output().expect("runs");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(String::from_utf8_lossy(&output.stderr).trim_end(), case.expected);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Zig"]
fn native_zig_host_receives_optional_scalars_and_durations() {
    run_zig_host(&PARAMS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Zig"]
fn native_zig_host_returns_scalars_and_optionals() {
    run_zig_host(&RETURNS);
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Zig"]
fn native_zig_host_returns_byte_buffers() {
    run_zig_host(&BYTES);
}
