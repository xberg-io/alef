use alef::backends::java::JavaBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
use regex::Regex;
use std::fs;

const PACKAGE_DIR: &str = "src/main/java/com/test/secrets";

fn config() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "secret_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "com.test.secrets"

[[crates.trait_bridges]]
trait_name = "Renderer"
register_fn = "register_renderer"

[[crates.adapters]]
name = "events"
pattern = "streaming"
core_path = "events"
owner_type = "EventSource"
item_type = "AuthConfig"
error_type = "StreamError"
request_type = "secret_lib::PlainConfig"

[[crates.adapters.params]]
name = "request"
type = "PlainConfig"
"#,
    )
    .expect("valid Java config");
    config.resolve().expect("resolved Java config").remove(0)
}

fn record(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("secret_lib::{name}"),
        fields,
        has_serde: true,
        is_clone: true,
        is_return_type: true,
        ..Default::default()
    }
}

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        ..Default::default()
    }
}

fn function(name: &str, return_type: TypeRef) -> FunctionDef {
    FunctionDef {
        name: name.into(),
        rust_path: format!("secret_lib::{name}"),
        return_type,
        error_type: Some("Error".into()),
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let auth = || TypeRef::Named("AuthConfig".into());
    let list = |ty| TypeRef::Vec(Box::new(ty));
    let map = |ty| TypeRef::Map(Box::new(TypeRef::String), Box::new(ty));
    let token = FieldDef {
        sensitive: true,
        ..field("token", TypeRef::String)
    };
    let method = |name: &str, ty: TypeRef| MethodDef {
        name: name.into(),
        receiver: Some(ReceiverKind::Ref),
        params: vec![ParamDef {
            name: "auth".into(),
            ty,
            ..Default::default()
        }],
        return_type: TypeRef::String,
        error_type: Some("RenderError".into()),
        ..Default::default()
    };
    ApiSurface {
        crate_name: "secret_lib".into(),
        version: "0.1.0".into(),
        types: vec![
            record("AuthConfig", vec![token]),
            record("PlainConfig", vec![field("name", TypeRef::String)]),
            record(
                "Session",
                vec![
                    field("auth", auth()),
                    field("all", list(auth())),
                    field("by_name", map(auth())),
                    FieldDef {
                        optional: true,
                        ..field("maybe", auth())
                    },
                ],
            ),
            TypeDef {
                name: "EventSource".into(),
                rust_path: "secret_lib::EventSource".into(),
                is_opaque: true,
                ..Default::default()
            },
            TypeDef {
                name: "Renderer".into(),
                rust_path: "secret_lib::Renderer".into(),
                methods: vec![
                    method("render", auth()),
                    method("render_all", list(auth())),
                    method("render_map", map(auth())),
                ],
                is_opaque: true,
                is_trait: true,
                ..Default::default()
            },
        ],
        functions: vec![
            function("load", auth()),
            function("load_maybe", TypeRef::Optional(Box::new(auth()))),
            function("load_all", list(auth())),
            function("load_session", TypeRef::Named("Session".into())),
        ],
        ..Default::default()
    }
}

fn generate() -> Vec<GeneratedFile> {
    JavaBackend
        .generate_bindings(&api(), &config())
        .expect("generate Java package")
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "java"))
        .collect()
}

#[test]
fn no_generated_decode_of_a_secret_bearing_type_reads_the_mapper_directly() {
    let direct = Regex::new(r"(MAPPER|JSON)\.readValue\(.*(AuthConfig|Session)").expect("decode regex");
    let guarded = Regex::new(r"JsonUtil\.readRedacted\(.*(AuthConfig|Session)").expect("guard regex");
    let mut guards = 0;
    let mut offenders = Vec::new();
    for file in generate() {
        for line in file.content.lines() {
            if direct.is_match(line) {
                offenders.push(format!("{}: {}", file.path.display(), line.trim()));
            }
            guards += usize::from(guarded.is_match(line));
        }
    }
    assert!(offenders.is_empty(), "{}", offenders.join("\n"));
    assert!(guards >= 6, "only {guards} redacted decodes were generated");
}

#[test]
fn generated_java_decode_errors_omit_secret_values() {
    let directory = tempfile::tempdir().expect("temporary Maven project");
    let write = |relative: &str, contents: &str| {
        let path = directory.path().join(relative);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture directory");
        fs::write(path, contents).expect("write fixture file");
    };
    for file in generate() {
        let name = file.path.file_name().expect("Java filename").to_string_lossy();
        write(&format!("{PACKAGE_DIR}/{name}"), &file.content);
    }
    write("pom.xml", POM);
    write("src/test/java/com/test/secrets/SecretDecodeTest.java", JAVA_TEST);

    let output = alef::core::tool_command("mvn")
        .args(["-q", "test"])
        .current_dir(directory.path())
        .output()
        .expect("run generated Java secret decode regression");
    assert!(
        output.status.success(),
        "generated Java must compile and keep secrets out of errors:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report = fs::read_to_string(
        directory
            .path()
            .join("target/surefire-reports/TEST-com.test.secrets.SecretDecodeTest.xml"),
    )
    .expect("Surefire XML report");
    assert!(report.contains(r#"tests="3""#), "{report}");
}

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>com.test</groupId>
  <artifactId>secret-decode-test</artifactId>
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

const JAVA_TEST: &str = r#"package com.test.secrets;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.lang.foreign.Arena;
import java.lang.foreign.MemorySegment;
import java.lang.foreign.ValueLayout;
import java.lang.reflect.Method;
import java.lang.reflect.Proxy;
import java.util.Arrays;
import org.junit.jupiter.api.Test;

final class SecretDecodeTest {
  private static final String SECRET = "hunter2";
  /* Not a JSON token, so Jackson quotes it in the syntax error. */
  private static final String BAD = "{\"token\":" + SECRET + "}";

  private static void assertOmitted(Throwable error) {
    for (Throwable cause = error; cause != null; cause = cause.getCause()) {
      assertFalse(String.valueOf(cause.getMessage()).contains(SECRET), cause.toString());
    }
    assertTrue(error.getMessage().contains("details omitted"), error.getMessage());
  }

  @Test
  void fromJsonOmitsSecretsForDtosAndUntypedContainers() {
    for (Class<?> target : new Class<?>[] {
      AuthConfig.class, java.util.List.class, java.util.Map.class, Object.class
    }) {
      String json = target == AuthConfig.class ? BAD : "[" + SECRET;
      var error = assertThrows(Exception.class, () -> JsonUtil.fromJson(json, target));
      assertOmitted(error);
      assertNull(error.getCause());
    }
  }

  @Test
  void fromJsonKeepsTheParserMessageForAPlainType() {
    var error = assertThrows(Exception.class, () -> JsonUtil.fromJson("\"" + SECRET + "\"", Integer.class));
    assertTrue(error.getMessage().contains(SECRET), error.getMessage());
  }

  @Test
  void traitBridgeCallbackErrorsOmitSecrets() throws Exception {
    var impl = (IRenderer) Proxy.newProxyInstance(
        IRenderer.class.getClassLoader(), new Class<?>[] {IRenderer.class}, (proxy, method, args) -> "");
    var constructor = RendererBridge.class.getDeclaredConstructor(IRenderer.class);
    constructor.setAccessible(true);
    var payloads = java.util.Map.of(
        "handleRender", "\"" + SECRET + "\"",
        "handleRenderAll", "\"" + SECRET + "\"",
        "handleRenderMap", "{\"a\":\"" + SECRET + "\"}");
    try (var bridge = constructor.newInstance(impl);
        var arena = Arena.ofConfined()) {
      for (var payload : payloads.entrySet()) {
        Method handle = Arrays.stream(RendererBridge.class.getDeclaredMethods())
            .filter(method -> method.getName().equals(payload.getKey()))
            .findFirst()
            .orElseThrow();
        handle.setAccessible(true);
        var outError = arena.allocate(ValueLayout.ADDRESS);
        var args = new Object[handle.getParameterCount()];
        for (int i = 0; i < args.length; i++) {
          args[i] = arena.allocate(ValueLayout.ADDRESS);
        }
        args[1] = arena.allocateFrom(payload.getValue());
        args[args.length - 1] = outError;
        assertEquals(1, (int) handle.invoke(bridge, args), payload.getKey());
        var message = outError.get(ValueLayout.ADDRESS, 0).reinterpret(Long.MAX_VALUE).getString(0);
        assertFalse(message.contains(SECRET), message);
        assertTrue(message.contains("details omitted"), message);
      }
    }
  }
}
"#;
