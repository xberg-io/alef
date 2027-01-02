//! Bring the reports the instrumented suites write into one shape: lcov with repository paths.

use std::path::Path;

use anyhow::Context as _;

/// The value of `name="..."` in the attribute text of one XML tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    let length = tag[start..].find('"')?;
    Some(&tag[start..start + length])
}

/// Turn a JaCoCo XML report into lcov, naming each source file with `source_path`, which receives
/// the `<package path>/<file>` JaCoCo knows it by. A file without a name there is left out.
pub(super) fn jacoco_to_lcov(report: &str, source_path: impl Fn(&str) -> Option<String>) -> anyhow::Result<String> {
    let mut lcov = String::new();
    let mut package = "";
    let mut in_file = false;
    for tag in report.split('<') {
        if tag.starts_with("package ") {
            package = attribute(tag, "name").context("JaCoCo `package` without a name")?;
        } else if tag.starts_with("sourcefile ") {
            let name = attribute(tag, "name").context("JaCoCo `sourcefile` without a name")?;
            let Some(path) = source_path(&format!("{package}/{name}")) else {
                continue;
            };
            lcov.push_str(&format!("TN:\nSF:{path}\n"));
            in_file = !tag.trim_end().ends_with("/>");
            if !in_file {
                lcov.push_str("end_of_record\n");
            }
        } else if in_file && tag.starts_with("/sourcefile>") {
            lcov.push_str("end_of_record\n");
            in_file = false;
        } else if in_file && tag.starts_with("line ") {
            let number = attribute(tag, "nr").context("JaCoCo `line` without a number")?;
            let covered: u64 = attribute(tag, "ci")
                .context("JaCoCo `line` without covered instructions")?
                .parse()
                .context("JaCoCo covered instructions")?;
            lcov.push_str(&format!("DA:{number},{}\n", u64::from(covered > 0)));
        }
    }
    Ok(lcov)
}

/// Turn one `llvm-cov gcov` text report into an lcov record. Lines read `<count>:<line>:<text>`,
/// where `-` marks a line without code and `#####` one that never ran.
pub(super) fn gcov_to_lcov(report: &str) -> anyhow::Result<String> {
    let mut source = None;
    let mut records = String::new();
    for line in report.lines() {
        let mut fields = line.splitn(3, ':');
        let (Some(count), Some(number), Some(text)) = (fields.next(), fields.next(), fields.next()) else {
            continue;
        };
        let Ok(number) = number.trim().parse::<u32>() else {
            continue;
        };
        if number == 0 {
            if let Some(path) = text.strip_prefix("Source:") {
                source = Some(normalized(path));
            }
            continue;
        }
        let count = match count.trim() {
            "-" => continue,
            "#####" | "=====" => 0,
            count => count
                .trim_end_matches('*')
                .parse::<u64>()
                .with_context(|| format!("unexpected gcov count in `{line}`"))?,
        };
        records.push_str(&format!("DA:{number},{count}\n"));
    }
    let source = source.context("gcov report without a `Source:` line")?;
    Ok(format!("TN:\nSF:{source}\n{records}end_of_record\n"))
}

/// `path` without its `.` and `..` components, which Zig keeps for a module outside the suite.
fn normalized(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "." => {}
            ".." if parts.last().is_some_and(|last| !last.is_empty() && *last != "..") => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

/// The records of an lcov report whose source lies under the repository directory `dir`.
pub(super) fn under(report: &str, dir: &str) -> String {
    let prefix = format!("SF:{dir}/");
    report
        .split_inclusive("end_of_record\n")
        .filter(|record| record.lines().any(|line| line.starts_with(&prefix)))
        .collect()
}

/// Rewrite the `SF:` paths of an lcov report to repository paths, keeping every other record.
///
/// A path under `base_dir` becomes relative, and an installed copy of the Python package becomes
/// its source under `python_source`.
pub(super) fn repository_paths(report: &str, base_dir: &Path, python_source: Option<(&str, &str)>) -> String {
    let roots: Vec<String> = [
        Some(base_dir.to_path_buf()),
        base_dir
            .canonicalize()
            .ok()
            .map(|root| super::instrument::plain_path(&root)),
    ]
    .into_iter()
    .flatten()
    .map(|root| format!("{}/", root.display().to_string().replace('\\', "/")))
    .collect();
    let mut out = String::with_capacity(report.len());
    for line in report.lines() {
        match line.strip_prefix("SF:") {
            Some(path) => {
                let path = path.replace('\\', "/");
                let installed = python_source.and_then(|(package, source_dir)| {
                    let (_, rest) = path.split_once(&format!("site-packages/{package}/"))?;
                    Some(format!("{source_dir}/{package}/{rest}"))
                });
                let relative = roots.iter().find_map(|root| path.strip_prefix(root.as_str()));
                out.push_str("SF:");
                out.push_str(installed.as_deref().or(relative).unwrap_or(&path));
            }
            None => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

/// Rewrite the `SF:` paths of a report whose relative ones start at the repository directory `dir`,
/// resolving their `..` components.
pub(super) fn relative_to(report: &str, dir: &str) -> String {
    let mut out = String::with_capacity(report.len());
    for line in report.lines() {
        match line.strip_prefix("SF:") {
            Some(path) if !Path::new(path).is_absolute() => {
                let mut parts: Vec<&str> = Vec::new();
                let path = path.replace('\\', "/");
                for part in dir.split('/').chain(path.split('/')) {
                    match part {
                        "" | "." => {}
                        ".." if parts.last().is_some_and(|last| *last != "..") => {
                            parts.pop();
                        }
                        _ => parts.push(part),
                    }
                }
                out.push_str("SF:");
                out.push_str(&parts.join("/"));
            }
            _ => out.push_str(line),
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jacoco_lines_become_lcov_records_per_source_file() {
        let report = "<report name=\"r\"><package name=\"com/example\">\
            <class name=\"com/example/A\" sourcefilename=\"A.java\"><method name=\"m\" line=\"3\"/></class>\
            <sourcefile name=\"A.java\"><line nr=\"3\" mi=\"0\" ci=\"4\"/><line nr=\"5\" mi=\"2\" ci=\"0\"/>\
            <counter type=\"LINE\" missed=\"1\" covered=\"1\"/></sourcefile></package></report>";

        let lcov = jacoco_to_lcov(report, |file| Some(format!("src/{file}"))).expect("converts");

        assert_eq!(lcov, "TN:\nSF:src/com/example/A.java\nDA:3,1\nDA:5,0\nend_of_record\n");
    }

    #[test]
    fn paths_relative_to_a_suite_become_repository_paths() {
        let report = "SF:../../crates/lib-wasm/pkg/nodejs/lib.js\nDA:1,1\nSF:helper.js\n";

        assert_eq!(
            relative_to(report, "e2e/wasm"),
            "SF:crates/lib-wasm/pkg/nodejs/lib.js\nDA:1,1\nSF:e2e/wasm/helper.js\n"
        );
    }

    #[test]
    fn a_gcov_report_becomes_an_lcov_record_of_its_executable_lines() {
        let report = "        -:    0:Source:/repo/e2e/zig/../../packages/zig/src/a.zig\n\
                      function a.add called 1 returned 100% blocks executed 66%\n\
                      \x20       3:    1:pub fn add() void {\n\
                      branch  0 taken 100%\n\
                      \x20   #####:    2:    return;\n\
                      \x20       -:    3:}\n";

        assert_eq!(
            gcov_to_lcov(report).expect("converts"),
            "TN:\nSF:/repo/packages/zig/src/a.zig\nDA:1,3\nDA:2,0\nend_of_record\n"
        );
        assert!(
            gcov_to_lcov("        1:    1:x\n").is_err(),
            "a report without a source"
        );
    }

    #[test]
    fn records_outside_the_binding_package_are_dropped() {
        let report = "TN:\nSF:e2e/dart/test/a.dart\nDA:1,1\nend_of_record\n\
                      TN:\nSF:packages/dart/lib/a.dart\nDA:2,0\nend_of_record\n";

        assert_eq!(
            under(report, "packages/dart/lib"),
            "TN:\nSF:packages/dart/lib/a.dart\nDA:2,0\nend_of_record\n"
        );

        let xml = "<package name=\"p\"><sourcefile name=\"Test.kt\"><line nr=\"1\" ci=\"1\"/></sourcefile></package>";
        assert_eq!(jacoco_to_lcov(xml, |_| None).expect("converts"), "");
    }

    #[test]
    fn installed_and_absolute_paths_become_repository_paths_and_other_records_stay() {
        let report = "SF:.venv/lib/python3.15/site-packages/sample/api.py\nBRDA:1,0,0,1\nend_of_record\n\
                      SF:/work/repo/packages/csharp/A.cs\nSF:/elsewhere/b.cs\n";

        let out = repository_paths(report, Path::new("/work/repo"), Some(("sample", "packages/python")));

        assert_eq!(
            out,
            "SF:packages/python/sample/api.py\nBRDA:1,0,0,1\nend_of_record\n\
             SF:packages/csharp/A.cs\nSF:/elsewhere/b.cs\n"
        );
    }
}
