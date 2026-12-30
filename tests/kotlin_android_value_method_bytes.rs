//! A data-class instance method sends a `ByteArray` as the integer array Rust reads (#1439).

#[allow(dead_code)]
#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::kotlin_android::KotlinAndroidBackend;
use alef::core::backend::Backend;
use ffi_cancel::{run, write};

const FIXTURE: &str = r#"
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct UploadFile {
    pub name: String,
    pub content: Vec<u8>,
}

impl UploadFile {
    pub fn describe(&self) -> String {
        self.name.clone()
    }

    pub fn renamed(&self, name: String) -> UploadFile {
        UploadFile {
            name,
            content: self.content.clone(),
        }
    }
}
"#;

const CONFIG: &str = r#"
[crates.kotlin_android]
package = "sample"
namespace = "sample"
artifact_id = "sample-android"
group_id = "sample"
"#;

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>sample</groupId>
  <artifactId>value-method-probe</artifactId>
  <version>1.0.0</version>
  <dependencies>
    <dependency>
      <groupId>com.fasterxml.jackson.datatype</groupId>
      <artifactId>jackson-datatype-jdk8</artifactId>
      <version>2.23.1</version>
    </dependency>
    <dependency>
      <groupId>com.fasterxml.jackson.module</groupId>
      <artifactId>jackson-module-kotlin</artifactId>
      <version>2.23.1</version>
    </dependency>
  </dependencies>
</project>
"#;

/// The stub bridge echoes its JSON arguments, so `describe` shows what the receiver was sent as
/// and `renamed` reads it back.
const PROBE: &str = r#"package sample

fun main() {
    val file = UploadFile(name = "a", content = byteArrayOf(0, 1, -1))
    println(file.describe())
    println(file.renamed("b").content.toList())
}
"#;

/// The generated JNI bridge object with each value method answering with its first argument.
fn echo_bridge(bridge: &str) -> String {
    let name = bridge
        .lines()
        .find_map(|line| line.trim().split_once("object "))
        .map(|(_, rest)| rest.trim_end_matches('{').trim())
        .expect("bridge object");
    let functions: Vec<String> = bridge
        .lines()
        .filter_map(|line| line.trim().split_once("external fun "))
        .filter(|(_, signature)| signature.contains("UploadFile"))
        .map(|(_, signature)| {
            let parameter = signature
                .split_once('(')
                .and_then(|(_, rest)| rest.split_once(':'))
                .map(|(parameter, _)| parameter.trim())
                .expect("a parameter");
            format!("    fun {signature} = {parameter}")
        })
        .collect();
    assert_eq!(functions.len(), 2, "one stub per value method:\n{bridge}");
    format!("package sample\n\nobject {name} {{\n{}\n}}\n", functions.join("\n"))
}

#[test]
#[ignore = "requires kotlinc, a JDK and Maven"]
fn should_send_byte_array_fields_as_integer_arrays_from_a_value_method() {
    let directory = tempfile::tempdir().expect("Kotlin fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare_with(root, FIXTURE, CONFIG);
    let files = KotlinAndroidBackend.generate_bindings(&api, &config).expect("bindings");
    let content = |name: &str| {
        &files
            .iter()
            .find(|file| file.path.file_name().is_some_and(|file| file == name))
            .unwrap_or_else(|| panic!("{name} is generated"))
            .content
    };
    let project = root.join("probe");
    write(&project.join("UploadFile.kt"), content("UploadFile.kt"));
    write(&project.join("Bridge.kt"), &echo_bridge(content("SampleCoreBridge.kt")));
    write(&project.join("Probe.kt"), PROBE);
    write(&project.join("pom.xml"), POM);
    run(alef::core::tool_command("mvn")
        .args(["--batch-mode", "--quiet", "dependency:build-classpath"])
        .arg("-Dmdep.outputFile=classpath.txt")
        .current_dir(&project));
    let classpath = std::fs::read_to_string(project.join("classpath.txt")).expect("classpath");
    let jar = project.join("probe.jar");
    run(alef::core::tool_command("kotlinc")
        .args(["UploadFile.kt", "Bridge.kt", "Probe.kt", "-include-runtime", "-d"])
        .arg(&jar)
        .args(["-classpath", classpath.trim()])
        .current_dir(&project));
    let runtime = std::env::join_paths(std::iter::once(jar).chain(std::env::split_paths(classpath.trim())))
        .expect("classpath entries");

    let output = run(alef::core::tool_command("java")
        .arg("-cp")
        .arg(runtime)
        .arg("sample.ProbeKt"));

    assert_eq!(output.trim_end(), "{\"name\":\"a\",\"content\":[0,1,255]}\n[0, 1, -1]");
}
