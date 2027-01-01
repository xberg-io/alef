//! A fixture's declared `error` message is asserted by the generated test (#1547, #1549). The
//! tests are compiled and run against stand-ins for the test framework and the binding.

use alef::core::config::NewAlefConfig;
use alef::core::ir::{MethodDef, TypeDef, TypeRef};
use std::path::Path;
use std::process::Command;

const MESSAGE: &str = "Plugin name 'fixture renderer' cannot contain whitespace";

fn generate(language: &str, call: &str, extra: &str, fixture: &str, types: &[TypeDef]) -> Vec<(String, String)> {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures").join("errors");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("fixture.json"), fixture).expect("fixture");
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.kotlin_android]
package = "dev.sample"

[crates.kotlin]
package = "dev.sample"
{extra}

[crates.e2e]
fixtures = '{}'
output = "e2e"

[crates.e2e.call]
{call}
"#,
        directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(&resolved, &e2e, Some(&[language.to_string()]), types, &[], &[], &[])
        .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    files
        .into_iter()
        .map(|file| {
            (
                file.path.file_name().unwrap().to_string_lossy().into_owned(),
                file.content,
            )
        })
        .collect()
}

fn source(files: &[(String, String)], name: &str) -> String {
    files
        .iter()
        .find(|(file, _)| file == name)
        .unwrap_or_else(|| {
            panic!(
                "no {name} in {:?}",
                files.iter().map(|(file, _)| file).collect::<Vec<_>>()
            )
        })
        .1
        .clone()
}

fn toolchain_available(command: &str, argument: &str, require: &str) -> bool {
    let available = Command::new(command)
        .arg(argument)
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        available || std::env::var_os(require).is_none(),
        "{require} is set but {command} is unavailable"
    );
    available
}

fn run(directory: &Path, command: &str, arguments: &[&str], source: &str) -> std::process::Output {
    Command::new(command)
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap_or_else(|error| panic!("run {command} for\n{source}: {error}"))
}

fn assert_success(output: &std::process::Output, source: &str) {
    assert!(
        output.status.success(),
        "{}\n{}\n{source}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

const KOTLIN_STUBS: &str = r#"package kotlin.test
inline fun <reified T : Throwable> assertFailsWith(block: () -> Unit): T {
    try {
        block()
    } catch (failure: Throwable) {
        if (failure is T) return failure
        throw failure
    }
    throw AssertionError("nothing was thrown")
}
fun assertTrue(value: Boolean, message: String? = null) { if (!value) throw AssertionError(message) }
fun assertFalse(value: Boolean, message: String? = null) = assertTrue(!value, message)
fun assertEquals(expected: Any?, actual: Any?, message: String? = null) = assertTrue(expected == actual, message)
"#;

fn run_kotlin(language: &str) {
    let call = "function = \"register\"\nreturns_void = true\n[[crates.e2e.call.args]]\nname = \"name\"\n\
                field = \"input.name\"\ntype = \"string\"";
    let render = |assertion: String| {
        let fixture = format!(
            r#"{{"id":"rejects_name","description":"the name is rejected","input":{{"name":"x"}},
              "assertions":[{assertion}]}}"#
        );
        source(&generate(language, call, "", &fixture, &[]), "ErrorsTest.kt")
    };
    let declared = render(format!(r#"{{"type":"error","value":"{MESSAGE}"}}"#));
    let bare = render(r#"{"type":"error"}"#.to_string());
    assert!(
        declared.contains("val thrown = assertFailsWith<Exception>"),
        "{declared}"
    );
    assert!(!bare.contains("val thrown"), "{bare}");
    if !toolchain_available("kotlinc", "-version", "ALEF_REQUIRE_KOTLIN") {
        return;
    }

    for (generated, rejects_other_messages) in [(declared, true), (bare, false)] {
        let directory = tempfile::tempdir().expect("tempdir");
        let suspend = if language == "kotlin_android" { "suspend " } else { "" };
        let binding = format!(
            "package dev.sample\nobject Sample {{\n    var message = \"\"\n    \
             {suspend}fun register(name: String) {{ throw IllegalStateException(message) }}\n}}\n"
        );
        let probe = "import dev.sample.Sample\nfun main(arguments: Array<String>) {\n    \
                     Sample.message = arguments[0]\n    dev.sample.e2e.ErrorsTest().testRejectsName()\n}\n";
        let coroutines = "package kotlinx.coroutines\nimport kotlin.coroutines.*\n\
                          fun <T> runBlocking(block: suspend () -> T): T {\n    var outcome: Result<T>? = null\n    \
                          block.startCoroutine(Continuation(EmptyCoroutineContext) { outcome = it })\n    \
                          return outcome!!.getOrThrow()\n}\n";
        let compiled = generated.replace("System.loadLibrary(\"sample_jni\")", "Unit");
        let mut sources = vec![
            ("Generated.kt", compiled.as_str()),
            ("Binding.kt", binding.as_str()),
            ("Probe.kt", probe),
            ("KotlinTest.kt", KOTLIN_STUBS),
            ("Junit.kt", "package org.junit.jupiter.api\nannotation class Test\n"),
        ];
        if language == "kotlin_android" {
            sources.push(("Coroutines.kt", coroutines));
        }
        let mut arguments = vec!["-Xallow-kotlin-package", "-include-runtime", "-d", "probe.jar"];
        for (path, content) in &sources {
            std::fs::write(directory.path().join(path), content).expect("source");
            arguments.push(path);
        }
        assert_success(&run(directory.path(), "kotlinc", &arguments, &generated), &generated);
        let probe_with = |message: &str| {
            run(
                directory.path(),
                "java",
                &["-cp", "probe.jar", "ProbeKt", message],
                &generated,
            )
        };
        assert_success(&probe_with(MESSAGE), &generated);
        assert_eq!(
            probe_with("an unrelated failure").status.success(),
            !rejects_other_messages,
            "{generated}"
        );
    }
}

#[test]
fn kotlin_asserts_the_declared_error_message() {
    run_kotlin("kotlin");
}

#[test]
fn kotlin_android_asserts_the_declared_error_message() {
    run_kotlin("kotlin_android");
}

fn renderer_trait() -> TypeDef {
    TypeDef {
        name: "Renderer".to_string(),
        rust_path: "sample::Renderer".to_string(),
        is_trait: true,
        methods: vec![MethodDef {
            name: "render".to_string(),
            return_type: TypeRef::String,
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    }
}

#[test]
fn csharp_registration_error_calls_the_bridge_and_asserts_its_exception() {
    let call = "function = \"register_renderer\"\nreturns_void = true\nreturns_result = true\n\
                async = true\n[[crates.e2e.call.args]]\nname = \"backend\"\nfield = \"input.backend\"\n\
                type = \"test_backend\"\ntrait = \"Renderer\"";
    let bridge = "\n[[crates.trait_bridges]]\ntrait_name = \"Renderer\"\nsuper_trait = \"Plugin\"\n\
                  register_fn = \"register_renderer\"\nunregister_fn = \"unregister_renderer\"";
    let fixture = format!(
        r#"{{"id":"rejects_name","description":"the name is rejected",
          "input":{{"backend":{{"name":"fixture renderer"}}}},
          "assertions":[{{"type":"error","value":"{MESSAGE}"}}]}}"#
    );
    let files = generate("csharp", call, bridge, &fixture, &[renderer_trait()]);
    let generated = source(&files, "ErrorsTests.cs");
    assert!(
        generated.contains("Assert.ThrowsAny<InvalidOperationException>"),
        "{generated}"
    );
    if !toolchain_available("dotnet", "--version", "ALEF_REQUIRE_DOTNET") {
        return;
    }

    let usings: Vec<&str> = generated
        .lines()
        .filter_map(|line| line.strip_prefix("using "))
        .filter_map(|line| line.strip_suffix(';'))
        .filter(|name| !name.starts_with("System") && !name.contains(['=', ' ']) && *name != "Xunit")
        .collect();
    let declarations: String = usings
        .iter()
        .map(|name| format!("namespace {name} {{ internal static class Marker {{ }} }}\n"))
        .collect();
    let namespace = usings.first().expect("the binding namespace is imported");
    let stubs = format!(
        r#"using System;
{declarations}
namespace Xunit {{
    [AttributeUsage(AttributeTargets.All)] public sealed class FactAttribute : Attribute {{ public string? Skip {{ get; set; }} }}
    public static class Assert {{
        public static T ThrowsAny<T>(Action action) where T : Exception {{
            try {{ action(); }} catch (T failure) {{ return failure; }}
            throw new Exception("nothing was thrown");
        }}
        public static void True(bool condition, string message) {{ if (!condition) throw new Exception(message); }}
    }}
}}
namespace {namespace} {{
    public interface IRenderer {{ string Name {{ get; }} string Version {{ get; }} string Render {{ get; }} }}
    public static class RendererBridge {{
        public static IntPtr Register(IRenderer impl) {{
            var message = Environment.GetEnvironmentVariable("FAILURE")!;
            throw new InvalidOperationException($"Failed to register {{impl.Name}}: {{message}}");
        }}
    }}
    public static class SampleConverter {{
        public static void UnregisterRenderer(string name) => throw new InvalidOperationException("not registered");
    }}
}}
"#
    );
    let class = generated
        .lines()
        .find_map(|line| line.trim_start().strip_prefix("public class "))
        .expect("test class")
        .trim();
    let test_namespace = generated
        .lines()
        .find_map(|line| line.strip_prefix("namespace "))
        .expect("test namespace")
        .trim_end_matches([';', ' ', '{']);
    let program = format!("new {test_namespace}.{class}().Test_RejectsName();\n");
    let project = "<Project Sdk=\"Microsoft.NET.Sdk\">\n  <PropertyGroup><OutputType>Exe</OutputType>\
                   <TargetFramework>net10.0</TargetFramework><RollForward>Major</RollForward><Nullable>enable</Nullable>\
                   <ImplicitUsings>enable</ImplicitUsings></PropertyGroup>\n</Project>\n";
    let directory = tempfile::tempdir().expect("tempdir");
    for (path, content) in [
        ("Probe.csproj", project),
        ("Generated.cs", generated.as_str()),
        ("Stubs.cs", stubs.as_str()),
        ("Program.cs", program.as_str()),
    ] {
        std::fs::write(directory.path().join(path), content).expect("source");
    }
    assert_success(
        &run(directory.path(), "dotnet", &["build", "-o", "out"], &generated),
        &generated,
    );
    let probe_with = |message: &str| {
        Command::new("dotnet")
            .arg("out/Probe.dll")
            .env("FAILURE", message)
            .current_dir(directory.path())
            .output()
            .expect("run probe")
    };
    assert_success(&probe_with(MESSAGE), &generated);
    assert!(!probe_with("an unrelated failure").status.success(), "{generated}");
}
