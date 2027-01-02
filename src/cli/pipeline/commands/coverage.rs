//! Binding coverage from the e2e suites: the instrumented commands, and one lcov report per language.
//!
//! Every suite writes into its crate's directory under [`COVERAGE_DIR`]: `<language>.lcov`, or a
//! format of its own (Go cover profiles, the JaCoCo XML report, the .NET collector's directory) that
//! is turned into `<language>.lcov` here, so that no extra converter is needed.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context as _;

use crate::core::config::{Language, ResolvedCrateConfig, resolve_output_dir};

mod commands;
mod convert;
mod instrument;
mod rust_glue;

use instrument::{CSHARP_RESULTS, JACOCO_LANGUAGES, jacoco_report};
pub use instrument::{Instrumentation, instrumentation};
pub use rust_glue::RustGlue;

/// Where coverage data lands, relative to the workspace root.
pub const COVERAGE_DIR: &str = "target/coverage";

/// Extension of the lcov reports the built-in commands write, which still hold files that are not
/// the binding's.
const BUILT_IN_REPORT: &str = "info";

/// Prefix of the generated wrapper-test sources, which must not count toward the coverage they measure.
const TEST_SOURCE_PREFIX: &str = "alef_wrapper";

/// Vitest's report directory for the WebAssembly package.
const WASM_RESULTS: &str = "wasm-vitest";

/// The gcov notes, data and reports of the Zig test binaries, one directory each.
const ZIG_RESULTS: &str = "zig-gcov";

/// Per-file hit counts by line.
type Files = BTreeMap<String, BTreeMap<u32, u64>>;

/// The directory holding the reports of one crate, so that crates of a workspace stay apart.
fn coverage_dir(config: &ResolvedCrateConfig) -> String {
    format!("{COVERAGE_DIR}/{}", config.name)
}

/// The import name of the Python package the scaffolded `pyproject.toml` builds.
fn python_package(config: &ResolvedCrateConfig) -> String {
    crate::scaffold::naming::python_pip_name(config).replace('-', "_")
}

/// Remove the reports of `lang`, so that a suite writing none cannot pass on an earlier run's data.
pub fn remove_reports(config: &ResolvedCrateConfig, base_dir: &Path, lang: Language) -> anyhow::Result<()> {
    let dir = base_dir.join(coverage_dir(config));
    let report = format!("{lang}.");
    let profile = format!("{lang}-");
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).with_context(|| format!("failed to read {}", dir.display())),
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("failed to read {}", dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let remove = || format!("failed to remove {}", entry.path().display());
        if (name == CSHARP_RESULTS && lang == Language::Csharp)
            || (name == WASM_RESULTS && lang == Language::Wasm)
            || (name == ZIG_RESULTS && lang == Language::Zig)
        {
            std::fs::remove_dir_all(entry.path()).with_context(remove)?;
        } else if name.starts_with(&report) || (name.starts_with(&profile) && name.ends_with(".coverprofile")) {
            std::fs::remove_file(entry.path()).with_context(remove)?;
        }
    }
    Ok(())
}

fn go_package_dir(config: &ResolvedCrateConfig) -> String {
    let dir = resolve_output_dir(config.output_paths.get("go"), &config.name, "packages/go/");
    dir.trim_end_matches('/').to_string()
}

/// Whether `lang`'s binding is a Rust crate that its suite loads natively, so that coverage means
/// building that crate instrumented.
pub fn builds_rust_binding(lang: Language) -> bool {
    matches!(
        lang,
        Language::Node | Language::Php | Language::R | Language::Ffi | Language::C
    )
}

/// The built-in instrumented e2e commands for `lang`, or none when alef has no instrumentation for it.
pub fn default_e2e_coverage(config: &ResolvedCrateConfig, lang: Language) -> Option<Vec<String>> {
    match lang {
        Language::Go => go_e2e_coverage(config),
        Language::Wasm => commands::wasm(config),
        Language::Dart => commands::dart(config),
        Language::Swift => commands::swift(config),
        Language::Elixir => commands::elixir(config),
        Language::Zig => commands::zig(config),
        _ => None,
    }
}

/// `go test` with a cover profile over the binding module.
fn go_e2e_coverage(config: &ResolvedCrateConfig) -> Option<Vec<String>> {
    let e2e = config.e2e.as_ref()?;
    let quote = crate::core::config::shell::quote_word;
    let module = quote(&config.go_module());
    // `-coverprofile` is relative to the directory `go test` runs in.
    let reports = coverage_dir(config);
    let run = |dir: &str, flags: &str, profile: &str| {
        let up = "../".repeat(dir.split('/').filter(|part| !part.is_empty() && *part != ".").count());
        format!(
            "mkdir -p {} && cd {} && go test -count=1 {flags} -coverprofile={}",
            quote(&reports),
            quote(dir),
            quote(&format!("{up}{reports}/{profile}"))
        )
    };
    let mut commands = vec![run(
        &format!("{}/go", e2e.output.trim_end_matches('/')),
        &format!("-coverpkg={module} ./..."),
        "go-e2e.coverprofile",
    )];
    if config.go.as_ref().is_some_and(|go| go.wrapper_tests) {
        commands.push(run(
            &go_package_dir(config),
            "-tags alef_wrapper_tests -coverpkg=. .",
            "go-wrapper.coverprofile",
        ));
    }
    Some(commands)
}

/// Add a Go cover profile to `files`, mapping import paths under `module` to repository paths.
fn read_go_profile(profile: &str, module: &str, package_dir: &str, files: &mut Files) -> anyhow::Result<()> {
    for line in profile
        .lines()
        .filter(|line| !line.starts_with("mode:") && !line.is_empty())
    {
        // `<import path>/<file>:<line>.<column>,<line>.<column> <statements> <count>`
        let parsed = (|| {
            let (location, counts) = line.split_once(' ')?;
            let count: u64 = counts.split_once(' ')?.1.parse().ok()?;
            let (path, range) = location.rsplit_once(':')?;
            let (start, end) = range.split_once(',')?;
            let start: u32 = start.split_once('.')?.0.parse().ok()?;
            let end: u32 = end.split_once('.')?.0.parse().ok()?;
            Some((path, start, end, count))
        })();
        let (path, start, end, count) = parsed.with_context(|| format!("malformed cover profile line `{line}`"))?;
        let Some(relative) = path.strip_prefix(module).and_then(|rest| rest.strip_prefix('/')) else {
            continue;
        };
        if relative
            .rsplit('/')
            .next()
            .is_some_and(|name| name.starts_with(TEST_SOURCE_PREFIX))
        {
            continue;
        }
        let lines = files.entry(format!("{package_dir}/{relative}")).or_default();
        for number in start..=end {
            let hits = lines.entry(number).or_default();
            *hits = (*hits).max(count);
        }
    }
    Ok(())
}

fn read_lcov(report: &str, files: &mut Files) -> anyhow::Result<()> {
    let mut current = None;
    for line in report.lines() {
        if let Some(path) = line.strip_prefix("SF:") {
            current = Some(path.to_string());
        } else if let Some(data) = line.strip_prefix("DA:") {
            let path = current.as_ref().context("lcov `DA` record before any `SF`")?;
            let mut fields = data.split(',');
            let number: u32 = fields.next().unwrap_or_default().parse().context("lcov line number")?;
            let count: u64 = fields.next().unwrap_or_default().parse().context("lcov hit count")?;
            let hits = files.entry(path.clone()).or_default().entry(number).or_default();
            *hits = (*hits).max(count);
        }
    }
    Ok(())
}

fn write_lcov(files: &Files) -> String {
    let mut out = String::new();
    for (path, lines) in files {
        out.push_str(&format!("TN:\nSF:{path}\n"));
        for (line, hits) in lines {
            out.push_str(&format!("DA:{line},{hits}\n"));
        }
        let hit = lines.values().filter(|hits| **hits > 0).count();
        out.push_str(&format!("LF:{}\nLH:{hit}\nend_of_record\n", lines.len()));
    }
    out
}

/// Line coverage of one language's binding package.
#[derive(Debug, PartialEq, Eq)]
pub struct LanguageCoverage {
    pub language: String,
    pub covered: usize,
    pub total: usize,
}

impl LanguageCoverage {
    /// `None` when the report holds no lines, which is not the same as covering none of them.
    pub fn percent(&self) -> Option<f64> {
        (self.total > 0).then(|| self.covered as f64 * 100.0 / self.total as f64)
    }
}

/// The repository path of the binding source JaCoCo knows as `file`, if the binding has one. The
/// Java report keeps every class; the Kotlin ones also hold the tests, which are left out.
fn jvm_source(config: &ResolvedCrateConfig, base_dir: &Path, lang: Language, file: &str) -> Option<String> {
    let project = config.package_dir(lang);
    let found = ["src/main/kotlin", "src/main/java"]
        .into_iter()
        .map(|root| format!("{project}/{root}"))
        .find(|root| base_dir.join(root).join(file).is_file());
    match found {
        Some(root) => Some(format!("{root}/{file}")),
        None => (lang == Language::Java).then(|| format!("{project}/{file}")),
    }
}

/// The lcov report of the Zig binding sources under `sources`, from the gcov reports of every test
/// binary. None when no line ran: the binary that only references the binding lists them all. ~keep
fn zig_lcov(results: &Path, base_dir: &Path, sources: &str) -> anyhow::Result<Option<String>> {
    let read_dir = |dir: &Path| std::fs::read_dir(dir).with_context(|| format!("failed to read {}", dir.display()));
    let mut reports = Vec::new();
    for suite in read_dir(results)? {
        for entry in read_dir(&suite?.path())? {
            let path = entry?.path();
            if path.extension().is_some_and(|extension| extension == "gcov") {
                reports.push(path);
            }
        }
    }
    reports.sort();
    let mut lcov = String::new();
    for path in &reports {
        let report = std::fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
        lcov.push_str(&convert::gcov_to_lcov(&report)?);
    }
    let mut files = Files::new();
    read_lcov(
        &convert::under(&convert::repository_paths(&lcov, base_dir, None), sources),
        &mut files,
    )?;
    let ran = files.values().flat_map(BTreeMap::values).any(|hits| *hits > 0);
    Ok(ran.then(|| write_lcov(&files)))
}

/// Write `<language>.lcov` from the reports that are not lcov under a repository path yet.
fn convert_reports(config: &ResolvedCrateConfig, base_dir: &Path, dir: &Path) -> anyhow::Result<()> {
    let read =
        |path: &Path| std::fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()));
    let write = |name: &str, content: &str| {
        std::fs::write(dir.join(name), content).with_context(|| format!("failed to write {name}"))
    };

    for lang in JACOCO_LANGUAGES {
        let report = dir.join(jacoco_report(lang));
        if report.is_file() {
            let lcov = convert::jacoco_to_lcov(&read(&report)?, |file| jvm_source(config, base_dir, lang, file))?;
            if !lcov.is_empty() {
                write(&format!("{lang}.lcov"), &lcov)?;
            }
        }
    }

    let results = dir.join(CSHARP_RESULTS);
    if results.is_dir() {
        let mut runs = Vec::new();
        for entry in std::fs::read_dir(&results).with_context(|| format!("failed to read {}", results.display()))? {
            let report = entry?.path().join("coverage.info");
            if report.is_file() {
                runs.push(report);
            }
        }
        runs.sort();
        let mut lcov = String::new();
        for report in &runs {
            lcov.push_str(&read(report)?);
        }
        if !lcov.is_empty() {
            write("csharp.lcov", &convert::repository_paths(&lcov, base_dir, None))?;
        }
    }

    // Vitest names files relative to the suite's directory.
    let wasm = dir.join(WASM_RESULTS).join("lcov.info");
    if wasm.is_file()
        && let Some(e2e) = &config.e2e
    {
        let suite = format!("{}/wasm", e2e.effective_output().trim_end_matches('/'));
        let mapped = convert::relative_to(&read(&wasm)?, &suite);
        let kept = convert::under(&mapped, &commands::wasm_package(config));
        if !kept.is_empty() {
            write("wasm.lcov", &kept)?;
        }
    }

    let results = dir.join(ZIG_RESULTS);
    if results.is_dir() {
        let sources = format!("{}/src", config.package_dir(Language::Zig));
        if let Some(lcov) = zig_lcov(&results, base_dir, &sources)? {
            write("zig.lcov", &lcov)?;
        }
    }

    let package = python_package(config);
    let python_dir = config.package_dir(Language::Python);
    for (name, python) in [
        ("python.lcov", Some((package.as_str(), python_dir.as_str()))),
        ("ruby.lcov", None),
    ] {
        let path = dir.join(name);
        if path.is_file() {
            let report = read(&path)?;
            let mapped = convert::repository_paths(&report, base_dir, python);
            if mapped != report {
                write(name, &mapped)?;
            }
        }
    }
    for (lang, sources) in [
        (Language::Dart, "lib"),
        (Language::Swift, "Sources"),
        (Language::Elixir, "lib"),
    ] {
        // Only the built-in commands write `.info`. A report from the project's own command is
        // already `.lcov`, with paths of its own choosing, and is counted as written. ~keep
        let path = dir.join(format!("{lang}.{BUILT_IN_REPORT}"));
        if path.is_file() {
            let mapped = convert::repository_paths(&read(&path)?, base_dir, None);
            let kept = convert::under(&mapped, &format!("{}/{sources}", config.package_dir(lang)));
            if !kept.is_empty() {
                write(&format!("{lang}.lcov"), &kept)?;
            }
        }
    }
    Ok(())
}

/// Merge the Go profiles into `go.lcov`, then total every `<language>.lcov`.
///
/// Every language in `expected` gets a row, with zero lines when it produced no data.
pub fn collect(
    config: &ResolvedCrateConfig,
    base_dir: &Path,
    expected: &[Language],
) -> anyhow::Result<Vec<LanguageCoverage>> {
    let reports = coverage_dir(config);
    let dir = base_dir.join(&reports);
    if dir.is_dir() {
        convert_reports(config, base_dir, &dir)?;
    }
    let mut names: Vec<String> = match std::fs::read_dir(&dir) {
        Ok(entries) => entries
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<std::io::Result<_>>()?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(error) => return Err(error).with_context(|| format!("failed to read {}", dir.display())),
    };
    names.sort();
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name)).with_context(|| format!("failed to read {reports}/{name}"))
    };

    let mut go = Files::new();
    for name in names
        .iter()
        .filter(|n| n.starts_with("go-") && n.ends_with(".coverprofile"))
    {
        read_go_profile(&read(name)?, &config.go_module(), &go_package_dir(config), &mut go)?;
    }
    if !go.is_empty() {
        std::fs::write(dir.join("go.lcov"), write_lcov(&go)).context("failed to write go.lcov")?;
        if !names.iter().any(|n| n == "go.lcov") {
            names.push("go.lcov".to_string());
        }
    }

    let mut rows: BTreeMap<String, (usize, usize)> = expected.iter().map(|lang| (lang.to_string(), (0, 0))).collect();
    for name in &names {
        let Some(language) = name.strip_suffix(".lcov") else {
            continue;
        };
        let mut files = Files::new();
        read_lcov(&read(name)?, &mut files)?;
        let row = rows.entry(language.to_string()).or_default();
        for hits in files.values().flat_map(BTreeMap::values) {
            row.0 += usize::from(*hits > 0);
            row.1 += 1;
        }
    }
    Ok(rows
        .into_iter()
        .map(|(language, (covered, total))| LanguageCoverage {
            language,
            covered,
            total,
        })
        .collect())
}

/// A Markdown table for a pull-request comment or a CI step summary.
pub fn markdown(rows: &[LanguageCoverage]) -> String {
    let mut out = String::from("## Binding coverage\n\n| Language | Lines covered | Coverage |\n|---|---|---|\n");
    for row in rows {
        let percent = row
            .percent()
            .map_or_else(|| "no data".to_string(), |p| format!("{p:.1}%"));
        out.push_str(&format!(
            "| {} | {} / {} | {percent} |\n",
            row.language, row.covered, row.total
        ));
    }
    out
}

/// Fail when a language is under its target or has no data for it. A language without a target in
/// `targets` is held to `minimum`, and not checked when there is none. Fails too when nothing is
/// checked.
pub fn enforce_minimum(
    rows: &[LanguageCoverage],
    targets: &BTreeMap<String, u8>,
    minimum: Option<f64>,
) -> anyhow::Result<()> {
    let mut checked = 0;
    let mut short = Vec::new();
    for row in rows {
        let Some(target) = targets.get(&row.language).map(|target| f64::from(*target)).or(minimum) else {
            continue;
        };
        checked += 1;
        if row.percent().is_none_or(|percent| percent < target) {
            short.push(format!("{} (target {target}%)", row.language));
        }
    }
    anyhow::ensure!(checked > 0, "no coverage data under {COVERAGE_DIR}");
    anyhow::ensure!(
        short.is_empty(),
        "coverage below target (or missing) for: {}",
        short.join(", ")
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config(go: &str) -> ResolvedCrateConfig {
        let toml = format!(
            r#"
[workspace]
languages = ["ffi", "go"]
[[crates]]
name = "lib"
sources = ["src/lib.rs"]
[crates.go]
module = "example.com/lib/packages/go/v2"
{go}
[crates.e2e]
fixtures = "fixtures"
output = "e2e"
[crates.e2e.call]
function = "run"
"#
        );
        let parsed: crate::core::config::NewAlefConfig = toml::from_str(&toml).expect("config parses");
        parsed.resolve().expect("config resolves").remove(0)
    }

    #[test]
    fn go_e2e_coverage_instruments_the_binding_module_and_adds_the_wrapper_suite_when_enabled() {
        let plain = default_e2e_coverage(&config(""), Language::Go).expect("go is instrumented");
        assert_eq!(plain.len(), 1);
        assert!(
            plain[0].contains("-coverpkg='example.com/lib/packages/go/v2' ./..."),
            "{}",
            plain[0]
        );
        assert!(
            plain[0].ends_with("-coverprofile=../../target/coverage/lib/go-e2e.coverprofile")
                || plain[0].ends_with("-coverprofile='../../target/coverage/lib/go-e2e.coverprofile'"),
            "{}",
            plain[0]
        );

        let both = default_e2e_coverage(&config("wrapper_tests = true"), Language::Go).expect("go is instrumented");
        assert_eq!(both.len(), 2);
        assert!(both[1].contains("-tags alef_wrapper_tests"), "{}", both[1]);
        assert!(default_e2e_coverage(&config(""), Language::Python).is_none());
    }

    #[test]
    fn go_profiles_are_united_into_lcov_and_missing_languages_are_reported() {
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let dir = workspace.path().join(COVERAGE_DIR).join("lib");
        std::fs::create_dir_all(&dir).expect("coverage directory");
        let module = "example.com/lib/packages/go/v2";
        std::fs::write(
            dir.join("go-e2e.coverprofile"),
            format!("mode: set\n{module}/binding.go:1.1,2.2 1 1\n{module}/binding.go:3.1,4.2 1 0\n"),
        )
        .expect("write profile");
        std::fs::write(
            dir.join("go-wrapper.coverprofile"),
            format!(
                "mode: set\n{module}/binding.go:3.1,3.2 1 1\n{module}/alef_wrapper_probe.go:1.1,9.2 3 1\n\
                 other.example/dep.go:1.1,9.2 3 1\n"
            ),
        )
        .expect("write profile");

        let rows = collect(&config(""), workspace.path(), &[Language::Go, Language::Python]).expect("collect");

        assert_eq!(
            rows.iter()
                .map(|r| (r.language.as_str(), r.covered, r.total))
                .collect::<Vec<_>>(),
            [("go", 3, 4), ("python", 0, 0)]
        );
        let lcov = std::fs::read_to_string(dir.join("go.lcov")).expect("go.lcov");
        assert!(lcov.contains("SF:packages/go/binding.go\n"), "{lcov}");
        assert!(!lcov.contains("alef_wrapper"), "{lcov}");
        assert!(markdown(&rows).contains("| go | 3 / 4 | 75.0% |"));
        assert!(markdown(&rows).contains("| python | 0 / 0 | no data |"));
        let none = BTreeMap::new();
        assert!(enforce_minimum(&rows[..1], &none, Some(75.0)).is_ok());
        assert!(enforce_minimum(&rows[..1], &none, Some(75.1)).is_err());
        assert!(
            enforce_minimum(&rows, &none, Some(0.0)).is_err(),
            "a language without data must not pass"
        );
        assert!(enforce_minimum(&[], &none, Some(0.0)).is_err());
        let targets = |pairs: &[(&str, u8)]| {
            pairs
                .iter()
                .map(|(language, target)| ((*language).to_string(), *target))
                .collect::<BTreeMap<_, _>>()
        };
        assert!(
            enforce_minimum(&rows, &targets(&[("go", 75)]), None).is_ok(),
            "a language without a target is not checked"
        );
        let error = enforce_minimum(&rows[..1], &targets(&[("go", 76)]), Some(10.0))
            .expect_err("a target takes precedence over --min");
        assert!(error.to_string().contains("go (target 76%)"), "{error}");
        assert!(enforce_minimum(&rows, &targets(&[("python", 0)]), None).is_err());
    }

    #[test]
    fn removing_a_language_s_reports_leaves_other_languages_and_crates_alone() {
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let root = workspace.path().join(COVERAGE_DIR);
        let files = [
            "lib/go.lcov",
            "lib/go-e2e.coverprofile",
            "lib/python.lcov",
            "other/go.lcov",
        ];
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("coverage directory");
            std::fs::write(path, "TN:\n").expect("write report");
        }

        remove_reports(&config(""), workspace.path(), Language::Go).expect("remove");

        assert_eq!(files.map(|file| root.join(file).exists()), [false, false, true, true]);
        remove_reports(&config(""), &workspace.path().join("absent"), Language::Go).expect("nothing to remove");
    }

    fn bindings() -> ResolvedCrateConfig {
        let parsed: crate::core::config::NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["ffi", "python", "ruby", "java", "csharp"]
[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]
[crates.java]
package = "com.example"
"#,
        )
        .expect("config parses");
        parsed.resolve().expect("config resolves").remove(0)
    }

    #[test]
    fn e2e_commands_are_instrumented_through_the_environment() {
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let prepare = |lang| instrumentation(&bindings(), workspace.path(), lang).expect("prepare");
        let value = |prepared: &Instrumentation, name: &str| {
            let found = prepared.env.iter().find(|(key, _)| *key == name);
            found.map(|(_, value)| value.clone()).expect("variable is set")
        };

        let python = prepare(Language::Python).expect("python");
        assert!(
            value(&python, "PYTEST_ADDOPTS").contains("--cov='my_lib'"),
            "{python:?}"
        );
        let ruby = prepare(Language::Ruby).expect("ruby");
        assert!(value(&ruby, "RUBYOPT").ends_with("-rruby-coverage"), "{ruby:?}");
        assert!(Path::new(&value(&ruby, "RUBYLIB")).join("ruby-coverage.rb").is_file());
        let csharp = prepare(Language::Csharp).expect("csharp");
        assert!(Path::new(&value(&csharp, "VSTestSetting")).is_file());
        let java = prepare(Language::Java).expect("java");
        assert!(
            value(&java, "JAVA_TOOL_OPTIONS").contains("includes=com.example.*"),
            "{java:?}"
        );
        assert_eq!((java.before.len(), java.after.len()), (2, 1));
        let kotlin = prepare(Language::Kotlin).expect("kotlin");
        // The version comes from the `Cargo.toml` of the directory the test runs in.
        let jar = crate::e2e::codegen::kotlin::binding_jar(&bindings(), None);
        assert!(
            kotlin.after[0].contains(&format!("build/libs/{jar}'")),
            "an earlier version's jar must not be measured: {kotlin:?}"
        );
        let stale = workspace.path().join("e2e/kotlin_android/build/test-results");
        std::fs::create_dir_all(&stale).expect("earlier results");
        let android = prepare(Language::KotlinAndroid).expect("kotlin android");
        assert!(!stale.exists(), "an up-to-date test task would measure nothing");
        assert!(
            value(&android, "JAVA_TOOL_OPTIONS").contains("kotlin_android.exec"),
            "{android:?}"
        );
        assert!(prepare(Language::Wasm).is_none());
    }

    #[test]
    fn a_kotlin_android_report_counts_the_binding_sources_and_not_the_tests() {
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let source = workspace.path().join("packages/kotlin-android/src/main/kotlin/dev/lib");
        std::fs::create_dir_all(&source).expect("source directory");
        std::fs::write(source.join("Api.kt"), "").expect("source");
        let dir = workspace.path().join(COVERAGE_DIR).join("my-lib");
        std::fs::create_dir_all(&dir).expect("coverage directory");
        std::fs::write(
            dir.join("kotlin_android.jacoco.xml"),
            "<package name=\"dev/lib\"><sourcefile name=\"Api.kt\"><line nr=\"1\" ci=\"0\"/></sourcefile>\
             <sourcefile name=\"ApiTest.kt\"><line nr=\"1\" ci=\"1\"/></sourcefile></package>",
        )
        .expect("write report");

        let rows = collect(&bindings(), workspace.path(), &[Language::KotlinAndroid]).expect("collect");

        assert_eq!((rows[0].covered, rows[0].total), (0, 1));
    }

    #[test]
    fn a_report_from_the_project_s_own_command_is_counted_as_written() {
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let dir = workspace.path().join(COVERAGE_DIR).join("my-lib");
        std::fs::create_dir_all(&dir).expect("coverage directory");
        let report = "SF:lib/api.dart\nDA:1,1\nDA:2,0\nend_of_record\n";
        for name in ["dart.lcov", "swift.lcov", "elixir.lcov"] {
            std::fs::write(dir.join(name), report).expect("write report");
        }
        let languages = [Language::Dart, Language::Elixir, Language::Swift];

        let rows = collect(&bindings(), workspace.path(), &languages).expect("collect");

        assert_eq!(
            rows.iter().map(|r| (r.covered, r.total)).collect::<Vec<_>>(),
            [(1, 2); 3]
        );
        let kept = std::fs::read_to_string(dir.join("dart.lcov")).expect("dart.lcov");
        assert_eq!(kept, report);
    }

    #[test]
    fn a_vitest_report_counts_the_wasm_package_and_is_removed_with_its_language() {
        let config = config("");
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let dir = workspace.path().join(COVERAGE_DIR).join("lib");
        std::fs::create_dir_all(dir.join(WASM_RESULTS)).expect("coverage directory");
        std::fs::write(
            dir.join(WASM_RESULTS).join("lcov.info"),
            "SF:../../crates/lib-wasm/pkg/nodejs/lib.js\nDA:1,1\nDA:2,0\nend_of_record\n\
             SF:helper.js\nDA:1,1\nend_of_record\n",
        )
        .expect("write report");

        let rows = collect(&config, workspace.path(), &[Language::Wasm]).expect("collect");

        assert_eq!((rows[0].covered, rows[0].total), (1, 2));
        remove_reports(&config, workspace.path(), Language::Wasm).expect("remove");
        assert_eq!(std::fs::read_dir(&dir).expect("coverage directory").count(), 0);
    }

    #[test]
    fn reports_in_other_formats_are_counted_and_removed_with_their_language() {
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let dir = workspace.path().join(COVERAGE_DIR).join("my-lib");
        std::fs::create_dir_all(dir.join("csharp-results/run")).expect("coverage directory");
        std::fs::write(
            dir.join("java.jacoco.xml"),
            "<package name=\"com/example\"><sourcefile name=\"A.java\"><line nr=\"1\" ci=\"1\"/></sourcefile></package>",
        )
        .expect("write report");
        std::fs::write(
            dir.join("csharp-results/run/coverage.info"),
            "SF:A.cs\nDA:1,1\nDA:2,0\nend_of_record\n",
        )
        .expect("write report");
        std::fs::write(
            dir.join("python.lcov"),
            "SF:venv/site-packages/my_lib/api.py\nDA:1,0\nend_of_record\n",
        )
        .expect("write report");
        let languages = [Language::Csharp, Language::Java, Language::Python];

        let rows = collect(&bindings(), workspace.path(), &languages).expect("collect");

        assert_eq!(
            rows.iter()
                .map(|r| (r.language.as_str(), r.covered, r.total))
                .collect::<Vec<_>>(),
            [("csharp", 1, 2), ("java", 1, 1), ("python", 0, 1)]
        );
        let python = std::fs::read_to_string(dir.join("python.lcov")).expect("python.lcov");
        assert!(python.starts_with("SF:packages/python/my_lib/api.py\n"), "{python}");

        for lang in languages {
            remove_reports(&bindings(), workspace.path(), lang).expect("remove");
        }
        assert_eq!(std::fs::read_dir(&dir).expect("coverage directory").count(), 0);
    }

    #[test]
    fn zig_coverage_counts_the_binding_and_nothing_when_no_test_reached_it() {
        let workspace = tempfile::tempdir().expect("temporary workspace");
        let dir = workspace.path().join(COVERAGE_DIR).join("lib");
        let report = |suite: &str, first: &str| {
            let suite = dir.join(ZIG_RESULTS).join(suite);
            std::fs::create_dir_all(&suite).expect("coverage directory");
            let source = workspace.path().join("packages/zig/src/lib.zig");
            let content = format!(
                "        -:    0:Source:{}\n    {first}:    1:a\n    #####:    2:b\n",
                source.display()
            );
            std::fs::write(suite.join("lib.gcov"), content).expect("write report");
        };

        report("alef_coverage_refs", "#####");
        let rows = collect(&config(""), workspace.path(), &[Language::Zig]).expect("collect");
        assert_eq!(
            (rows[0].covered, rows[0].total),
            (0, 0),
            "references alone measure nothing"
        );

        report("basic_test", "4");
        let rows = collect(&config(""), workspace.path(), &[Language::Zig]).expect("collect");
        assert_eq!((rows[0].covered, rows[0].total), (1, 2));

        remove_reports(&config(""), workspace.path(), Language::Zig).expect("remove");
        assert_eq!(std::fs::read_dir(&dir).expect("coverage directory").count(), 0);
    }
}
