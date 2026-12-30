//! Generated Java bindings cancel a running call through a `NativeCancellationToken` (#1244).

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use ffi_cancel::{run, write};

const PROBE: &str = include_str!("fixtures/ffi_cancel/Probe.java");
/// Parameter and return types the static and instance emitters marshal each in their own way.
const SHAPES: &str = include_str!("fixtures/ffi_cancel/shapes.rs.txt");
/// Factories, capsule pointers and byte results, which only these hosts give a token.
const WRAPPERS: &str = include_str!("fixtures/ffi_cancel/wrappers.rs.txt");

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>sample</groupId>
  <artifactId>cancel-probe</artifactId>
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

const COLLECTIONS: &str = include_str!("fixtures/java_opaque_collections/core.rs.txt");
const COLLECTIONS_PROBE: &str = include_str!("fixtures/java_opaque_collections/Probe.java");
const WIDTHS: &str = include_str!("fixtures/java_param_widths/widths.rs.txt");
const WIDTHS_PROBE: &str = include_str!("fixtures/java_param_widths/Probe.java");
const MAPS: &str = include_str!("fixtures/java_map_return/core.rs.txt");
const MAPS_PROBE: &str = include_str!("fixtures/java_map_return/Probe.java");
const UPCALLS: &str = include_str!("fixtures/java_upcall_widths/core.rs.txt");
const UPCALLS_PROBE: &str = include_str!("fixtures/java_upcall_widths/Probe.java");
const UPCALLS_CONFIG: &str = r#"
[[crates.trait_bridges]]
trait_name = "Scorer"
register_fn = "register_scorer"
registry_getter = "sample_core::registry"
"#;

/// Generate and compile the Java package over `sources`, run `probe` against the FFI library and
/// return what it printed.
fn run_probe(sources: &str, extra_config: &str, probe: &str) -> String {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (mut api, mut config) = ffi_cancel::prepare_with(root, sources, extra_config);
    if !extra_config.is_empty() {
        // The registry is the Rust side of the trait bridge, not part of the bound surface.
        config.error_type = Some("ScoreError".to_string());
        api.types
            .retain(|typ| !["Lock", "Registry"].contains(&typ.name.as_str()));
        api.functions.retain(|function| function.name != "registry");
    }
    let library = ffi_cancel::build_library(root, &api, &config);

    let project = root.join("probe");
    let mut files = JavaBackend.generate_bindings(&api, &config).expect("bindings");
    files.extend(JavaBackend.generate_public_api(&api, &config).expect("facade"));
    for file in files {
        let name = file.path.file_name().expect("Java file name");
        write(&project.join("src/sample").join(name), &file.content);
    }
    write(&project.join("src/Probe.java"), probe);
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
    run(alef::core::tool_command("java")
        .arg("--enable-native-access=ALL-UNNAMED")
        .arg(format!("-Dsample_ffi.library.path={}", library.display()))
        .arg("-cp")
        .arg(classpath)
        .arg("Probe"))
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_cancellation_token_cancels_running_calls_in_java() {
    // The probe starts calls that run for a minute unless cancellation works, and gives up sooner.
    let output = run_probe(&format!("{SHAPES}{WRAPPERS}"), "", PROBE);
    assert_eq!(output.trim_end(), "cancellation: 207 checks passed");
}

/// Methods of an opaque type returning a `Vec` or a `Map` decode it instead of throwing (#1406).
#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_opaque_method_collections_reach_java() {
    let output = run_probe(COLLECTIONS, "", COLLECTIONS_PROBE);
    assert_eq!(output.trim_end(), "opaque collection returns: 11 checks passed");
}

/// Sync, async, cancellable and instance calls receive each narrow parameter intact (#1262).
#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_parameters_arrive_at_their_c_width_in_java() {
    let output = run_probe(WIDTHS, "", WIDTHS_PROBE);
    assert_eq!(output.trim_end(), "parameter widths: 15 checks passed");
}

/// Rust calls a Java trait implementation with each narrow parameter intact (#1271).
#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_upcalls_arrive_at_their_c_width_in_java() {
    let output = run_probe(UPCALLS, UPCALLS_CONFIG, UPCALLS_PROBE);
    assert_eq!(output.trim_end(), "upcall widths: passed");
}

/// Free functions returning a map decode it, rather than returning the native pointer (#1398).
#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn native_map_returns_reach_java() {
    let output = run_probe(MAPS, "", MAPS_PROBE);
    assert_eq!(output.trim_end(), "map returns: 8 checks passed");
}
