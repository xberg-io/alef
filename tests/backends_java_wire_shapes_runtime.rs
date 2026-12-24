//! Round trips of the generated Java records through the generated FFI mapper: a byte field Rust
//! encodes as Base64, and `#[serde(flatten)]` maps of `serde_json::Value`.

use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FieldDef, FunctionDef, ParamDef, TypeDef, TypeRef};
use regex::Regex;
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

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn flattened_map(name: &str, optional: bool) -> FieldDef {
    FieldDef {
        serde_flatten: true,
        optional,
        ..field(name, TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Json)))
    }
}

fn record(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("wire_lib::{name}"),
        fields,
        has_serde: true,
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let data = FieldDef {
        serde_with: Some("super::serde_helpers::base64_bytes".into()),
        ..field("data", TypeRef::Bytes)
    };
    ApiSurface {
        crate_name: "wire_lib".into(),
        version: "0.1.0".into(),
        types: vec![
            record("Config", vec![field("label", TypeRef::String)]),
            record("Payload", vec![data, field("raw", TypeRef::Bytes)]),
            record(
                "Problem",
                vec![field("title", TypeRef::String), flattened_map("extensions", false)],
            ),
            record(
                "Tagged",
                vec![field("kind", TypeRef::String), flattened_map("rest", true)],
            ),
        ],
        functions: vec![FunctionDef {
            name: "create".into(),
            rust_path: "wire_lib::create".into(),
            params: vec![ParamDef {
                name: "config".into(),
                ty: TypeRef::Named("Config".into()),
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn write_file(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture directory");
    fs::write(path, contents).expect("write fixture file");
}

#[test]
fn generated_records_round_trip_base64_bytes_and_flattened_maps() {
    let directory = tempfile::tempdir().expect("temporary Maven project");
    let files = JavaBackend
        .generate_bindings(&api(), &config())
        .expect("generate Java package");
    let source = |name: &str| {
        &files
            .iter()
            .find(|file| file.path.ends_with(name))
            .unwrap_or_else(|| panic!("{name} must be generated"))
            .content
    };
    let payload = source("Payload.java");
    assert!(
        payload.contains("@JsonSerialize(using = com.fasterxml.jackson.databind.ser.std.ByteArraySerializer.class) "),
        "{payload}"
    );
    assert!(
        payload.contains("@JsonSerialize(using = ByteArraySerializer.class) "),
        "an unmarked byte field keeps the integer array:\n{payload}"
    );
    let problem = source("Problem.java");
    assert!(
        problem.contains("@com.fasterxml.jackson.annotation.JsonAnyGetter Map<String, Object> extensions"),
        "{problem}"
    );
    assert!(
        problem.contains("public Builder extensionsEntry(final String key, final Object value)"),
        "{problem}"
    );

    for file in &files {
        if file.path.extension().is_some_and(|extension| extension == "java") {
            let name = file
                .path
                .file_name()
                .expect("generated Java filename")
                .to_string_lossy();
            write_file(
                directory.path(),
                &format!("src/main/java/com/test/wire/{name}"),
                &file.content,
            );
        }
    }
    write_file(directory.path(), "pom.xml", POM);
    write_file(
        directory.path(),
        "src/test/java/com/test/probe/WireShapesTest.java",
        JAVA_TEST,
    );

    let output = alef::core::tool_command("mvn")
        .args(["-q", "test"])
        .current_dir(directory.path())
        .output()
        .expect("run generated Java wire shape regression");
    assert!(
        output.status.success(),
        "generated Java records must round-trip:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report = fs::read_to_string(
        directory
            .path()
            .join("target/surefire-reports/TEST-com.test.probe.WireShapesTest.xml"),
    )
    .expect("Surefire XML report");
    assert!(
        Regex::new(r#"<testsuite\b[^>]*\btests="3"[^>]*>"#)
            .expect("testsuite regex")
            .is_match(&report),
        "exactly three Java tests must execute:\n{report}"
    );
}

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>com.test</groupId>
  <artifactId>wire-shapes-test</artifactId>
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
        <configuration>
          <release>25</release>
          <compilerArgs><arg>--enable-preview</arg></compilerArgs>
        </configuration>
      </plugin>
      <plugin>
        <groupId>org.apache.maven.plugins</groupId>
        <artifactId>maven-surefire-plugin</artifactId>
        <version>3.6.0</version>
        <configuration>
          <failIfNoTests>true</failIfNoTests>
          <argLine>--enable-preview --enable-native-access=ALL-UNNAMED</argLine>
        </configuration>
      </plugin>
    </plugins>
  </build>
</project>
"#;

const JAVA_TEST: &str = r#"package com.test.probe;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;

import com.fasterxml.jackson.databind.ObjectMapper;
import com.test.wire.Payload;
import com.test.wire.Problem;
import com.test.wire.Tagged;
import java.lang.reflect.Field;
import java.util.Map;
import org.junit.jupiter.api.Test;

final class WireShapesTest {
  @Test
  void base64FieldRoundTrips() throws Exception {
    var mapper = mapper();
    var json = mapper.writeValueAsString(new Payload(new byte[] {104, 105}, new byte[] {1, -1}));
    assertEquals(mapper.readTree("{\"data\":\"aGk=\",\"raw\":[1,255]}"), mapper.readTree(json));
    var back = mapper.readValue(json, Payload.class);
    assertArrayEquals(new byte[] {104, 105}, back.data());
    assertArrayEquals(new byte[] {1, -1}, back.raw());
  }

  @Test
  void flattenedMapEntriesAreSiblingKeys() throws Exception {
    var mapper = mapper();
    var wire = "{\"title\":\"t\",\"trace\":\"abc\",\"detail\":{\"n\":1}}";
    var problem = mapper.readValue(wire, Problem.class);
    assertEquals(Map.of("trace", "abc", "detail", Map.of("n", 1)), problem.extensions());
    assertEquals(mapper.readTree(wire), mapper.readTree(mapper.writeValueAsString(problem)));
  }

  @Test
  void optionalFlattenedMapRoundTrips() throws Exception {
    var mapper = mapper();
    var wire = "{\"kind\":\"a\",\"extra\":2}";
    var tagged = mapper.readValue(wire, Tagged.class);
    assertEquals(Map.of("extra", 2), tagged.rest());
    assertEquals(mapper.readTree(wire), mapper.readTree(mapper.writeValueAsString(tagged)));
    var absent = mapper.writeValueAsString(new Tagged("a", null));
    assertEquals(mapper.readTree("{\"kind\":\"a\"}"), mapper.readTree(absent));
  }

  private static ObjectMapper mapper() throws Exception {
    Field field = Class.forName("com.test.wire.WireLibRs").getDeclaredField("MAPPER");
    field.setAccessible(true);
    return (ObjectMapper) field.get(null);
  }
}
"#;
