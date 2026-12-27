//! Kotlin, Kotlin Android and Dart render a fixture's `repeat` (#1263) and `follow_up` (#1264).
//! The generated tests are compiled and run against stand-ins for the test framework, the JSON
//! library and the binding.

use alef::core::backend::GeneratedFile;
use alef::core::config::NewAlefConfig;

const LANGUAGES: &[&str] = &["kotlin", "kotlin_android", "dart"];

const REPEAT: &str = r#"{"id":"reuses_objects","description":"the same objects serve every call","repeat":3,
  "call":"digest","input":{"data":"files/data.txt","config":{"output_format":"markdown"}},
  "assertions":[{"type":"equals","field":"result","value":"call 3"}]}"#;

const FOLLOW_UP: &str = r#"{"id":"drives_backend","description":"the registered backend is called",
  "call":"register_backend","input":{"name":"test-backend"},
  "follow_up":[
    {"call":"extract","input":{"path":"image.png","config":{"output_format":"markdown"}},
     "assertions":[{"type":"equals","field":"result","value":"stub text"}]},
    {"call":"unregister_backend","input":{"name":"test-backend"}},
    {"call":"extract","input":{"path":"plain.txt","config":{"output_format":"markdown"}},
     "assertions":[{"type":"equals","field":"result","value":"plain text"}]}
  ]}"#;

fn generate(language: &str, category: &str, fixture: &str) -> Vec<GeneratedFile> {
    generate_with(language, category, fixture, "")
}

fn generate_with(language: &str, category: &str, fixture: &str, crate_toml: &str) -> Vec<GeneratedFile> {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures").join(category);
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("fixture.json"), fixture).expect("fixture");
    let call = |name: &str, function: &str, extra: &str, arguments: &[(&str, &str)]| {
        let mut toml =
            format!("\n[crates.e2e.calls.{name}]\nfunction = \"{function}\"\nresult_var = \"result\"\n{extra}\n");
        for (argument, kind) in arguments {
            toml.push_str(&format!(
                "[[crates.e2e.calls.{name}.args]]\nname = \"{argument}\"\nfield = \"input.{argument}\"\n\
                 type = \"{kind}\"\n"
            ));
        }
        toml.push_str(&format!(
            "[crates.e2e.calls.{name}.overrides.{language}]\noptions_type = \"ExtractionConfig\"\n"
        ));
        toml
    };
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.kotlin]
package = "dev.sample"

[crates.kotlin_android]
package = "dev.sample"
{crate_toml}

[crates.e2e]
fixtures = '{root}'
output = "e2e"

[crates.e2e.call]
function = "extract"
{}{}{}{}"#,
        call(
            "digest",
            "digest",
            "result_is_simple = true\nasync = true",
            &[("data", "bytes"), ("config", "json_object")]
        ),
        call(
            "register_backend",
            "register_backend",
            "returns_void = true",
            &[("name", "string")]
        ),
        call(
            "unregister_backend",
            "unregister_backend",
            "returns_void = true",
            &[("name", "string")]
        ),
        call(
            "extract",
            "extract",
            "result_is_simple = true",
            &[("path", "string"), ("config", "json_object")]
        ),
        root = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(&resolved, &e2e, Some(&[language.to_string()]), &[], &[], &[], &[])
        .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    files
}

/// The one generated test source of `category`.
fn test_source(language: &str, category: &str, fixture: &str) -> String {
    let files = generate(language, category, fixture);
    let name = if language == "dart" {
        format!("{category}_test.dart")
    } else {
        let mut class = category.to_string();
        class[..1].make_ascii_uppercase();
        format!("{class}Test.kt")
    };
    files
        .iter()
        .find(|file| file.path.file_name().is_some_and(|file| file == name.as_str()))
        .unwrap_or_else(|| {
            let paths: Vec<_> = files.iter().map(|file| &file.path).collect();
            panic!("{language}: no {name} in {paths:?}")
        })
        .content
        .clone()
}

fn toolchain_available(command: &str, argument: &str, require: &str) -> bool {
    let available = std::process::Command::new(command)
        .arg(argument)
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        available || std::env::var_os(require).is_none(),
        "{require} is set but {command} is unavailable"
    );
    available
}

fn write_all(directory: &std::path::Path, files: &[(&str, &str)]) {
    for (path, content) in files {
        let path = directory.join(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(path, content).expect("source");
    }
}

fn run(directory: &std::path::Path, command: &str, arguments: &[&str], source: &str) {
    let output = std::process::Command::new(command)
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap_or_else(|error| panic!("run {command}: {error}"));
    assert!(
        output.status.success(),
        "{command} {arguments:?}\n{}\n{}\n{source}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

const KOTLIN_STUBS: &[(&str, &str)] = &[
    ("Junit.kt", "package org.junit.jupiter.api\nannotation class Test\n"),
    (
        "KotlinTest.kt",
        r#"package kotlin.test
fun assertEquals(expected: Any?, actual: Any?, message: String? = null) {
    if (expected != actual) throw AssertionError("$expected != $actual")
}
fun assertTrue(value: Boolean, message: String? = null) { if (!value) throw AssertionError(message) }
fun assertFalse(value: Boolean, message: String? = null) { if (value) throw AssertionError(message) }
inline fun <reified T : Throwable> assertFailsWith(block: () -> Unit): T = TODO()
fun <T : Any> assertNotNull(value: T?, message: String? = null): T = value!!
"#,
    ),
    (
        "Coroutines.kt",
        r#"package kotlinx.coroutines
import kotlin.coroutines.*
fun <T> runBlocking(block: suspend () -> T): T {
    var outcome: Result<T>? = null
    block.startCoroutine(Continuation(EmptyCoroutineContext) { outcome = it })
    return outcome!!.getOrThrow()
}
"#,
    ),
    (
        "Jackson.kt",
        r#"package com.fasterxml.jackson.databind
import com.fasterxml.jackson.core.*
class ObjectMapper {
    fun registerModule(module: Any) = this
    fun setPropertyNamingStrategy(strategy: Any) = this
    fun <T> readValue(json: String, type: Class<T>): T = type.getDeclaredConstructor().newInstance()
}
object PropertyNamingStrategies { val SNAKE_CASE = Any() }
class SerializerProvider
class DeserializationContext
abstract class JsonSerializer<T> {
    abstract fun serialize(value: T, gen: JsonGenerator, serializers: SerializerProvider)
}
abstract class JsonDeserializer<T> { abstract fun deserialize(p: JsonParser, ctxt: DeserializationContext): T }
"#,
    ),
    (
        "JacksonCore.kt",
        r#"package com.fasterxml.jackson.core
class JsonGenerator { fun writeNumber(value: Long) {} }
class JsonParser { val longValue: Long = 0 }
"#,
    ),
    (
        "JacksonModule.kt",
        r#"package com.fasterxml.jackson.databind.module
import com.fasterxml.jackson.databind.*
class SimpleModule {
    fun <T> addSerializer(type: Class<T>, serializer: JsonSerializer<T>) = this
    fun <T> addDeserializer(type: Class<T>, deserializer: JsonDeserializer<T>) = this
}
"#,
    ),
    (
        "Jdk8.kt",
        "package com.fasterxml.jackson.datatype.jdk8\nclass Jdk8Module\n",
    ),
    (
        "JacksonKotlin.kt",
        r#"package com.fasterxml.jackson.module.kotlin
import com.fasterxml.jackson.databind.ObjectMapper
fun ObjectMapper.registerKotlinModule() = this
"#,
    ),
];

/// The binding stand-in. `digest` rejects a call that does not receive the first call's objects.
fn kotlin_binding(language: &str) -> String {
    let (suspend, data) = if language == "kotlin_android" {
        ("suspend ", "ByteArray")
    } else {
        ("", "String")
    };
    format!(
        r#"package dev.sample
class ExtractionConfig
object Sample {{
    val calls = mutableListOf<String>()
    private var registered = false
    private var first: Pair<Any, Any>? = null
    {suspend}fun digest(data: {data}, config: ExtractionConfig): String {{
        val seen = first ?: Pair<Any, Any>(data, config).also {{ first = it }}
        check(seen.first === data && seen.second === config) {{ "a later call got other objects" }}
        calls.add("digest")
        return "call ${{calls.size}}"
    }}
    {suspend}fun registerBackend(name: String) {{ registered = true; calls.add("register") }}
    {suspend}fun unregisterBackend(name: String) {{ registered = false; calls.add("unregister") }}
    {suspend}fun extract(path: String, config: ExtractionConfig): String {{
        calls.add("extract")
        return if (registered) "stub text" else "plain text"
    }}
}}
"#
    )
}

fn run_kotlin(language: &str, category: &str, fixture: &str, method: &str, expected_calls: &str) {
    let source = test_source(language, category, fixture);
    if !toolchain_available("kotlinc", "-version", "ALEF_REQUIRE_KOTLIN") {
        return;
    }
    let mut class = category.to_string();
    class[..1].make_ascii_uppercase();
    let probe = format!(
        r#"import dev.sample.Sample
fun main() {{
    dev.sample.e2e.{class}Test().{method}()
    val calls = Sample.calls.joinToString(" ")
    check(calls == "{expected_calls}") {{ calls }}
}}
"#
    );
    // There is no native library to load; the stand-in binding is plain Kotlin.
    let compiled_source = source.replace("System.loadLibrary(\"sample_jni\")", "Unit");
    let binding = kotlin_binding(language);
    let mut sources = vec![
        ("Generated.kt", compiled_source.as_str()),
        ("Binding.kt", binding.as_str()),
        ("Probe.kt", probe.as_str()),
    ];
    sources.extend(KOTLIN_STUBS);
    let directory = tempfile::tempdir().expect("tempdir");
    write_all(directory.path(), &sources);
    write_all(directory.path(), &[("files/data.txt", "data")]);
    let mut arguments = vec!["-Xallow-kotlin-package", "-include-runtime", "-d", "probe.jar"];
    arguments.extend(sources.iter().map(|(path, _)| *path));
    run(directory.path(), "kotlinc", &arguments, &source);
    run(directory.path(), "java", &["-cp", "probe.jar", "ProbeKt"], &source);
}

const DART_TEST_STUB: &str = r#"
Future<void> done = Future<void>.value();
int ran = 0;
void group(String description, void Function() body) => body();
void setUpAll(dynamic Function() body) {
  done = done.then((_) async => await body());
}
void tearDownAll(dynamic Function() body) {}
void test(String description, dynamic Function() body) {
  done = done.then((_) async {
    await body();
    ran++;
  });
}
const isNotNull = #isNotNull;
void expect(Object? actual, Object? expected, {String? reason}) {
  if (expected == isNotNull ? actual == null : actual != expected) {
    throw StateError('expected $expected, got $actual');
  }
}
Object? equals(Object? expected) => expected;
"#;

const DART_BINDING: &str = r#"
import 'dart:typed_data';

class ExtractionConfig {}

class RustLib {
  static Future<void> init() async {}
  static void dispose() {}
}

Future<ExtractionConfig> createExtractionConfigFromJson({required String json}) async => ExtractionConfig();

class SampleBridge {
  static final List<String> calls = <String>[];
  static bool _registered = false;
  static List<Object>? _first;

  static Future<String> digest(Uint8List data, ExtractionConfig config) async {
    final seen = _first ??= <Object>[data, config];
    if (!identical(seen[0], data) || !identical(seen[1], config)) {
      throw StateError('a later call got other objects');
    }
    calls.add('digest');
    return 'call ${calls.length}';
  }

  static Future<void> registerBackend(String name) async {
    _registered = true;
    calls.add('register');
  }

  static Future<void> unregisterBackend(String name) async {
    _registered = false;
    calls.add('unregister');
  }

  static Future<String> extract(String path, ExtractionConfig config) async {
    calls.add('extract');
    return _registered ? 'stub text' : 'plain text';
  }
}
"#;

fn run_dart(category: &str, fixture: &str, expected_calls: &str) {
    let source = test_source("dart", category, fixture);
    if !toolchain_available("dart", "--version", "ALEF_REQUIRE_DART") {
        return;
    }
    let probe = format!(
        r#"import 'package:sample/sample.dart';
import 'package:test/test.dart' as harness;
import 'generated_test.dart' as generated;

Future<void> main() async {{
  generated.main();
  await harness.done;
  final calls = SampleBridge.calls.join(' ');
  if (harness.ran != 1 || calls != '{expected_calls}') {{
    throw StateError('ran ${{harness.ran}}: $calls');
  }}
}}
"#
    );
    let packages = r#"{"configVersion":2,"packages":[
  {"name":"sample","rootUri":"../sample","packageUri":"lib/","languageVersion":"3.0"},
  {"name":"test","rootUri":"../test_stub","packageUri":"lib/","languageVersion":"3.0"}]}"#;
    let directory = tempfile::tempdir().expect("tempdir");
    write_all(
        directory.path(),
        &[
            ("test/generated_test.dart", &source),
            ("test/probe.dart", &probe),
            ("sample/lib/sample.dart", DART_BINDING),
            ("test_stub/lib/test.dart", DART_TEST_STUB),
            (".dart_tool/package_config.json", packages),
            ("files/data.txt", "data"),
            ("test_documents/files/data.txt", "data"),
        ],
    );
    run(
        directory.path(),
        "dart",
        &["--packages=.dart_tool/package_config.json", "test/probe.dart"],
        &source,
    );
}

const REPEAT_CALLS: &str = "digest digest digest";
const FOLLOW_UP_CALLS: &str = "register extract unregister extract";

#[test]
fn every_target_renders_both_fixtures() {
    for language in LANGUAGES {
        let repeat = test_source(language, "twice", REPEAT);
        assert_eq!(repeat.matches(".digest(").count(), 3, "{language}:\n{repeat}");
        let follow_up = test_source(language, "drive", FOLLOW_UP);
        assert_eq!(follow_up.matches(".extract(").count(), 2, "{language}:\n{follow_up}");
        assert!(follow_up.contains(".unregisterBackend("), "{language}:\n{follow_up}");
    }
}

#[test]
fn dart_leaves_out_a_fixture_whose_follow_up_calls_a_stubbed_method() {
    let stubbed = "[crates.dart]\nstub_methods = [\"unregister_backend\"]";
    let files = generate_with("dart", "drive", FOLLOW_UP, stubbed);
    let rendered = files
        .iter()
        .filter(|file| file.content.contains("unregisterBackend"))
        .count();
    assert_eq!(rendered, 0);
}

#[test]
fn kotlin_passes_the_same_objects_to_every_repeated_call() {
    run_kotlin("kotlin", "twice", REPEAT, "testReusesObjects", REPEAT_CALLS);
}

#[test]
fn kotlin_runs_the_follow_up_calls_in_order() {
    run_kotlin("kotlin", "drive", FOLLOW_UP, "testDrivesBackend", FOLLOW_UP_CALLS);
}

#[test]
fn kotlin_android_passes_the_same_objects_to_every_repeated_call() {
    run_kotlin("kotlin_android", "twice", REPEAT, "testReusesObjects", REPEAT_CALLS);
}

#[test]
fn kotlin_android_runs_the_follow_up_calls_in_order() {
    run_kotlin(
        "kotlin_android",
        "drive",
        FOLLOW_UP,
        "testDrivesBackend",
        FOLLOW_UP_CALLS,
    );
}

#[test]
fn dart_passes_the_same_objects_to_every_repeated_call() {
    run_dart("twice", REPEAT, REPEAT_CALLS);
}

#[test]
fn dart_runs_the_follow_up_calls_in_order() {
    run_dart("drive", FOLLOW_UP, FOLLOW_UP_CALLS);
}
