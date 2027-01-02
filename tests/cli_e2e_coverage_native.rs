//! `alef test --e2e --coverage` then `alef coverage` against a minimal binding package and e2e
//! suite per language, with the real toolchains (#1297). Each package has one function the suite
//! calls and one it does not, so the counts show that the binding was measured and nothing else.
//! The Dart and Swift commands are exercised beside their definitions: `alef test` runs their
//! post-build steps, which need a whole binding crate.

use std::path::Path;
use std::process::Command;

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

fn alef(root: &Path, arguments: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_alef"))
        .current_dir(root)
        .args(arguments)
        .output()
        .expect("run alef");
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{text}");
    text
}

/// The `| language | covered / total |` row after an instrumented run of `suite`.
fn measure(root: &Path, language: &str, extra: &str, suite: &str) -> String {
    write(root, "src/lib.rs", "pub fn run() {}\n");
    write(
        root,
        "alef.toml",
        &format!(
            r#"
[workspace]
languages = ["{language}"]

[[crates]]
name = "lib"
sources = ["src/lib.rs"]
{extra}
[crates.e2e]
fixtures = "fixtures"
output = "e2e"
[crates.e2e.call]
function = "run"

[crates.test.{language}]
precondition = "true"
command = "true"
e2e = "{suite}"
"#
        ),
    );
    alef(root, &["test", "--e2e", "--coverage", "--lang", language]);
    let table = alef(root, &["coverage"]);
    table
        .lines()
        .find(|line| line.starts_with(&format!("| {language} |")))
        .unwrap_or_else(|| panic!("no row for {language}:\n{table}"))
        .to_string()
}

#[test]
#[ignore = "requires Elixir and Erlang with the tools application"]
fn elixir_suite_measures_the_binding_package() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    let project = |module: &str, app: &str, deps: &str| {
        format!(
            "defmodule {module}.MixProject do\n  use Mix.Project\n  \
             def project, do: [app: :{app}, version: \"0.1.0\", deps: [{deps}]]\nend\n"
        )
    };
    write(root, "packages/elixir/mix.exs", &project("Lib", "lib", ""));
    write(
        root,
        "packages/elixir/lib/lib.ex",
        "defmodule Lib do\n  def used, do: 1\n\n  def unused, do: 2\nend\n",
    );
    write(
        root,
        "e2e/elixir/mix.exs",
        &project("Suite", "suite", "{:lib, path: \"../../packages/elixir\"}"),
    );
    write(root, "e2e/elixir/test/test_helper.exs", "ExUnit.start()\n");
    write(
        root,
        "e2e/elixir/test/lib_test.exs",
        "defmodule LibTest do\n  use ExUnit.Case\n\n  test \"used\", do: assert(Lib.used() == 1)\nend\n",
    );

    let row = measure(root, "elixir", "", "false");

    assert!(row.contains("| 1 / 2 |"), "{row}");
}

#[test]
#[ignore = "requires an Android SDK, a JDK, Gradle, Maven and the Google and Central repositories"]
fn kotlin_android_suite_measures_the_binding_sources() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    let sources = "packages/kotlin-android/src/main";
    write(
        root,
        &format!("{sources}/kotlin/dev/lib/Lib.kt"),
        "package dev.lib\n\nobject Lib {\n    fun used(): Int {\n        return Facade.one()\n    }\n\n    \
         fun unused(): Int {\n        return 2\n    }\n}\n",
    );
    write(
        root,
        &format!("{sources}/java/dev/lib/Facade.java"),
        "package dev.lib;\n\npublic final class Facade {\n    public static int one() {\n        return 1;\n    }\n}\n",
    );
    write(
        root,
        "e2e/kotlin_android/settings.gradle.kts",
        "pluginManagement { repositories { google(); mavenCentral(); gradlePluginPortal() } }\n\
         dependencyResolutionManagement { repositories { google(); mavenCentral() } }\n\
         rootProject.name = \"suite\"\n",
    );
    write(
        root,
        "e2e/kotlin_android/build.gradle.kts",
        r#"plugins { id("com.android.library") version "9.4.1" }
android {
    namespace = "dev.lib.e2e"
    compileSdk = 36
    defaultConfig { minSdk = 24 }
    sourceSets { getByName("test") {
        java.srcDir("../../packages/kotlin-android/src/main/java")
        kotlin.srcDir("../../packages/kotlin-android/src/main/kotlin")
    } }
}
dependencies {
    testImplementation(kotlin("test-junit5"))
    testImplementation("org.junit.jupiter:junit-jupiter:6.1.3")
    testImplementation("org.junit.platform:junit-platform-launcher:6.1.3")
}
tasks.withType<Test> { useJUnitPlatform() }
"#,
    );
    write(
        root,
        "e2e/kotlin_android/src/test/kotlin/dev/lib/LibTest.kt",
        "package dev.lib\n\nimport kotlin.test.Test\nimport kotlin.test.assertEquals\n\n\
         class LibTest {\n    @Test\n    fun used() = assertEquals(1, Lib.used())\n}\n",
    );
    let config = "[crates.kotlin_android]\npackage = \"dev.lib\"\n";
    let suite = "cd e2e/kotlin_android && gradle --no-daemon -q test";

    // The second run is up to date as far as Gradle knows, and must still measure.
    let first = measure(root, "kotlin_android", config, suite);
    let second = measure(root, "kotlin_android", config, suite);

    assert_eq!(first, second);
    assert!(first.contains("| 2 / 4 |"), "{first}");
}

/// The Kotlin (JVM) suite tests the binding's jar, not its sources.
#[test]
#[ignore = "requires a JDK, Gradle, Maven and Maven Central"]
fn kotlin_suite_measures_the_binding_jar() {
    let dir = tempfile::tempdir().expect("workspace");
    let root = dir.path();
    let plugin = "plugins { kotlin(\"jvm\") version \"2.5.0\" }\nrepositories { mavenCentral() }\n";
    write(
        root,
        "packages/kotlin/settings.gradle.kts",
        "rootProject.name = \"lib\"\n",
    );
    let versioned = format!("{plugin}version = \"0.1.0\"\n");
    write(root, "packages/kotlin/build.gradle.kts", &versioned);
    write(
        root,
        "packages/kotlin/src/main/kotlin/dev/lib/Lib.kt",
        "package dev.lib\n\nobject Lib {\n    fun used(): Int {\n        return 1\n    }\n\n    \
         fun unused(): Int {\n        return 2\n    }\n}\n",
    );
    write(root, "e2e/kotlin/settings.gradle.kts", "rootProject.name = \"suite\"\n");
    write(
        root,
        "e2e/kotlin/build.gradle.kts",
        &format!(
            "{plugin}dependencies {{\n    testImplementation(files(\"../../packages/kotlin/build/libs/lib-0.1.0.jar\"))\n    \
             testImplementation(kotlin(\"test\"))\n    testImplementation(\"org.junit.jupiter:junit-jupiter:6.1.3\")\n    \
             testRuntimeOnly(\"org.junit.platform:junit-platform-launcher:6.1.3\")\n}}\n\
             tasks.withType<Test> {{ useJUnitPlatform() }}\n"
        ),
    );
    write(
        root,
        "e2e/kotlin/src/test/kotlin/dev/lib/LibTest.kt",
        "package dev.lib\n\nimport kotlin.test.Test\nimport kotlin.test.assertEquals\n\n\
         class LibTest {\n    @Test\n    fun used() = assertEquals(1, Lib.used())\n}\n",
    );

    let row = measure(
        root,
        "kotlin",
        "[crates.kotlin]\npackage = \"dev.lib\"\n",
        "(cd packages/kotlin && gradle --no-daemon -q jar) && cd e2e/kotlin && gradle --no-daemon -q test",
    );

    assert!(row.contains("| 1 / 2 |"), "{row}");
}
