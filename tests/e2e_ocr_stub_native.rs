//! The generated e2e suite of a fixture whose authored OCR stub an extraction call has to reach
//! (#1403), compiled and run against the real bindings of one core crate. The suite passes when
//! the call asks the backend, fails when it does not, and unregisters the stub either way.

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;
#[path = "support/kotlin_bridge_runtime.rs"]
mod kotlin_bridge_runtime;

use alef::backends::csharp::CsharpBackend;
use alef::backends::go::GoBackend;
use alef::backends::java::JavaBackend;
use alef::backends::jni::JniBackend;
use alef::backends::kotlin::KotlinBackend;
use alef::core::backend::Backend;
use alef::core::config::e2e::E2eConfig;
use alef::core::config::{KotlinFfiStyle, KotlinTarget};
use alef::core::config::{Language, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use ffi_cancel::write;
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = include_str!("fixtures/ocr_stub/core.rs.txt");
const CONFIG: &str = r#"
[crates.go]
module = "example.com/sample"

[[crates.trait_bridges]]
trait_name = "OcrBackend"
super_trait = "Plugin"
register_fn = "register_backend"
unregister_fn = "unregister_backend"
registry_getter = "sample_core::registry"
"#;

const RECEIPT: &str = "receipt from the stub";

fn fixture(extract: &str) -> String {
    format!(
        r#"{{"id":"invokes_backend","description":"the registered backend is called","call":"register_backend",
  "input":{{"backend":{{"name":"test-backend","supports_language":true,
    "process_image":{{"content":"{RECEIPT}","page_count":1}}}}}},
  "follow_up":[{{"call":"{extract}","input":{{"path":"page.png"}},
    "assertions":[{{"type":"equals","value":"{RECEIPT}"}}]}}]}}"#
    )
}

/// A read-only call that lists what a `setup` call registered, with the `cleanup` that undoes it
/// (#1554).
fn listing_fixture(expected: &str) -> String {
    format!(
        r#"{{"id":"lists_backend","description":"the registered backend is listed","call":"list_backends",
  "setup":[{{"call":"register_backend",
    "input":{{"backend":{{"name":"test-backend","supports_language":true}}}},
    "cleanup":{{"call":"unregister_backend","input":{{"name":"test-backend"}}}}}}],
  "assertions":[{{"type":"equals","value":"{expected}"}}]}}"#
    )
}

fn e2e_config(fixtures: &Path) -> E2eConfig {
    let call = |name: &str| {
        format!(
            r#"
[calls.{name}]
function = "{name}"
result_var = "result"
result_is_simple = true
returns_result = true
[[calls.{name}.args]]
name = "path"
field = "input.path"
type = "string"
[calls.{name}.overrides.go]
result_is_pointer = false
"#
        )
    };
    toml::from_str(&format!(
        r#"
fixtures = '{}'
output = "e2e"

[call]
function = "extract_file"
module = "sample"

[calls.register_backend]
function = "register_backend"
returns_void = true
returns_result = true
[[calls.register_backend.args]]
name = "backend"
field = "input.backend"
type = "test_backend"
trait = "OcrBackend"

[calls.list_backends]
function = "list_backends"
result_var = "result"
result_is_simple = true
returns_result = true
[calls.list_backends.overrides.go]
result_is_pointer = false

[calls.unregister_backend]
function = "unregister_backend"
returns_void = true
returns_result = true
[[calls.unregister_backend.args]]
name = "name"
field = "input.name"
type = "string"
[packages.csharp]
path = "../../packages/csharp/Sample/Sample.csproj"
{}{}"#,
        fixtures.display(),
        call("extract_file"),
        call("read_plain"),
    ))
    .expect("e2e config")
}

/// Write the files the scaffold gives the `language` package, its build manifest among them.
fn scaffold(suite: &Suite, language: Language) {
    for file in alef::scaffold::scaffold(&suite.api, &suite.config, &[language]).expect("scaffolds") {
        write(&suite.root.path().join(&file.path), &file.content);
    }
}

struct Suite {
    root: tempfile::TempDir,
    api: ApiSurface,
    config: ResolvedCrateConfig,
    library: PathBuf,
}

/// The registry functions the JNI shims call; the C ABI reaches the registry through
/// `registry_getter` instead.
const REGISTRY_FUNCTIONS: &str = r#"
pub fn register_backend(backend: std::sync::Arc<dyn OcrBackend>) -> Result<(), OcrError> {
    registry().write().register(backend)
}

pub fn unregister_backend(name: &str) -> Result<(), OcrError> {
    registry().write().remove(name)
}
"#;

/// The core crate and its built FFI library.
fn native() -> Suite {
    native_with("")
}

/// [`native`], with `extra` appended to the core crate.
fn native_with(extra: &str) -> Suite {
    native_core(&format!("{CORE}{extra}"))
}

/// [`native`] over `core` in place of [`CORE`].
fn native_core(core: &str) -> Suite {
    let root = tempfile::tempdir().expect("native fixture");
    let (mut api, mut config) = ffi_cancel::prepare_with(root.path(), core, CONFIG);
    // The e2e projects name the package after this version.
    config.workspace_root = Some(root.path().to_path_buf());
    config.version_from = "crates/sample-core/Cargo.toml".to_string();
    config.error_type = Some("OcrError".to_string());
    config.languages.push(Language::Go);
    config.package_metadata.get_or_insert_default().repository = Some("https://example.com/sample".to_string());
    config.package_metadata.get_or_insert_default().authors = vec!["Sample Authors".to_string()];
    api.types
        .retain(|typ| !["Lock", "Registry"].contains(&typ.name.as_str()));
    let hidden = ["registry", "register_backend", "unregister_backend"];
    api.functions
        .retain(|function| !hidden.contains(&function.name.as_str()));
    let built = ffi_cancel::build_library(root.path(), &api, &config);
    let linked = format!(
        "{}sample_ffi{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let library = built.with_file_name(linked);
    std::fs::copy(&built, &library).expect("library copy");
    Suite {
        root,
        api,
        config,
        library,
    }
}

impl Suite {
    /// Write the e2e project of `language` for the fixture that calls `extract`.
    fn generate(&self, language: &str, fixture: &str) -> PathBuf {
        let root = self.root.path();
        let fixtures = root.join("fixtures");
        write(&fixtures.join("contract/receipt.json"), fixture);
        let project = root.join("e2e").join(language);
        let _ = std::fs::remove_dir_all(&project);
        let (files, error) = alef::e2e::generate_e2e(
            &self.config,
            &e2e_config(&fixtures),
            Some(&[language.to_string()]),
            &self.api.types,
            &self.api.enums,
            &self.api.functions,
            &self.api.errors,
        )
        .expect("generation succeeds");
        assert!(error.is_none(), "{language}: {error:?}");
        for file in files {
            write(&root.join(&file.path), &file.content);
        }
        project
    }

    /// Run `command` for both fixtures: the one reaching the backend passes, the other fails on
    /// the missing receipt, and both unregister the stub.
    fn check(&self, language: &str, command: impl Fn(&Path) -> Command) {
        for (extract, passes) in [("extract_file", true), ("read_plain", false)] {
            let project = self.generate(language, &fixture(extract));
            let log = self.root.path().join(format!("{language}-{extract}.log"));
            let output = command(&project).env("OCR_STUB_LOG", &log).output().expect("spawns");
            let report = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(output.status.success(), passes, "{language} {extract}\n{report}");
            if !passes {
                assert!(report.contains("plain text"), "{language} {extract}\n{report}");
            }
            let log = std::fs::read_to_string(&log).expect("the core logged the registry calls");
            assert_eq!(
                log, "register test-backend\nunregister test-backend\n",
                "{language} {extract}\n{report}"
            );
        }
    }

    /// Run `command` for a listing that matches and one naming a similarly prefixed backend,
    /// which fails. The `cleanup` call and the stub's own teardown unregister after both.
    fn check_setup_and_cleanup(&self, language: &str, command: impl Fn(&Path) -> Command) {
        for (expected, passes) in [("test-backend:xx", true), ("test-backend-2:xx", false)] {
            let project = self.generate(language, &listing_fixture(expected));
            let log = self.root.path().join(format!("{language}-{passes}.log"));
            let output = command(&project).env("OCR_STUB_LOG", &log).output().expect("spawns");
            let report = format!(
                "{}{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            assert_eq!(output.status.success(), passes, "{language} {expected}\n{report}");
            let log = std::fs::read_to_string(&log).expect("the core logged the registry calls");
            assert_eq!(
                log, "register test-backend\nunregister test-backend\nunregister test-backend\n",
                "{language} {expected}\n{report}"
            );
        }
    }

    fn library_directory(&self) -> &Path {
        self.library.parent().expect("library directory")
    }
}

#[test]
#[ignore = "requires Cargo FFI dependencies and Go"]
fn generated_go_suite_reaches_the_authored_stub() {
    let suite = native();
    let root = suite.root.path();
    let mut package = None;
    for file in GoBackend
        .generate_bindings(&suite.api, &suite.config)
        .expect("bindings")
    {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.ends_with("trait_bridges.go") {
            package = path.parent().map(Path::to_path_buf);
        }
    }
    let package = package.expect("Go trait bridge");
    for entry in std::fs::read_dir(root.join("crates/sample-core-ffi/include")).expect("include directory") {
        let entry = entry.expect("header");
        let content = std::fs::read_to_string(entry.path()).expect("header");
        write(&package.join("include").join(entry.file_name()), &content);
    }
    if !package.join("go.mod").exists() {
        write(&package.join("go.mod"), "module example.com/sample\n\ngo 1.26\n");
    }
    let libraries = suite.library_directory().display().to_string();
    let go = |project: &Path| {
        let mut command = alef::core::tool_command("go");
        command
            .args(["test", "-mod=mod", "-count=1", "./..."])
            .current_dir(project)
            .env("GOWORK", "off")
            .env("GOFLAGS", "-mod=mod")
            .env("CGO_LDFLAGS", format!("-L{libraries} -Wl,-rpath,{libraries}"));
        command
    };
    suite.check("go", go);
    suite.check_setup_and_cleanup("go", go);
}

/// Generate the Java package and build the jar the JVM e2e projects depend on.
fn java_binding(suite: &Suite) {
    let root = suite.root.path();
    let mut files = JavaBackend
        .generate_bindings(&suite.api, &suite.config)
        .expect("bindings");
    files.extend(
        JavaBackend
            .generate_public_api(&suite.api, &suite.config)
            .expect("facade"),
    );
    scaffold(suite, Language::Java);
    for file in files {
        write(&root.join(&file.path), &file.content);
    }
    // The e2e project depends on the built jar of the binding.
    ffi_cancel::run(
        alef::core::tool_command("mvn")
            .args([
                "--batch-mode",
                "--quiet",
                "package",
                "-DskipTests",
                "-Dcheckstyle.skip",
                "-Denforcer.skip",
            ])
            .current_dir(root.join("packages/java")),
    );
}

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25 and Maven"]
fn generated_java_suite_reaches_the_authored_stub() {
    let suite = native();
    java_binding(&suite);
    let library = suite.library.display().to_string();
    suite.check("java", |project| {
        let mut command = alef::core::tool_command("mvn");
        command
            .args(["--batch-mode", "--quiet", "test"])
            .arg(format!("-Dsample_ffi.library.path={library}"))
            .current_dir(project);
        command
    });
}

/// JUnit, `kotlin.test` and coroutines reduced to what the binding and the generated class call.
const KOTLIN_STAND_INS: &[(&str, &str)] = &[
    ("Junit.kt", "package org.junit.jupiter.api\n\nannotation class Test\n"),
    (
        "Assertions.kt",
        r#"package kotlin.test

fun assertEquals(expected: Any?, actual: Any?, message: String = "") {
    if (expected != actual) throw AssertionError("expected $expected, got $actual")
}

fun assertTrue(condition: Boolean, message: String = "") {
    if (!condition) throw AssertionError(message)
}

fun assertFalse(condition: Boolean, message: String = "") = assertTrue(!condition, message)

fun assertFailsWith(block: () -> Unit) = assertTrue(runCatching(block).isFailure)
"#,
    ),
    (
        "Coroutines.kt",
        r#"package kotlinx.coroutines

object Dispatchers {
    val IO = Any()
}

suspend fun <T> withContext(context: Any, block: suspend () -> T): T = block()
"#,
    ),
];

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25, Maven and kotlinc"]
fn generated_kotlin_suite_reaches_the_authored_stub() {
    let mut suite = native();
    // The shared fixture configures Kotlin/Native, which wraps no Java binding.
    suite.config.kotlin.as_mut().expect("kotlin config").target = KotlinTarget::Jvm;
    let root = suite.root.path();
    java_binding(&suite);
    let mut binding = Vec::new();
    for file in KotlinBackend
        .generate_bindings(&suite.api, &suite.config)
        .expect("bindings")
    {
        let path = root.join(&file.path);
        write(&path, &file.content);
        if path.extension().is_some_and(|extension| extension == "kt") {
            binding.push(path);
        }
    }
    assert!(!binding.is_empty(), "no Kotlin binding sources");
    let java = root.join("packages/java");
    let dependencies = root.join("classpath.txt");
    ffi_cancel::run(
        alef::core::tool_command("mvn")
            .args(["--batch-mode", "--quiet", "dependency:build-classpath"])
            .arg(format!("-Dmdep.outputFile={}", dependencies.display()))
            .current_dir(&java),
    );
    let separator = if cfg!(windows) { ";" } else { ":" };
    let classpath = [
        std::fs::read_to_string(&dependencies).expect("classpath"),
        java.join("target/classes").display().to_string(),
    ]
    .join(separator);
    let stand_ins: Vec<PathBuf> = KOTLIN_STAND_INS
        .iter()
        .map(|(name, content)| {
            let path = root.join("stand-ins").join(name);
            write(&path, content);
            path
        })
        .collect();
    let library = suite.library.display().to_string();
    suite.check("kotlin", |project| {
        let sources = |directory: &str, extension: &str| -> Vec<PathBuf> {
            let mut pending = vec![project.join(directory)];
            let mut found = Vec::new();
            while let Some(directory) = pending.pop() {
                for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
                    if entry.path().is_dir() {
                        pending.push(entry.path());
                    } else if entry.path().extension().is_some_and(|found| found == extension) {
                        found.push(entry.path());
                    }
                }
            }
            found
        };
        let stubs = sources("src/test/java", "java");
        let tests = sources("src/test/kotlin", "kt");
        assert!(
            !stubs.is_empty() && !tests.is_empty(),
            "no Kotlin sources under {project:?}"
        );
        let classes = project.join("classes");
        ffi_cancel::run(
            alef::core::tool_command("javac")
                .args(["-cp", &classpath, "-d"])
                .arg(&classes)
                .args(&stubs),
        );
        let classpath = [classpath.clone(), classes.display().to_string()].join(separator);
        let package = std::fs::read_to_string(&tests[0])
            .expect("test source")
            .lines()
            .find_map(|line| line.strip_prefix("package "))
            .expect("package clause")
            .to_string();
        write(
            &project.join("Probe.kt"),
            &format!("fun main() {{\n    {package}.ContractTest().testInvokesBackend()\n}}\n"),
        );
        let jar = project.join("probe.jar");
        ffi_cancel::run(
            alef::core::tool_command("kotlinc")
                .args(&binding)
                .args(&tests)
                .arg(project.join("Probe.kt"))
                .args(&stand_ins)
                .args([
                    "-Xallow-kotlin-package",
                    "-jvm-target",
                    "21",
                    "-include-runtime",
                    "-cp",
                    &classpath,
                    "-d",
                ])
                .arg(&jar),
        );
        let mut command = alef::core::tool_command("java");
        command
            .arg(format!("-Dsample_ffi.library.path={library}"))
            .args(["--enable-native-access=ALL-UNNAMED", "-cp"])
            .arg([jar.display().to_string(), classpath].join(separator))
            .arg("ProbeKt")
            .current_dir(project);
        command
    });
}

/// The Maven dependencies of the JNI-mode Kotlin binding and its generated suite.
const JNI_POM: &str = r#"<project xmlns="http://maven.apache.org/POM/4.0.0">
  <modelVersion>4.0.0</modelVersion>
  <groupId>sample</groupId>
  <artifactId>classpath</artifactId>
  <version>1</version>
  <dependencies>
    <dependency><groupId>com.fasterxml.jackson.core</groupId><artifactId>jackson-databind</artifactId><version>JACKSON</version></dependency>
    <dependency><groupId>com.fasterxml.jackson.datatype</groupId><artifactId>jackson-datatype-jdk8</artifactId><version>JACKSON</version></dependency>
    <dependency><groupId>com.fasterxml.jackson.module</groupId><artifactId>jackson-module-kotlin</artifactId><version>JACKSON</version></dependency>
    <dependency><groupId>org.jetbrains.kotlinx</groupId><artifactId>kotlinx-coroutines-core-jvm</artifactId><version>COROUTINES</version></dependency>
  </dependencies>
</project>
"#;

#[test]
#[ignore = "requires Cargo JNI dependencies, a JDK 25, Maven and kotlinc"]
fn generated_kotlin_jni_suite_reaches_the_authored_stub() {
    let mut suite = native_with(REGISTRY_FUNCTIONS);
    let kotlin = suite.config.kotlin.as_mut().expect("kotlin config");
    kotlin.target = KotlinTarget::Jvm;
    kotlin.ffi_style = KotlinFfiStyle::Jni;
    suite.config.languages.push(Language::Jni);
    let root = suite.root.path();
    scaffold(&suite, Language::Jni);
    for file in JniBackend
        .generate_bindings(&suite.api, &suite.config)
        .expect("JNI shims")
    {
        write(&root.join(&file.path), &file.content);
    }
    let crate_dir = root.join("crates/sample-core-jni");
    let manifest = crate_dir.join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("JNI manifest");
    write(&manifest, &format!("{content}\n[workspace]\n"));
    ffi_cancel::run(
        Command::new("cargo")
            .arg("build")
            .current_dir(&crate_dir)
            .env("CARGO_TARGET_DIR", crate_dir.join("target"))
            .env("CARGO_INCREMENTAL", "0")
            .env("RUSTC_WRAPPER", ""),
    );
    let libraries = crate_dir.join("target/debug");

    let binding: Vec<PathBuf> = KotlinBackend
        .generate_bindings(&suite.api, &suite.config)
        .expect("bindings")
        .into_iter()
        .map(|file| {
            let path = root.join(&file.path);
            write(&path, &file.content);
            path
        })
        .filter(|path| path.extension().is_some_and(|extension| extension == "kt"))
        .collect();

    let maven = root.join("maven");
    write(
        &maven.join("pom.xml"),
        &JNI_POM
            .replace("JACKSON", alef::core::template_versions::maven::JACKSON)
            .replace(
                "COROUTINES",
                alef::core::template_versions::maven::KOTLINX_COROUTINES_CORE,
            ),
    );
    let dependencies = root.join("classpath.txt");
    ffi_cancel::run(
        alef::core::tool_command("mvn")
            .args(["--batch-mode", "--quiet", "dependency:build-classpath"])
            .arg(format!("-Dmdep.outputFile={}", dependencies.display()))
            .current_dir(&maven),
    );
    let classpath = std::fs::read_to_string(&dependencies).expect("classpath");
    let stand_ins: Vec<PathBuf> = KOTLIN_STAND_INS
        .iter()
        .filter(|(name, _)| *name != "Coroutines.kt")
        .map(|(name, content)| {
            let path = root.join("stand-ins").join(name);
            write(&path, content);
            path
        })
        .collect();

    suite.check("kotlin", |project| {
        let tests = files_under(&project.join("src/test/kotlin"), "kt");
        assert!(!tests.is_empty(), "no Kotlin sources under {project:?}");
        let sources = [&binding[..], &stand_ins[..]].concat();
        let jar = kotlin_probe(project, &sources, &tests, &classpath, &[]);
        let property = format!("-Djava.library.path={}", libraries.display());
        jvm(project, &property, &[jar, classpath.clone()])
    });
}

fn files_under(directory: &Path, extension: &str) -> Vec<PathBuf> {
    let mut pending = vec![directory.to_path_buf()];
    let mut found = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory).into_iter().flatten().flatten() {
            if entry.path().is_dir() {
                pending.push(entry.path());
            } else if entry.path().extension().is_some_and(|found| found == extension) {
                found.push(entry.path());
            }
        }
    }
    found.sort();
    found
}

/// A jar that runs the `invokes_backend` test of the generated class in `tests`.
fn kotlin_probe(project: &Path, sources: &[PathBuf], tests: &[PathBuf], classpath: &str, options: &[String]) -> String {
    let package = std::fs::read_to_string(&tests[0])
        .expect("test source")
        .lines()
        .find_map(|line| line.strip_prefix("package "))
        .expect("package clause")
        .to_string();
    write(
        &project.join("Probe.kt"),
        &format!("fun main() {{\n    {package}.ContractTest().testInvokesBackend()\n}}\n"),
    );
    let jar = project.join("probe.jar");
    ffi_cancel::run(
        alef::core::tool_command("kotlinc")
            .args(sources)
            .args(tests)
            .arg(project.join("Probe.kt"))
            .args(options)
            .args([
                "-jvm-target",
                "21",
                "-include-runtime",
                "-Xallow-kotlin-package",
                "-cp",
                classpath,
                "-d",
            ])
            .arg(&jar),
    );
    jar.display().to_string()
}

fn jvm(project: &Path, library_property: &str, classpath: &[String]) -> Command {
    let separator = if cfg!(windows) { ";" } else { ":" };
    let mut command = alef::core::tool_command("java");
    command
        .arg(library_property)
        .args(["--enable-native-access=ALL-UNNAMED", "-cp"])
        .arg(classpath.join(separator))
        .arg("ProbeKt")
        .current_dir(project);
    command
}

/// Rust-defaulted methods of every shape the vtable passes differently. Only `suffix` is called.
const DEFAULTED_METHODS: &str = r#"    fn suffix(&self) -> String {
        String::new()
    }
    fn describe(&self, note: Option<String>, data: Vec<u8>, count: u32, small: u8, big: u64) -> Result<Vec<String>, OcrError> {
        let _ = (note, data, count, small, big);
        Ok(Vec::new())
    }
    fn scale(&self, ratio: f64, factor: f32, flag: bool, offset: i16, total: usize) -> f64 {
        let _ = (factor, flag, offset, total);
        ratio
    }
    fn label(&self) -> Option<String> {
        None
    }
    fn payload(&self) -> Vec<u8> {
        Vec::new()
    }
    fn priority(&self) -> i32 {
        0
    }
    fn weight(&self) -> u32 {
        0
    }
    fn ready(&self) -> bool {
        true
    }
    fn limit(&self, max: Option<u32>) -> Option<u32> {
        max
    }
    fn warm_up(&self) {}
    fn annotate(&self, document: &mut Document) {
        let _ = document;
    }"#;

/// [`CORE`] with [`DEFAULTED_METHODS`]. The receipt must not change, although the core calls
/// `suffix`: a binding that fills the slot for a host which does not implement it fails the call.
fn core_with_defaulted_method() -> String {
    let core = CORE
        .replace(
            "fn supports_language(&self, language: String) -> bool;",
            &format!("fn supports_language(&self, language: String) -> bool;\n{DEFAULTED_METHODS}"),
        )
        .replace(
            "Ok(backend.process_image(path)?.content),",
            "Ok(backend.process_image(path)?.content + &backend.suffix()),",
        );
    assert_eq!(core.matches("suffix").count(), 2, "the core fixture changed shape");
    core
}

/// `kotlin.test`, reduced to what the generated common test calls.
const COMMON_TEST_STAND_INS: &str = r#"package kotlin.test

annotation class Test

annotation class Ignore

fun assertEquals(expected: Any?, actual: Any?) {
    if (expected != actual) throw AssertionError("expected $expected, got $actual")
}
"#;

#[test]
#[ignore = "requires Cargo FFI dependencies, a JDK 25, Maven and kotlinc"]
fn generated_kotlin_multiplatform_suite_reaches_the_authored_stub_on_the_jvm() {
    let mut suite = native_core(&core_with_defaulted_method());
    suite.config.kotlin.as_mut().expect("kotlin config").target = KotlinTarget::Multiplatform;
    let root = suite.root.path();
    java_binding(&suite);
    let binding = kotlin_binding(&suite);
    let jvm_sources: Vec<PathBuf> = binding
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "kt"))
        .filter(|path| !path.to_string_lossy().contains("/nativeMain/"))
        .cloned()
        .collect();
    let dependencies = root.join("classpath.txt");
    ffi_cancel::run(
        alef::core::tool_command("mvn")
            .args(["--batch-mode", "--quiet", "dependency:build-classpath"])
            .arg(format!("-Dmdep.outputFile={}", dependencies.display()))
            .current_dir(root.join("packages/java")),
    );
    let separator = if cfg!(windows) { ";" } else { ":" };
    let classpath = [
        std::fs::read_to_string(&dependencies).expect("classpath"),
        root.join("packages/java/target/classes").display().to_string(),
    ]
    .join(separator);
    let stand_in = root.join("stand-ins/KotlinTest.kt");
    write(&stand_in, COMMON_TEST_STAND_INS);
    // The binding's `suspend` functions use coroutines, which these tests do not call.
    let (name, content) = KOTLIN_STAND_INS
        .iter()
        .find(|(name, _)| *name == "Coroutines.kt")
        .expect("coroutines stand-in");
    let coroutines = root.join("stand-ins").join(name);
    write(&coroutines, content);
    let library = suite.library.display().to_string();
    suite.check("kotlin", |project| {
        let tests = files_under(&project.join("src/commonTest/kotlin"), "kt");
        assert!(!tests.is_empty(), "no common tests under {project:?}");
        let common: Vec<String> = jvm_sources
            .iter()
            .filter(|path| path.to_string_lossy().contains("/commonMain/"))
            .chain(&tests)
            .chain([&stand_in])
            .map(|path| path.display().to_string())
            .collect();
        let options = [
            "-Xmulti-platform".to_string(),
            "-Xexpect-actual-classes".to_string(),
            format!("-Xcommon-sources={}", common.join(",")),
        ];
        let mut sources = jvm_sources.clone();
        sources.extend([stand_in.clone(), coroutines.clone()]);
        let jar = kotlin_probe(project, &sources, &tests, &classpath, &options);
        let property = format!("-Dsample_ffi.library.path={library}");
        jvm(project, &property, &[jar, classpath.clone()])
    });
}

/// The generated Kotlin bindings, written to the suite, without their build files.
fn kotlin_binding(suite: &Suite) -> Vec<PathBuf> {
    let mut sources = Vec::new();
    for file in KotlinBackend
        .generate_bindings(&suite.api, &suite.config)
        .expect("bindings")
    {
        let path = suite.root.path().join(&file.path);
        write(&path, &file.content);
        if path
            .extension()
            .is_some_and(|extension| extension == "kt" || extension == "def")
        {
            sources.push(path);
        }
    }
    sources
}

/// A tool of the Kotlin/Native distribution: from `KOTLIN_NATIVE_HOME` when set, else from `PATH`.
fn native_tool(name: &str) -> Command {
    let mut command = match std::env::var_os("KOTLIN_NATIVE_HOME") {
        Some(home) => Command::new(PathBuf::from(home).join("bin").join(name)),
        None => Command::new(name),
    };
    if let Some(target) = std::env::var_os("KOTLIN_NATIVE_TARGET") {
        command.arg("-target").arg(target);
    }
    command
}

/// Compiles the bindings and the generated tests with the trait stub to a klib, for
/// `KOTLIN_NATIVE_TARGET` or the host. A Linux x86_64 host building for itself also links the
/// tests and runs them; elsewhere nothing is linked or run.
#[test]
#[ignore = "requires Cargo FFI dependencies and a Kotlin/Native distribution"]
fn generated_kotlin_native_suites_compile() {
    let runs_here =
        cfg!(all(target_os = "linux", target_arch = "x86_64")) && std::env::var_os("KOTLIN_NATIVE_TARGET").is_none();
    for (target, test_set) in [
        (KotlinTarget::Native, "nativeTest"),
        (KotlinTarget::Multiplatform, "commonTest"),
    ] {
        let mut suite = native_core(&core_with_defaulted_method());
        suite.config.kotlin.as_mut().expect("kotlin config").target = target;
        let root = suite.root.path();
        let binding = kotlin_binding(&suite);
        // One stub with the defaulted method authored, so its optional interface is compiled.
        let authored = fixture("extract_file").replace(
            r#""supports_language":true,"#,
            r#""supports_language":true,"suffix":"","#,
        );
        let project = suite.generate("kotlin", &authored);
        let tests = files_under(&project.join("src").join(test_set), "kt");
        assert!(!tests.is_empty(), "{target:?}: no tests under {project:?}");
        let test = std::fs::read_to_string(&tests[0]).expect("test source");
        assert!(
            test.contains("OcrBackendBridge.register(") && test.contains("IOcrBackendSuffix"),
            "{test}"
        );
        assert!(!test.contains("@Ignore"), "{test}");

        let definition = binding
            .iter()
            .find(|path| path.extension().is_some_and(|extension| extension == "def"))
            .expect("cinterop definition");
        ffi_cancel::run(
            native_tool("cinterop")
                .arg("-def")
                .arg(definition)
                .arg("-compiler-option")
                .arg(format!("-I{}", root.join("crates/sample-core-ffi/include").display()))
                .arg("-o")
                .arg(root.join("sample"))
                .current_dir(root),
        );
        native_compile(root, &binding, &tests, &["-p", "library"], &root.join("suite"));
        if !runs_here {
            continue;
        }
        let libraries = suite.library_directory().to_path_buf();
        suite.check("kotlin", |project| {
            let tests = files_under(&project.join("src").join(test_set), "kt");
            let program = project.join("suite");
            let linker = format!("-L{} --allow-shlib-undefined", libraries.display());
            let options = ["-generate-test-runner", "-linker-options", &linker];
            native_compile(root, &binding, &tests, &options, &program);
            let mut command = Command::new(program.with_extension("kexe"));
            command.env("LD_LIBRARY_PATH", &libraries);
            command
        });
    }
}

/// Compile the Kotlin of `binding` and `tests` for the native target, against `sample.klib` in `root`.
fn native_compile(root: &Path, binding: &[PathBuf], tests: &[PathBuf], options: &[&str], output: &Path) {
    let (common, native): (Vec<&PathBuf>, Vec<&PathBuf>) = binding
        .iter()
        .filter(|path| path.extension().is_some_and(|extension| extension == "kt"))
        .filter(|path| !path.to_string_lossy().contains("/jvmMain/"))
        .chain(tests)
        .partition(|path| {
            let path = path.to_string_lossy();
            path.contains("/commonMain/") || path.contains("/commonTest/")
        });
    let mut konanc = native_tool("konanc");
    if !common.is_empty() {
        let list: Vec<String> = common.iter().map(|path| path.display().to_string()).collect();
        konanc.args(["-Xmulti-platform", "-Xexpect-actual-classes"]);
        konanc.arg(format!("-Xcommon-sources={}", list.join(",")));
    }
    ffi_cancel::run(
        konanc
            .args(&common)
            .args(&native)
            .arg("-library")
            .arg(root.join("sample.klib"))
            .args(options)
            .arg("-o")
            .arg(output)
            .current_dir(root),
    );
}

#[test]
#[ignore = "requires Cargo FFI dependencies and the .NET SDK"]
fn generated_csharp_suite_reaches_the_authored_stub() {
    let suite = native();
    let root = suite.root.path();
    for file in CsharpBackend
        .generate_bindings(&suite.api, &suite.config)
        .expect("bindings")
    {
        write(&root.join(&file.path), &file.content);
    }
    scaffold(&suite, Language::Csharp);
    // The e2e project copies the native library of its platform out of the package.
    let file_name = suite.library.file_name().expect("library name");
    for rid in ["osx-arm64", "linux-x64", "linux-arm64"] {
        let native = root.join("packages/csharp/Sample/runtimes").join(rid).join("native");
        std::fs::create_dir_all(&native).expect("native directory");
        std::fs::copy(&suite.library, native.join(file_name)).expect("native library");
    }
    let dotnet = |project: &Path| {
        let mut command = alef::core::tool_command("dotnet");
        command.arg("test").current_dir(project);
        command
    };
    suite.check("csharp", dotnet);
    suite.check_setup_and_cleanup("csharp", dotnet);
}
