//! Instrumentation that wraps the project's own e2e commands: what to run before and after them and
//! which environment to give them, so that they need no rewriting.

use std::path::{Path, PathBuf};

use anyhow::Context as _;

use super::{coverage_dir, python_package};
use crate::core::config::shell::quote_word;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::template_versions::maven;

/// Raw output of the .NET data collector, one directory per run.
pub(super) const CSHARP_RESULTS: &str = "csharp-results";
/// The XML report JaCoCo writes, converted to `java.lcov` when the reports are collected.
pub(super) const JACOCO_REPORT: &str = "java.jacoco.xml";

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
    if !matches!(
        lang,
        Language::Python | Language::Ruby | Language::Csharp | Language::Java
    ) {
        return Ok(None);
    }
    let base_dir = base_dir
        .canonicalize()
        .with_context(|| format!("failed to resolve {}", base_dir.display()))?;
    let base_dir = plain_path(&base_dir);
    let reports = base_dir.join(coverage_dir(config));
    std::fs::create_dir_all(&reports).with_context(|| format!("failed to create {}", reports.display()))?;

    let prepared = match lang {
        Language::Python => python(config, &reports),
        Language::Ruby => ruby(config, &base_dir, &reports)?,
        Language::Csharp => csharp(&reports)?,
        _ => java(config, &base_dir, &reports),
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
fn java(config: &ResolvedCrateConfig, base_dir: &Path, reports: &Path) -> Instrumentation {
    let tools: PathBuf = reports.join("jacoco");
    let copy = |artifact: &str, classifier: &str| {
        format!(
            "mvn -B -q org.apache.maven.plugins:maven-dependency-plugin:{}:copy \
             -Dartifact=org.jacoco:{artifact}:{}:jar:{classifier} -DoutputDirectory={} -Dmdep.stripVersion=true",
            maven::MAVEN_DEPENDENCY_PLUGIN,
            maven::JACOCO,
            quote_word(&text(&tools)),
        )
    };
    let data = reports.join("java.exec");
    let agent = format!(
        "\"-javaagent:{}=destfile={},includes={}.*\"",
        text(&tools.join("org.jacoco.agent-runtime.jar")),
        text(&data),
        config.java_package(),
    );
    let classes = base_dir.join(config.package_dir(Language::Java)).join("target/classes");
    Instrumentation {
        env: vec![("JAVA_TOOL_OPTIONS", appended("JAVA_TOOL_OPTIONS", agent, " "))],
        before: vec![copy("org.jacoco.agent", "runtime"), copy("org.jacoco.cli", "nodeps")],
        after: vec![format!(
            "java -jar {} report {} --classfiles {} --xml {}",
            quote_word(&text(&tools.join("org.jacoco.cli-nodeps.jar"))),
            quote_word(&text(&data)),
            quote_word(&text(&classes)),
            quote_word(&text(&reports.join(JACOCO_REPORT))),
        )],
    }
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
