//! The JSON helpers behind the Multiplatform JVM trait bridge accept and write what the C ABI does.

use super::ffi_cancel::{self, write};

const RUNTIME: &str = include_str!("../../src/backends/kotlin/templates/trait_bridge_jvm_runtime.jinja");

/// Appended to [`RUNTIME`], whose declarations are private to their file.
const PROBE: &str = r#"
enum class Mode { FAST, SLOW }

private interface Returns {
    fun mode(): Mode
    fun count(): Int
}

private fun read(text: String, method: String): Any? = alefBridgeRead(text, Returns::class.java.getMethod(method))

fun main() {
    val paths = alefBridgeText(listOf(java.nio.file.Path.of("pages", "a.png")))
    check(paths == "[\"pages/a.png\"]") { paths }
    check(read("\"FAST\"", "mode") == Mode.FAST)
    // A host may return an enum's bare variant name, which the C vtable accepts.
    check(read("SLOW", "mode") == Mode.SLOW)
    check(runCatching { read("MEDIUM", "mode") }.isFailure)
    check(read("7", "count") == 7)
}
"#;

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>sample</groupId>
  <artifactId>runtime</artifactId>
  <version>1</version>
  <dependencies>
    <dependency><groupId>com.fasterxml.jackson.core</groupId><artifactId>jackson-databind</artifactId><version>JACKSON</version></dependency>
  </dependencies>
</project>
"#;

#[test]
#[cfg(unix)]
#[ignore = "requires a JDK, Maven and kotlinc"]
fn generated_kotlin_bridge_runtime_converts_like_the_c_abi() {
    let directory = tempfile::tempdir().expect("runtime fixture");
    let root = directory.path();
    write(
        &root.join("pom.xml"),
        &POM.replace("JACKSON", alef::core::template_versions::maven::JACKSON),
    );
    let dependencies = root.join("classpath.txt");
    ffi_cancel::run(
        alef::core::tool_command("mvn")
            .args(["--batch-mode", "--quiet", "dependency:build-classpath"])
            .arg(format!("-Dmdep.outputFile={}", dependencies.display()))
            .current_dir(root),
    );
    let classpath = std::fs::read_to_string(&dependencies).expect("classpath");
    let source = root.join("Probe.kt");
    write(&source, &format!("{RUNTIME}{PROBE}"));
    let jar = root.join("probe.jar");
    ffi_cancel::run(
        alef::core::tool_command("kotlinc")
            .arg(&source)
            .args(["-include-runtime", "-cp", &classpath, "-d"])
            .arg(&jar),
    );
    ffi_cancel::run(
        alef::core::tool_command("java")
            .arg("-cp")
            .arg(format!("{}:{classpath}", jar.display()))
            .arg("ProbeKt"),
    );
}
