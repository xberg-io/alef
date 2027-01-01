//! The generated e2e suite of a fixture whose authored OCR stub an extraction call has to reach
//! (#1403), compiled and run against the real bindings of one core crate. The suite passes when
//! the call asks the backend, fails when it does not, and unregisters the stub either way.

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::csharp::CsharpBackend;
use alef::backends::go::GoBackend;
use alef::backends::java::JavaBackend;
use alef::backends::kotlin::KotlinBackend;
use alef::core::backend::Backend;
use alef::core::config::KotlinTarget;
use alef::core::config::e2e::E2eConfig;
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

/// The core crate and its built FFI library.
fn native() -> Suite {
    let root = tempfile::tempdir().expect("native fixture");
    let (mut api, mut config) = ffi_cancel::prepare_with(root.path(), CORE, CONFIG);
    // The e2e projects name the package after this version.
    config.workspace_root = Some(root.path().to_path_buf());
    config.version_from = "crates/sample-core/Cargo.toml".to_string();
    config.error_type = Some("OcrError".to_string());
    config.languages.push(Language::Go);
    config.package_metadata.get_or_insert_default().repository = Some("https://example.com/sample".to_string());
    config.package_metadata.get_or_insert_default().authors = vec!["Sample Authors".to_string()];
    api.types
        .retain(|typ| !["Lock", "Registry"].contains(&typ.name.as_str()));
    api.functions.retain(|function| function.name != "registry");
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
