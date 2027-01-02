//! The generated Java package compiles and reads and writes the JSON serde writes, and `NativeLib`
//! stays inside the JVM's method size limit on a large API.

mod jvm_wire_support;

use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, TypeRef};
use jvm_wire_support::{api, echo, field, record};
use std::fs;
use std::path::Path;

fn config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "wire_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "com.test.wire"
"#,
    )
    .expect("valid Java config");
    config.resolve().expect("resolved Java config").remove(0)
}

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture directory");
    fs::write(path, contents).expect("write fixture file");
}

fn maven(api: &ApiSurface, test: Option<&str>, goal: &str) {
    let directory = tempfile::tempdir().expect("temporary Maven project");
    let files = JavaBackend
        .generate_bindings(api, &config())
        .expect("generate Java package");
    for file in &files {
        if file.path.extension().is_some_and(|extension| extension == "java") {
            let name = file.path.file_name().expect("filename").to_string_lossy();
            write_file(
                directory.path(),
                &format!("src/main/java/com/test/wire/{name}"),
                &file.content,
            );
        }
    }
    write_file(directory.path(), "pom.xml", POM);
    if let Some(test) = test {
        write_file(directory.path(), "src/test/java/com/test/probe/EnumWireTest.java", test);
    }
    let output = alef::core::tool_command("mvn")
        .args(["-q", "-B", goal])
        .current_dir(directory.path())
        .output()
        .expect("run Maven");
    assert!(
        output.status.success(),
        "generated Java must pass `mvn {goal}`:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn generated_enums_and_renamed_fields_round_trip_the_serde_wire_shape() {
    maven(&api(), Some(JAVA_TEST), "test");
}

#[test]
fn native_lib_of_a_large_api_compiles() {
    let mut large = ApiSurface {
        crate_name: "wire_lib".into(),
        version: "0.1.0".into(),
        ..Default::default()
    };
    for index in 0..300 {
        let name = format!("Record{index}");
        large.types.push(record(&name, vec![field("label", TypeRef::String)]));
        large.functions.push(echo(&format!("echo{index}"), &name));
    }
    maven(&large, None, "compile");
}

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>com.test</groupId>
  <artifactId>enum-wire-test</artifactId>
  <version>1.0.0</version>
  <properties>
    <maven.compiler.release>25</maven.compiler.release>
    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>
  </properties>
  <dependencies>
    <dependency>
      <groupId>com.fasterxml.jackson.core</groupId>
      <artifactId>jackson-databind</artifactId>
      <version>2.22.4</version>
    </dependency>
    <dependency>
      <groupId>com.fasterxml.jackson.datatype</groupId>
      <artifactId>jackson-datatype-jdk8</artifactId>
      <version>2.22.4</version>
    </dependency>
    <dependency>
      <groupId>org.jspecify</groupId>
      <artifactId>jspecify</artifactId>
      <version>1.0.1</version>
    </dependency>
    <dependency>
      <groupId>org.junit.jupiter</groupId>
      <artifactId>junit-jupiter</artifactId>
      <version>6.1.3</version>
      <scope>test</scope>
    </dependency>
  </dependencies>
  <build>
    <plugins>
      <plugin>
        <groupId>org.apache.maven.plugins</groupId>
        <artifactId>maven-compiler-plugin</artifactId>
        <version>3.16.0</version>
      </plugin>
      <plugin>
        <groupId>org.apache.maven.plugins</groupId>
        <artifactId>maven-surefire-plugin</artifactId>
        <version>3.6.0</version>
        <configuration>
          <failIfNoTests>true</failIfNoTests>
        </configuration>
      </plugin>
    </plugins>
  </build>
</project>
"#;

const JAVA_TEST: &str = r#"package com.test.probe;

import static org.junit.jupiter.api.Assertions.assertEquals;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.test.wire.Camel;
import com.test.wire.Holder;
import com.test.wire.Kebab;
import com.test.wire.Measure;
import com.test.wire.Shape;
import com.test.wire.Tagged;
import java.lang.reflect.Field;
import org.junit.jupiter.api.Test;

final class EnumWireTest {
  @Test
  void dataEnumKeepsItsPayload() throws Exception {
    assertRoundTrip("{\"number\":7}", Measure.class);
    assertRoundTrip("{\"text\":\"seven\"}", Measure.class);
    assertEquals(new Measure.Number(7), mapper().readValue("{\"number\":7}", Measure.class));
  }

  @Test
  void structAndRecordPayloadsRoundTrip() throws Exception {
    assertRoundTrip("\"empty\"", Shape.class);
    assertRoundTrip("{\"camel\":{\"maxDepth\":3}}", Shape.class);
    assertRoundTrip("{\"wrapped\":{\"maxDepth\":4}}", Shape.class);
    assertRoundTrip("{\"sized\":{\"max_depth\":5}}", Shape.class);
  }

  @Test
  void taggedUnitEnumIsAnObject() throws Exception {
    assertRoundTrip("{\"kind\":\"dot\"}", Tagged.class);
    assertEquals(Tagged.DASH, mapper().readValue("{\"kind\":\"dash\"}", Tagged.class));
  }

  @Test
  void renamedFieldsUseTheWireName() throws Exception {
    assertRoundTrip("{\"maxDepth\":7}", Camel.class);
    assertEquals(7, mapper().readValue("{\"maxDepth\":7}", Camel.class).maxDepth());
    assertEquals(
        mapper().readTree("{\"maxDepth\":9}"),
        mapper().readTree(mapper().writeValueAsString(Camel.builder().withMaxDepth(9).build())));
  }

  @Test
  void enumsRoundTripInsideARecord() throws Exception {
    assertRoundTrip(
        "{\"measure\":{\"number\":7},\"tagged\":{\"kind\":\"dot\"},\"kebab\":\"dark-blue\"}",
        Holder.class);
    assertEquals(Kebab.DARK_BLUE, mapper().readValue("\"dark-blue\"", Kebab.class));
  }

  private static void assertRoundTrip(String wire, Class<?> type) throws Exception {
    var mapper = mapper();
    var value = mapper.readValue(wire, type);
    assertEquals(mapper.readTree(wire), mapper.readTree(mapper.writeValueAsString(value)));
  }

  private static ObjectMapper mapper() throws Exception {
    Field field = Class.forName("com.test.wire.WireLibRs").getDeclaredField("MAPPER");
    field.setAccessible(true);
    return (ObjectMapper) field.get(null);
  }
}
"#;
