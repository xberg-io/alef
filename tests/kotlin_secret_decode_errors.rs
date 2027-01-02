use alef::backends::kotlin::KotlinBackend;
use alef::backends::kotlin_android::KotlinAndroidBackend;
use alef::core::backend::{Backend, GeneratedFile};
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{ApiSurface, FieldDef, FunctionDef, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
use regex::{Captures, Regex};
use std::collections::BTreeMap;
use std::fs;

fn config(extra: &str) -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["kotlin_android", "kotlin", "java", "ffi"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.demo"

[crates.kotlin]
ffi_style = "jni"

[crates.kotlin_android]
package = "dev.demo.android"
namespace = "dev.demo.android"
artifact_id = "demo-android"
group_id = "dev.demo"

[[crates.adapters]]
name = "events"
pattern = "streaming"
core_path = "events"
owner_type = "Client"
item_type = "AuthConfig"
error_type = "DemoError"
request_type = "demo::PlainConfig"

[[crates.adapters.params]]
name = "req"
type = "PlainConfig"
{extra}
"#
    ))
    .expect("valid config");
    config.resolve().expect("resolved config").remove(0)
}

/// `config` without `kotlin_android`, whose source set the desktop Kotlin backend would leave to it.
fn for_backend(backend: &dyn Backend, mut config: ResolvedCrateConfig) -> ResolvedCrateConfig {
    if backend.name() == "kotlin" {
        config.languages.retain(|language| *language != Language::KotlinAndroid);
        let kotlin = config.kotlin.get_or_insert_default();
        kotlin.package = config.kotlin_android.take().and_then(|android| android.package);
    }
    config
}

fn method(name: &str, return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: name.into(),
        receiver: Some(ReceiverKind::Ref),
        return_type,
        error_type: Some("DemoError".into()),
        ..Default::default()
    }
}

fn record(name: &str, field: FieldDef, methods: Vec<MethodDef>) -> TypeDef {
    TypeDef {
        name: name.into(),
        rust_path: format!("demo::{name}"),
        fields: vec![field],
        methods,
        has_serde: true,
        is_clone: true,
        is_return_type: true,
        ..Default::default()
    }
}

fn api() -> ApiSurface {
    let auth = || TypeRef::Named("AuthConfig".into());
    let list = |ty| TypeRef::Vec(Box::new(ty));
    let field = |name: &str, sensitive| FieldDef {
        name: name.into(),
        ty: TypeRef::String,
        sensitive,
        ..Default::default()
    };
    let function = |name: &str, return_type, is_async| FunctionDef {
        name: name.into(),
        rust_path: format!("demo::{name}"),
        return_type,
        is_async,
        error_type: Some("DemoError".into()),
        ..Default::default()
    };
    let render = MethodDef {
        params: vec![ParamDef {
            name: "auth".into(),
            ty: auth(),
            ..Default::default()
        }],
        ..method("render", TypeRef::String)
    };
    ApiSurface {
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            record("AuthConfig", field("token", true), vec![method("rotated", auth())]),
            record("PlainConfig", field("name", false), vec![]),
            TypeDef {
                name: "Client".into(),
                rust_path: "demo::Client".into(),
                is_opaque: true,
                methods: vec![method("auth", auth()), method("all_auth", list(auth()))],
                ..Default::default()
            },
            TypeDef {
                name: "Renderer".into(),
                rust_path: "demo::Renderer".into(),
                methods: vec![render],
                is_opaque: true,
                is_trait: true,
                ..Default::default()
            },
        ],
        functions: vec![
            function("load", auth(), false),
            function("load_all", list(auth()), false),
            function("fetch", auth(), true),
            function("fetch_all", list(auth()), true),
            function("plain", TypeRef::Named("PlainConfig".into()), false),
        ],
        ..Default::default()
    }
}

/// The generated Kotlin sources of the package, without its scaffolded tests.
fn kotlin_sources(backend: &dyn Backend) -> Vec<GeneratedFile> {
    let config = config(
        r#"
[[crates.trait_bridges]]
trait_name = "Renderer"
register_fn = "register_renderer"
super_trait = "Plugin"
"#,
    );
    let config = for_backend(backend, config);
    backend
        .generate_bindings(&api(), &config)
        .expect("generate Kotlin")
        .into_iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "kt"))
        .filter(|file| !file.path.components().any(|part| part.as_os_str() == "test"))
        .collect()
}

/// Every line of the generated Kotlin that reads JSON into a type which holds a secret.
fn secret_decodes(backend: &dyn Backend) -> Vec<String> {
    let decode = Regex::new(r"\b(readValue|convertValue|readTree)\b").expect("decode regex");
    kotlin_sources(backend)
        .into_iter()
        .flat_map(|file| {
            file.content
                .lines()
                .filter(|line| decode.is_match(line))
                .filter(|line| line.contains("AuthConfig") || line.contains("argsJson") || line.contains("chunkJson"))
                .map(|line| format!("{}: {}", file.path.display(), line.trim()))
                .collect::<Vec<_>>()
        })
        .collect()
}

fn assert_redacted(backend: &dyn Backend, at_least: usize) {
    let decodes = secret_decodes(backend);
    assert!(
        decodes.len() >= at_least,
        "only {} secret decodes:\n{}",
        decodes.len(),
        decodes.join("\n")
    );
    let quoting: Vec<&String> = decodes
        .iter()
        .filter(|line| !line.contains("details omitted: they can quote a secret"))
        .collect();
    assert!(quoting.is_empty(), "{quoting:#?}");
}

#[test]
fn kotlin_jni_client_decodes_omit_the_parser_message_for_secret_bearing_types() {
    assert_redacted(&KotlinBackend, 3);
}

#[test]
fn kotlin_android_decodes_omit_the_parser_message_for_secret_bearing_types() {
    assert_redacted(&KotlinAndroidBackend, 8);
}

/// There is no native library: every JNI extern returns JSON whose parse error quotes the secret.
fn without_native_library(bridge: &str) -> String {
    let external = Regex::new(r"external fun (\w+)\(([^)]*)\)(?:: ([\w?]+))?").expect("extern regex");
    let stubbed = external.replace_all(bridge, |found: &Captures<'_>| {
        let (returns, value) = match found.get(3).map(|returns| returns.as_str()) {
            Some("Long") => ("Long", "1L"),
            Some(returns) => (returns, r#""{\"token\":hunter2}""#),
            None => ("Unit", "Unit"),
        };
        format!("fun {}({}): {returns} = {value}", &found[1], &found[2])
    });
    assert!(!stubbed.contains("external fun native"), "{stubbed}");
    stubbed.replace(r#"System.loadLibrary("demo_jni")"#, "Unit")
}

fn by_name(files: Vec<GeneratedFile>) -> BTreeMap<String, String> {
    files
        .into_iter()
        .map(|file| {
            let name = file.path.file_name().expect("Kotlin filename");
            (name.to_string_lossy().into_owned(), file.content)
        })
        .collect()
}

/// Compiles `sources` with Maven and calls every decode in it through `probe`.
fn run_decodes(mut sources: BTreeMap<String, String>, probe: &str) {
    let bridge = sources.get_mut("DemoBridge.kt").expect("generated JNI bridge");
    *bridge = without_native_library(bridge);
    let directory = tempfile::tempdir().expect("temporary Maven project");
    let write = |relative: String, contents: &str| {
        let path = directory.path().join(relative);
        fs::create_dir_all(path.parent().expect("fixture parent")).expect("create fixture directory");
        fs::write(path, contents).expect("write fixture file");
    };
    for (name, content) in &sources {
        write(format!("src/main/kotlin/{name}"), content);
    }
    write("pom.xml".into(), POM);
    write(
        "src/test/kotlin/SecretDecodeTest.kt".into(),
        &KOTLIN_TEST.replace("/*PROBE*/", probe),
    );

    let output = alef::core::tool_command("mvn")
        .args(["-q", "test"])
        .current_dir(directory.path())
        .output()
        .expect("run generated Kotlin secret decode regression");
    assert!(
        output.status.success(),
        "generated Kotlin must compile and keep secrets out of errors:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let report = fs::read_to_string(
        directory
            .path()
            .join("target/surefire-reports/TEST-dev.demo.android.SecretDecodeTest.xml"),
    )
    .expect("Surefire XML report");
    assert!(report.contains(r#"tests="1""#), "{report}");
}

#[test]
fn generated_kotlin_android_decode_errors_omit_secret_values() {
    run_decodes(by_name(kotlin_sources(&KotlinAndroidBackend)), FACADE_PROBE);
}

#[test]
fn generated_kotlin_jni_decode_errors_omit_secret_values() {
    // The JVM package takes its records from the Java binding; the Android ones have the same shape.
    let mut sources = by_name(kotlin_sources(&KotlinAndroidBackend));
    sources.remove("Demo.kt");
    sources.extend(by_name(kotlin_sources(&KotlinBackend)));
    run_decodes(sources, "");
}

const POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>com.test</groupId>
  <artifactId>kotlin-secret-decode-test</artifactId>
  <version>1.0.0</version>
  <properties>
    <kotlin.version>2.5.0</kotlin.version>
    <kotlin.compiler.jvmTarget>21</kotlin.compiler.jvmTarget>
    <project.build.sourceEncoding>UTF-8</project.build.sourceEncoding>
  </properties>
  <dependencies>
    <dependency>
      <groupId>org.jetbrains.kotlin</groupId>
      <artifactId>kotlin-stdlib</artifactId>
      <version>${kotlin.version}</version>
    </dependency>
    <dependency>
      <groupId>org.jetbrains.kotlinx</groupId>
      <artifactId>kotlinx-coroutines-core-jvm</artifactId>
      <version>1.11.0</version>
    </dependency>
    <dependency>
      <groupId>com.fasterxml.jackson.module</groupId>
      <artifactId>jackson-module-kotlin</artifactId>
      <version>2.23.1</version>
    </dependency>
    <dependency>
      <groupId>com.fasterxml.jackson.datatype</groupId>
      <artifactId>jackson-datatype-jdk8</artifactId>
      <version>2.23.1</version>
    </dependency>
    <dependency>
      <groupId>org.junit.jupiter</groupId>
      <artifactId>junit-jupiter</artifactId>
      <version>6.1.3</version>
      <scope>test</scope>
    </dependency>
  </dependencies>
  <build>
    <sourceDirectory>src/main/kotlin</sourceDirectory>
    <testSourceDirectory>src/test/kotlin</testSourceDirectory>
    <plugins>
      <plugin>
        <groupId>org.jetbrains.kotlin</groupId>
        <artifactId>kotlin-maven-plugin</artifactId>
        <version>${kotlin.version}</version>
        <executions>
          <execution><id>compile</id><goals><goal>compile</goal></goals></execution>
          <execution><id>test-compile</id><goals><goal>test-compile</goal></goals></execution>
        </executions>
      </plugin>
      <plugin>
        <groupId>org.apache.maven.plugins</groupId>
        <artifactId>maven-surefire-plugin</artifactId>
        <version>3.6.0</version>
        <configuration><failIfNoTests>true</failIfNoTests></configuration>
      </plugin>
    </plugins>
  </build>
</project>
"#;

/// Calls only the Android package declares.
const FACADE_PROBE: &str = r#"
        assertOmitted { Demo.load() }
        assertOmitted { Demo.loadAll() }
        assertOmitted { Demo.fetch() }
        assertOmitted { Demo.fetchAll() }
        assertOmitted { runBlocking { Demo.loadAsync() } }
        assertOmitted { AuthConfig("value").rotated() }
"#;

const KOTLIN_TEST: &str = r#"package dev.demo.android

import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.runBlocking
import org.junit.jupiter.api.Assertions.assertFalse
import org.junit.jupiter.api.Assertions.assertThrows
import org.junit.jupiter.api.Assertions.assertTrue
import org.junit.jupiter.api.Test

class SecretDecodeTest {
    private fun assertRedacted(text: String) {
        assertFalse(text.contains("hunter2"), text)
        assertTrue(text.contains("details omitted"), text)
    }

    private fun assertOmitted(call: () -> Unit) {
        assertRedacted(assertThrows(Throwable::class.java) { call() }.stackTraceToString())
    }

    @Test
    fun decodeErrorsOmitSecrets() {
        val client = Client(1L)
        assertOmitted { client.auth() }
        assertOmitted { client.allAuth() }
        assertOmitted { runBlocking { client.events(PlainConfig("value")).toList() } }

        val dispatcher = RendererJniDispatcher(object : IRenderer {
            override fun name(): String = "probe"
            override fun version(): String = "1"
            override fun render(auth: AuthConfig): String = "rendered"
        })
        assertRedacted(dispatcher.dispatch("render", "{\"auth\":hunter2}"))
        assertRedacted(dispatcher.dispatch("render", "{\"auth\":{\"token\":{\"hunter2\":1}}}"))
/*PROBE*/
    }
}
"#;
