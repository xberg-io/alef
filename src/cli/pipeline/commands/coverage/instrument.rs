//! Instrumentation that wraps the project's own e2e commands: what to run before and after them and
//! which environment to give them, so that they need no rewriting.

use std::path::{Path, PathBuf};

use anyhow::Context as _;

use super::{RustGlue, coverage_dir, python_package, rust_glue};
use crate::core::config::shell::quote_word;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::template_versions::maven;

/// Raw output of the .NET data collector, one directory per run.
pub(super) const CSHARP_RESULTS: &str = "csharp-results";
/// The languages measured by JaCoCo, whose XML reports are converted to `<language>.lcov` when the
/// reports are collected.
pub(super) const JACOCO_LANGUAGES: [Language; 3] = [Language::Java, Language::Kotlin, Language::KotlinAndroid];

/// The XML report JaCoCo writes for `lang`.
pub(super) fn jacoco_report(lang: Language) -> String {
    format!("{lang}.jacoco.xml")
}

const RUBY_SCRIPT: &str = "ruby-coverage";
const RUBY_SCRIPT_SOURCE: &str = r##"# frozen_string_literal: true

require 'coverage'
Coverage.start(lines: true)

at_exit do
  root = "#{File.realpath(ENV.fetch('ALEF_COVERAGE_SOURCE'))}/"
  report = Coverage.result.filter_map do |file, data|
    next unless file.start_with?(root)

    lines = data[:lines].each_with_index.filter_map { |hits, index| "DA:#{index + 1},#{hits}\n" if hits }
    "TN:\nSF:#{file}\n#{lines.join}end_of_record\n"
  end
  File.binwrite(ENV.fetch('ALEF_COVERAGE_REPORT'), report.join) unless report.empty?
end
"##;

const RUNSETTINGS: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<RunSettings>
  <DataCollectionRunSettings>
    <DataCollectors>
      <DataCollector friendlyName="XPlat Code Coverage">
        <Configuration><Format>lcov</Format></Configuration>
      </DataCollector>
    </DataCollectors>
  </DataCollectionRunSettings>
</RunSettings>
"#;

/// How to instrument one language's e2e commands.
#[derive(Debug, Default)]
pub struct Instrumentation {
    /// Variables for the e2e commands, each already combined with any inherited value.
    pub env: Vec<(&'static str, String)>,
    /// Commands run ahead of the e2e commands, without `env`.
    pub before: Vec<String>,
    /// Commands run after the e2e commands succeed, without `env`.
    pub after: Vec<String>,
    /// Set for a binding written in Rust: `env` then also applies to the suite's `before` commands,
    /// which build the binding, and this reports the result.
    pub rust_glue: Option<RustGlue>,
}

/// `value` after whatever `name` already holds in this process, so that nothing configured is lost.
fn appended(name: &str, value: String, separator: &str) -> String {
    match std::env::var(name) {
        Ok(inherited) if !inherited.is_empty() => format!("{inherited}{separator}{value}"),
        _ => value,
    }
}

/// `path` without the `\\?\` prefix `canonicalize` adds on Windows, which Ruby, Maven and Java do
/// not accept.
pub(super) fn plain_path(path: &Path) -> PathBuf {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) => match rest.strip_prefix(r"UNC\") {
            Some(share) => PathBuf::from(format!(r"\\{share}")),
            None => PathBuf::from(rest),
        },
        None => path.to_path_buf(),
    }
}

fn text(path: &Path) -> String {
    path.display().to_string()
}

fn write(path: &Path, content: &str) -> anyhow::Result<()> {
    std::fs::write(path, content).with_context(|| format!("failed to write {}", path.display()))
}

/// Prepare the instrumentation for `lang`, or `None` when its e2e commands cannot be wrapped.
pub fn instrumentation(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    lang: Language,
) -> anyhow::Result<Option<Instrumentation>> {
    let rust = super::builds_rust_binding(lang);
    if !rust
        && !matches!(lang, Language::Python | Language::Ruby | Language::Csharp)
        && !JACOCO_LANGUAGES.contains(&lang)
    {
        return Ok(None);
    }
    let base_dir = base_dir
        .canonicalize()
        .with_context(|| format!("failed to resolve {}", base_dir.display()))?;
    let base_dir = plain_path(&base_dir);
    let reports = base_dir.join(coverage_dir(config));
    std::fs::create_dir_all(&reports).with_context(|| format!("failed to create {}", reports.display()))?;

    if rust {
        return rust_glue::instrumentation(config, &base_dir, &reports, lang);
    }
    let prepared = match lang {
        Language::Python => python(config, &reports),
        Language::Ruby => ruby(config, &base_dir, &reports)?,
        Language::Csharp => csharp(&reports)?,
        Language::Java => java(config, &base_dir, &reports),
        _ => kotlin(config, &base_dir, &reports, lang)?,
    };
    Ok(Some(prepared))
}

/// `pytest-cov` through `PYTEST_ADDOPTS`, which pytest splits like a shell does.
fn python(config: &ResolvedCrateConfig, reports: &Path) -> Instrumentation {
    let report = format!("lcov:{}", text(&reports.join("python.lcov")));
    let options = format!(
        "--cov={} --cov-report={}",
        quote_word(&python_package(config)),
        quote_word(&report)
    );
    Instrumentation {
        env: vec![("PYTEST_ADDOPTS", appended("PYTEST_ADDOPTS", options, " "))],
        ..Instrumentation::default()
    }
}

/// Ruby's own `Coverage`, loaded ahead of the suite. It is required by name from `RUBYLIB`, because
/// `RUBYOPT` cannot quote a path.
fn ruby(config: &ResolvedCrateConfig, base_dir: &Path, reports: &Path) -> anyhow::Result<Instrumentation> {
    write(&reports.join(format!("{RUBY_SCRIPT}.rb")), RUBY_SCRIPT_SOURCE)?;
    let path_separator = if cfg!(windows) { ";" } else { ":" };
    Ok(Instrumentation {
        env: vec![
            (
                "ALEF_COVERAGE_SOURCE",
                text(&base_dir.join(config.package_dir(Language::Ruby))),
            ),
            ("ALEF_COVERAGE_REPORT", text(&reports.join("ruby.lcov"))),
            ("RUBYLIB", appended("RUBYLIB", text(reports), path_separator)),
            ("RUBYOPT", appended("RUBYOPT", format!("-r{RUBY_SCRIPT}"), " ")),
        ],
        ..Instrumentation::default()
    })
}

/// The coverlet collector, which the generated test project references. MSBuild reads these
/// variables as the properties `dotnet test` sets from its own options.
fn csharp(reports: &Path) -> anyhow::Result<Instrumentation> {
    let settings = reports.join("csharp.runsettings");
    write(&settings, RUNSETTINGS)?;
    Ok(Instrumentation {
        env: vec![
            ("VSTestSetting", text(&settings)),
            ("VSTestCollect", "XPlat Code Coverage".to_string()),
            ("VSTestResultsDirectory", text(&reports.join(CSHARP_RESULTS))),
        ],
        ..Instrumentation::default()
    })
}

/// The JaCoCo agent in every JVM the suite starts, then its report over the binding's classes.
fn jacoco(reports: &Path, lang: Language, package: &str, classes: &Classes) -> Instrumentation {
    // One directory per language: suites run in parallel and each copies the jars.
    let tools: PathBuf = reports.join("jacoco").join(lang.to_string());
    let copy = |artifact: &str, classifier: &str| {
        format!(
            "mvn -B -q org.apache.maven.plugins:maven-dependency-plugin:{}:copy \
             -Dartifact=org.jacoco:{artifact}:{}:jar:{classifier} -DoutputDirectory={} -Dmdep.stripVersion=true",
            maven::MAVEN_DEPENDENCY_PLUGIN,
            maven::JACOCO,
            quote_word(&text(&tools)),
        )
    };
    let data = reports.join(format!("{lang}.exec"));
    let agent = format!(
        "\"-javaagent:{}=destfile={},includes={package}.*\"",
        text(&tools.join("org.jacoco.agent-runtime.jar")),
        text(&data),
    );
    Instrumentation {
        env: vec![("JAVA_TOOL_OPTIONS", appended("JAVA_TOOL_OPTIONS", agent, " "))],
        before: vec![copy("org.jacoco.agent", "runtime"), copy("org.jacoco.cli", "nodeps")],
        after: vec![{
            let (find, classfiles) = classes.arguments();
            format!(
                "{find}java -jar {} report {} {classfiles} --xml {}",
                quote_word(&text(&tools.join("org.jacoco.cli-nodeps.jar"))),
                quote_word(&text(&data)),
                quote_word(&text(&reports.join(jacoco_report(lang)))),
            )
        }],
        ..Instrumentation::default()
    }
}

/// Where the compiled binding classes of a suite are.
enum Classes {
    /// One directory, of classes or jars.
    At(PathBuf),
    /// The unit-test classes under a Gradle build directory, which the Android plugin spreads over
    /// directories named after its tasks and versions.
    AndroidUnitTests(PathBuf),
}

/// Relative to an Android build directory: Kotlin with the built-in compiler (AGP 9) and with the
/// Kotlin plugin (AGP 8), and Java.
const ANDROID_CLASS_DIRS: [&str; 3] = [
    "intermediates/built_in_kotlinc/debugUnitTest/*/classes",
    "tmp/kotlin-classes/debugUnitTest",
    "intermediates/javac/debugUnitTest/*/classes",
];

impl Classes {
    /// A shell statement to run first, and the `--classfiles` arguments of the report.
    fn arguments(&self) -> (String, String) {
        match self {
            Self::At(dir) => (String::new(), format!("--classfiles {}", quote_word(&text(dir)))),
            Self::AndroidUnitTests(build) => {
                let build = quote_word(&text(build));
                let dirs: Vec<String> = ANDROID_CLASS_DIRS.iter().map(|dir| format!("{build}/{dir}")).collect();
                let find = format!(
                    "set --; for dir in {}; do if [ -d \"$dir\" ]; then set -- \"$@\" --classfiles \"$dir\"; fi; done; ",
                    dirs.join(" ")
                );
                (find, "\"$@\"".to_string())
            }
        }
    }
}

fn java(config: &ResolvedCrateConfig, base_dir: &Path, reports: &Path) -> Instrumentation {
    let classes = base_dir.join(config.package_dir(Language::Java)).join("target/classes");
    jacoco(reports, Language::Java, &config.java_package(), &Classes::At(classes))
}

/// The Kotlin suites run under Gradle. The Kotlin (JVM) project tests the binding jar; the Android
/// one compiles the binding sources into its own unit-test classes.
fn kotlin(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    reports: &Path,
    lang: Language,
) -> anyhow::Result<Instrumentation> {
    let output = config.e2e.as_ref().map_or("e2e", |e2e| e2e.effective_output());
    let build = base_dir.join(output).join(lang.to_string()).join("build");
    // Gradle skips an up-to-date or cached test task, and then no JVM writes coverage data.
    let results = build.join("test-results");
    match std::fs::remove_dir_all(&results) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).with_context(|| format!("failed to remove {}", results.display())),
    }
    let (package, classes) = if lang == Language::KotlinAndroid {
        let package = crate::backends::kotlin_android::naming::kotlin_package(config);
        (package, Classes::AndroidUnitTests(build))
    } else {
        // `build/libs` keeps the jars of earlier versions, so name the one the suite tests.
        let jar = base_dir
            .join(config.package_dir(Language::Kotlin))
            .join("build/libs")
            .join(crate::e2e::codegen::kotlin::binding_jar(config, config.e2e.as_ref()));
        (config.kotlin_package(), Classes::At(jar))
    };
    let mut prepared = jacoco(reports, lang, &package, &classes);
    prepared.env.push((
        "GRADLE_OPTS",
        appended("GRADLE_OPTS", "-Dorg.gradle.caching=false".to_string(), " "),
    ));
    Ok(prepared)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ruby_report_matches_a_source_root_that_is_not_the_real_path() {
        let Some(ruby) = crate::test_support::toolchain::RUBY.open() else {
            return;
        };
        let dir = tempfile::tempdir().expect("tempdir");
        let root = plain_path(&dir.path().canonicalize().expect("canonicalize"));
        std::fs::create_dir(root.join("lib")).expect("create lib");
        write(&root.join("lib/sample.rb"), "SAMPLE = 1\n").expect("write source");
        write(&root.join("script.rb"), RUBY_SCRIPT_SOURCE).expect("write script");
        let report = root.join("ruby.lcov");

        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("lib"), root.join("linked")).expect("link lib");
        let source = root.join(if cfg!(unix) { "linked" } else { "lib/../lib" });

        let status = std::process::Command::new(ruby)
            .args(["-r./script", "-e", "require './lib/sample'"])
            .current_dir(&root)
            .env("ALEF_COVERAGE_SOURCE", source)
            .env("ALEF_COVERAGE_REPORT", &report)
            .status()
            .expect("run ruby");

        assert!(status.success());
        let written = std::fs::read_to_string(report).expect("read report");
        assert!(written.contains("lib/sample.rb\nDA:1,1\n"), "{written}");
    }

    #[test]
    fn verbatim_windows_prefixes_are_removed() {
        let plain = |path: &str| plain_path(Path::new(path)).display().to_string();

        assert_eq!(plain(r"\\?\C:\work\repo"), r"C:\work\repo");
        assert_eq!(plain(r"\\?\UNC\host\share\repo"), r"\\host\share\repo");
        assert_eq!(plain("/work/repo"), "/work/repo");
    }
}
