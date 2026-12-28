//! Binding coverage from the e2e suites: the instrumented commands, and one lcov report per language.
//!
//! Every suite writes into its crate's directory under [`COVERAGE_DIR`]: `<language>.lcov`, or for Go
//! `go-*.coverprofile` files, which are merged into `go.lcov` here so that no extra converter is needed.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Context as _;

use crate::core::config::{Language, ResolvedCrateConfig, resolve_output_dir};

/// Where coverage data lands, relative to the workspace root.
pub const COVERAGE_DIR: &str = "target/coverage";

/// Prefix of the generated wrapper-test sources, which must not count toward the coverage they measure.
const TEST_SOURCE_PREFIX: &str = "alef_wrapper";

/// Per-file hit counts by line.
type Files = BTreeMap<String, BTreeMap<u32, u64>>;

/// The directory holding the reports of one crate, so that crates of a workspace stay apart.
fn coverage_dir(config: &ResolvedCrateConfig) -> String {
    format!("{COVERAGE_DIR}/{}", config.name)
}

/// Remove the reports of `lang`, so that a suite writing none cannot pass on an earlier run's data.
pub fn remove_reports(config: &ResolvedCrateConfig, base_dir: &Path, lang: Language) -> anyhow::Result<()> {
    let dir = base_dir.join(coverage_dir(config));
    let report = format!("{lang}.lcov");
    let profile = format!("{lang}-");
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error).with_context(|| format!("failed to read {}", dir.display())),
    };
    for entry in entries {
        let entry = entry.with_context(|| format!("failed to read {}", dir.display()))?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == report || (name.starts_with(&profile) && name.ends_with(".coverprofile")) {
            std::fs::remove_file(entry.path())
                .with_context(|| format!("failed to remove {}", entry.path().display()))?;
        }
    }
    Ok(())
}

fn go_package_dir(config: &ResolvedCrateConfig) -> String {
    let dir = resolve_output_dir(config.output_paths.get("go"), &config.name, "packages/go/");
    dir.trim_end_matches('/').to_string()
}

/// The built-in instrumented e2e commands for `lang`, or none when alef has no instrumentation for it.
pub fn default_e2e_coverage(config: &ResolvedCrateConfig, lang: Language) -> Option<Vec<String>> {
    if lang != Language::Go {
        return None;
    }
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

/// Fail when any language is under `minimum` percent, or there is nothing to check.
pub fn enforce_minimum(rows: &[LanguageCoverage], minimum: f64) -> anyhow::Result<()> {
    anyhow::ensure!(!rows.is_empty(), "no coverage data under {COVERAGE_DIR}");
    let short: Vec<&str> = rows
        .iter()
        .filter(|row| row.percent().is_none_or(|percent| percent < minimum))
        .map(|row| row.language.as_str())
        .collect();
    anyhow::ensure!(
        short.is_empty(),
        "coverage below {minimum}% (or missing) for: {}",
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
        assert!(enforce_minimum(&rows[..1], 75.0).is_ok());
        assert!(enforce_minimum(&rows[..1], 75.1).is_err());
        assert!(
            enforce_minimum(&rows, 0.0).is_err(),
            "a language without data must not pass"
        );
        assert!(enforce_minimum(&[], 0.0).is_err());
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
}
