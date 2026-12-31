use std::path::{Path, PathBuf};
use tracing::warn;

/// Normalize content the same way `write_files` does before hashing.
///
/// `project_root` anchors every filesystem lookup `format_rust_content` performs (rustfmt
/// config discovery, `Cargo.toml` edition detection) -- see that function's doc for why the
/// process's current working directory must never be the source of truth for those lookups.
///
/// Rust files go through rustfmt for canonical formatting, then through
/// `normalize_whitespace` so trailing-whitespace and trailing-newline rules
/// hold even when rustfmt could not parse the file (e.g. cextendr `lib.rs`
/// with non-standard `parameter: T = "default"` syntax that rustfmt rejects;
/// without the second pass, the raw codegen output retains trailing
/// whitespace on blank lines, and prek's `trailing-whitespace` hook then
/// rewrites the file post-finalisation, breaking `alef verify`).
///
/// Non-rust files skip rustfmt and go straight to whitespace normalization.
pub fn normalize_content(project_root: &Path, path: &Path, content: &str) -> String {
    let pre = if path.extension().is_some_and(|ext| ext == "rs") {
        format_rust_content(project_root, path, content)
    } else {
        content.to_string()
    };
    let is_markdown = path.extension().is_some_and(|ext| ext == "md");
    normalize_whitespace_with_policy(&pre, is_markdown)
}

/// Normalize whitespace for comparison: strip trailing whitespace per line,
/// collapse runs of 3+ blank lines to 2 (1 for markdown), and ensure a single
/// trailing newline.
///
/// Markdown files get an aggressive 1-blank-line cap because the canonical
/// downstream pre-commit pipeline runs `rumdl-fmt` after every commit,
/// and rumdl's MD012 rule collapses any multi-blank run to a single blank.
/// Without the matching cap inside alef, `alef all` output (which goes
/// through pre-commit `rumdl-fmt` before being committed) diverges from the
/// cold `alef readme` output (which does not invoke any markdown formatter),
/// and CI's `Validate READMEs` step — which runs `alef readme` cold and
/// diffs against the committed file — fails on every regen with the
/// noisy "extra blank line between `##` headings" diff. Capping at 1
/// inside alef itself produces rumdl-clean output natively, so cold and
/// hot paths converge and CI is stable.
///
/// The markdown cap stops at fenced code blocks, as MD012 does: their blank lines are part of the
/// program they quote.
///
/// Empty input stays empty — the canonical pre-commit `end-of-file-fixer`
/// hook truncates whitespace-only files (including a lone `"\n"`) to zero
/// bytes, so re-inflating empty content to `"\n"` here would create an
/// infinite emit/format ping-pong (e.g. for `.gitkeep` placeholders).
pub(super) fn normalize_whitespace(content: &str) -> String {
    normalize_whitespace_with_policy(content, false)
}

/// A generation-time hard-failure on this trim was tried and reverted (alef-task #557
/// follow-up): a file-level trailing-whitespace check cannot tell "layout the trim is right
/// to clean" from "the tail of a raw/verbatim string literal's value" -- only the emitter
/// choosing that literal form knows which one it is. A real downstream regeneration run
/// against the fix hit 409 trailing-whitespace violations across 8 files (Java parameter-list
/// continuations, `///`/`##`/`#`/`*` doc-comment continuations, ...) and every single one was
/// layout, not a literal value. The check belongs in the emitter's literal-rendering path
/// instead -- see `go_needs_quoted` / `rust_needs_quoted` in `src/e2e/escape.rs`, and the
/// table-driven regression test next to them that exercises every backend's string-literal
/// function for exactly this shape. ~keep
fn normalize_whitespace_with_policy(content: &str, is_markdown: bool) -> String {
    if content.is_empty() {
        return String::new();
    }
    let max_blanks: usize = if is_markdown { 1 } else { 2 };
    let mut result = String::with_capacity(content.len());
    let mut blank_count = 0usize;
    let mut fence: Option<Fence> = None;
    for line in content.lines() {
        let trimmed = line.trim_end();
        let in_fence = fence.is_some();
        if is_markdown {
            fence = Fence::after(fence, trimmed);
        }
        if trimmed.is_empty() && in_fence {
            result.push('\n');
        } else if trimmed.is_empty() {
            blank_count += 1;
            if blank_count <= max_blanks {
                result.push('\n');
            }
        } else {
            blank_count = 0;
            result.push_str(trimmed);
            result.push('\n');
        }
    }
    while result.ends_with("\n\n") {
        result.pop();
    }
    if !result.ends_with('\n') {
        result.push('\n');
    }
    result
}

/// An open markdown code fence.
#[derive(Clone, Copy)]
struct Fence {
    marker: char,
    length: usize,
    indent: usize,
}

impl Fence {
    /// The fence state after `line`: opened, closed, or unchanged.
    fn after(open: Option<Self>, line: &str) -> Option<Self> {
        let text = line.trim_start();
        let indent = line.len() - text.len();
        let marker = text.chars().next().filter(|marker| matches!(marker, '`' | '~'));
        let length = marker.map_or(0, |marker| text.len() - text.trim_start_matches(marker).len());
        // Both markers are one byte, so `length` is also a byte offset. ~keep
        let info = &text[length..];
        match open {
            Some(fence) => {
                let closes = marker == Some(fence.marker)
                    && length >= fence.length
                    && info.is_empty()
                    && indent <= fence.indent + 3;
                (!closes).then_some(fence)
            }
            None => marker
                .filter(|&marker| length >= 3 && !(marker == '`' && info.contains('`')))
                .map(|marker| Self { marker, length, indent }),
        }
    }
}

/// Resolve `path` to an absolute location under `project_root`.
///
/// Several callers pass a path already relative to `project_root` (e.g. a `GeneratedFile`'s
/// own `path` field) while others pass one already joined onto it (`base_dir.join(&file.path)`).
/// Both must resolve to the identical absolute location before any upward filesystem walk
/// (rustfmt config discovery, `Cargo.toml` edition detection) runs, or the two forms silently
/// disagree about where that walk starts -- see alef #465. An already-absolute `path` is
/// returned unchanged (it may point outside `project_root` entirely; the bounded walks below
/// are what refuse to escape it, not this helper). ~keep
fn absolute_under(project_root: &Path, path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        project_root.join(path)
    }
}

/// The edition of the crate that compiles `path`, which is the one `cargo fmt` hands rustfmt.
/// Falls back to the root `[workspace.package]` edition, then to `"2024"`.
///
/// The owning manifest is not always an ancestor: the Ruby crate is `native/Cargo.toml` beside
/// the `src/` it compiles (#1275). A package higher up owns only its own target directories, so a
/// root package of another edition does not claim a binding crate nested below it.
///
/// The walk never climbs above `project_root`: a `Cargo.toml` of a workspace *above* the
/// consumer's repository says nothing about the consumer's edition. ~keep
pub(super) fn detect_crate_edition(project_root: &Path, path: &Path) -> String {
    let file = absolute_under(project_root, path);
    let start = if file.is_dir() {
        Some(file.as_path())
    } else {
        file.parent()
    };
    std::iter::successors(start, |directory| directory.parent())
        .take_while(|directory| directory.starts_with(project_root))
        .find_map(|directory| {
            owning_edition(project_root, directory, directory, &file).or_else(|| {
                subdirectories(directory)
                    .iter()
                    .find_map(|child| owning_edition(project_root, child, directory, &file))
            })
        })
        .or_else(|| workspace_edition(project_root, project_root))
        .unwrap_or_else(|| "2024".to_string())
}

/// The edition of the package at `package`, when it compiles `file`. `directory` is the step of
/// the upward walk: a package below it owns `file` only through a target path it declares.
fn owning_edition(project_root: &Path, package: &Path, directory: &Path, file: &Path) -> Option<String> {
    let manifest = read_manifest(package)?;
    let section = manifest.get("package")?;
    let declared = manifest
        .get("lib")
        .into_iter()
        .chain(
            manifest
                .get("bin")
                .and_then(toml::Value::as_array)
                .into_iter()
                .flatten(),
        )
        .filter_map(|target| target.get("path")?.as_str())
        .map(|target| lexically_normalized(&package.join(target)))
        .any(|target| target == file || target.parent().is_some_and(|sources| file.starts_with(sources)));
    let conventional = package == directory
        && (file == package.join("build.rs")
            || ["src", "tests", "benches", "examples"]
                .iter()
                .any(|sources| file.starts_with(package.join(sources))));
    if !declared && !conventional {
        return None;
    }
    match section.get("edition") {
        Some(toml::Value::String(edition)) => Some(edition.clone()),
        Some(_) => workspace_edition(project_root, package),
        None => Some("2024".to_string()),
    }
}

/// The `[workspace.package] edition` that `edition.workspace = true` in `package` inherits.
fn workspace_edition(project_root: &Path, package: &Path) -> Option<String> {
    std::iter::successors(Some(package), |directory| directory.parent())
        .take_while(|directory| directory.starts_with(project_root))
        .find_map(|directory| {
            let manifest = read_manifest(directory)?;
            Some(
                manifest
                    .get("workspace")?
                    .get("package")?
                    .get("edition")?
                    .as_str()?
                    .to_string(),
            )
        })
}

fn read_manifest(directory: &Path) -> Option<toml::Table> {
    std::fs::read_to_string(directory.join("Cargo.toml")).ok()?.parse().ok()
}

fn subdirectories(directory: &Path) -> Vec<PathBuf> {
    let mut children: Vec<PathBuf> = std::fs::read_dir(directory)
        .into_iter()
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.is_dir())
        .collect();
    children.sort();
    children
}

/// `path` with `.` and `..` folded, without touching the filesystem.
fn lexically_normalized(path: &Path) -> PathBuf {
    use std::path::Component;

    path.components().fold(PathBuf::new(), |mut normalized, component| {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other),
        }
        normalized
    })
}

/// The nearest `rustfmt.toml`/`.rustfmt.toml` at or above `path` but at or below
/// `project_root`, or `None` if neither file exists anywhere in that bounded range.
///
/// Bounded on both ends deliberately: the walk never starts outside `project_root` (a `path`
/// argument pointing elsewhere is never used to go config-hunting in a foreign tree) and never
/// climbs above it either (matching [`detect_crate_edition`]'s own bound, for the same reason --
/// alef #465). `None` here means "the consumer genuinely has no rustfmt config", which
/// [`format_rust_content`] must treat as "use rustfmt's own defaults", not as an error. ~keep
fn rustfmt_config_file(project_root: &Path, path: &Path) -> Option<PathBuf> {
    const CONFIG_FILE_NAMES: [&str; 2] = ["rustfmt.toml", ".rustfmt.toml"];

    let resolved = absolute_under(project_root, path);
    let start = if resolved.is_dir() {
        Some(resolved.as_path())
    } else {
        resolved.parent()
    };
    let mut current = start?;

    loop {
        if !current.starts_with(project_root) {
            return None;
        }
        for name in CONFIG_FILE_NAMES {
            let candidate = current.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        if current == project_root {
            return None;
        }
        current = current.parent()?;
    }
}

/// Format a Rust source string by piping through `rustfmt`.
///
/// The edition is detected from the nearest `Cargo.toml` at or below `project_root`
/// (see [`detect_crate_edition`]), defaulting to `"2024"` when none is found. The rustfmt
/// config is resolved the same way, bounded to `project_root` (see [`rustfmt_config_file`]):
/// when a `rustfmt.toml`/`.rustfmt.toml` is found, its exact file is passed via
/// `--config-path`; when none is found, the flag is omitted entirely rather than pointed at a
/// directory with nothing in it.
///
/// That distinction matters: `--config-path <a directory containing no config, searched all
/// the way up to the filesystem root>` is a hard error for rustfmt ("unable to find a config
/// file for the given path"), not a fall-back to defaults -- passing `project_root`
/// unconditionally here (the previous, buggy behaviour, keyed off `std::env::current_dir()`
/// instead of `project_root`) made this function's non-success arm fire on every first
/// `alef all` in a project with no committed `rustfmt.toml` yet, so the freshly generated
/// bindings landed completely unformatted (alef #465). Omitting the flag when
/// `rustfmt_config_file` finds nothing lets rustfmt fall back to its own built-in defaults
/// instead.
///
/// The child process's working directory is pinned to `project_root` regardless of which
/// branch above is taken. This is a second, independent line of defense against the same root
/// cause: even with the flag omitted, rustfmt reading from stdin still performs its own
/// upward config search starting from its process's current directory, so leaving that
/// directory as whatever the *alef* process happened to be launched from would silently
/// reintroduce ambient, cwd-dependent behaviour for the "no config found" case. Pinning it to
/// `project_root` does not make the search perfectly hermetic (rustfmt can still climb above
/// `project_root` looking for one if we omit `--config-path`, since rustfmt has no flag to
/// disable config discovery outright), but it anchors the search at the consumer's own project
/// instead of an unrelated directory, which is the actual complaint in alef #465. ~keep
///
/// Returns the formatted content on success, or the original content if
/// rustfmt is unavailable or fails (best-effort).
pub fn format_rust_content(project_root: &Path, path: &Path, content: &str) -> String {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let edition = detect_crate_edition(project_root, path);
    let config_file = rustfmt_config_file(project_root, path);

    let mut command = Command::new("rustfmt");
    command.arg("--edition").arg(&edition);
    if let Some(config_file) = &config_file {
        command.arg("--config-path").arg(config_file);
    }
    command.current_dir(project_root);

    let mut child = match command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(e) => {
            warn!("rustfmt not available, could not format {}: {e}", path.display());
            return content.to_string();
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        // rustfmt fails on a whitespace-only line inside code it cannot rewrite, and indented
        // codegen bodies contain them. ~keep
        let _ = stdin.write_all(normalize_whitespace(content).as_bytes());
    }

    match child.wait_with_output() {
        Ok(output) if output.status.success() => {
            String::from_utf8(output.stdout).unwrap_or_else(|_| content.to_string())
        }
        Ok(output) => {
            warn!(
                "rustfmt failed, could not format {}: {}",
                path.display(),
                String::from_utf8_lossy(&output.stderr)
            );
            content.to_string()
        }
        Err(e) => {
            warn!("rustfmt process error, could not format {}: {e}", path.display());
            content.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{format_rust_content, normalize_content};
    use std::path::Path;
    use tracing_test::traced_test;

    #[test]
    fn blank_runs_inside_markdown_fences_are_kept() {
        for (open, close) in [("```python", "```"), ("~~~~", "~~~~"), ("   ```", "```")] {
            let fenced = format!("{open}\na = 1\n\n\n\nb = 2\n{close}\n");
            let readme = format!("# Title\n\n\n{fenced}\n\nAfter\n");

            let normalized = normalize_content(Path::new("."), Path::new("README.md"), &readme);

            assert_eq!(normalized, format!("# Title\n\n{fenced}\nAfter\n"), "{open}");
        }
    }

    #[test]
    fn a_shorter_or_annotated_fence_line_does_not_close_the_block() {
        let fenced = "````md\n```\n\n\nx\n```` not a closer\n\n\ny\n````\n";
        let readme = format!("{fenced}\n\nAfter ``` inline\n\n\nEnd\n");

        let normalized = normalize_content(Path::new("."), Path::new("README.md"), &readme);

        assert_eq!(normalized, format!("{fenced}\nAfter ``` inline\n\nEnd\n"));
    }

    /// The Ruby crate keeps its manifest in `native/`, beside the `src/` it compiles, under a root
    /// package of an older edition (#1275).
    #[test]
    fn a_nested_crate_is_formatted_with_its_own_edition_and_is_a_rustfmt_fixed_point() {
        let root = tempfile::tempdir().expect("project");
        let write = |relative: &str, content: &str| {
            let path = root.path().join(relative);
            std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
            std::fs::write(path, content).expect("file");
        };
        write("Cargo.toml", "[package]\nname = \"core\"\nedition = \"2021\"\n");
        write("rustfmt.toml", "edition = \"2024\"\nuse_small_heuristics = \"Max\"\n");
        let path = Path::new("packages/ruby/ext/demo_rb/src/lib.rs");
        let source = "use magnus::{function, method, prelude::*, try_convert::TryConvertOwned, Error, \
                      IntoValueFromNative, Ruby};\n";

        // Before the scaffold has written the manifest, the root package must not claim the file.
        assert_eq!(super::detect_crate_edition(root.path(), path), "2024");
        write(
            "packages/ruby/ext/demo_rb/native/Cargo.toml",
            "[package]\nname = \"demo_rb\"\nedition = \"2024\"\n\n[lib]\npath = \"../src/lib.rs\"\n",
        );
        let formatted = format_rust_content(root.path(), path, source);

        assert!(
            formatted.contains("Error, IntoValueFromNative, Ruby, function"),
            "{formatted}"
        );
        write("packages/ruby/ext/demo_rb/src/lib.rs", &formatted);
        let check = std::process::Command::new("rustfmt")
            .args(["--check", "--edition", "2024", "--config-path", "rustfmt.toml"])
            .arg(path)
            .current_dir(root.path())
            .output()
            .expect("rustfmt runs");
        assert!(check.status.success(), "{}", String::from_utf8_lossy(&check.stdout));
    }

    #[test]
    fn an_inherited_edition_is_read_from_the_workspace() {
        let root = tempfile::tempdir().expect("project");
        std::fs::write(
            root.path().join("Cargo.toml"),
            "[workspace]\n[workspace.package]\nedition = \"2021\"\n",
        )
        .expect("workspace manifest");
        std::fs::create_dir_all(root.path().join("crates/demo/src")).expect("directory");
        std::fs::write(
            root.path().join("crates/demo/Cargo.toml"),
            "[package]\nname = \"demo\"\nedition.workspace = true\n",
        )
        .expect("member manifest");

        let edition = super::detect_crate_edition(root.path(), Path::new("crates/demo/src/lib.rs"));

        assert_eq!(edition, "2021");
    }

    /// An unformattable render is written as is, so `alef verify` reports it as drift from then on;
    /// the user has to be told which file and why.
    #[traced_test]
    #[test]
    fn a_rustfmt_failure_warns_with_the_file_name() {
        let root = tempfile::tempdir().expect("temp project");
        let path = root.path().join("broken_binding.rs");
        let content = "fn broken( {\n";

        assert_eq!(format_rust_content(root.path(), &path, content), content);
        logs_assert(|lines: &[&str]| {
            lines
                .iter()
                .any(|line| {
                    line.contains("WARN") && line.contains("could not format") && line.contains("broken_binding.rs")
                })
                .then_some(())
                .ok_or_else(|| format!("no warning names the file: {lines:?}"))
        });
    }

    /// rustfmt exits non-zero with "left behind trailing whitespace" when a whitespace-only line
    /// sits inside an expression it cannot rewrite, so the whole file stayed unformatted. ~keep
    #[traced_test]
    #[test]
    fn whitespace_only_lines_do_not_stop_rustfmt_from_formatting() {
        let root = tempfile::tempdir().expect("temp project");
        let path = root.path().join("binding.rs");
        let long = "a".repeat(130);
        let content = format!(
            "fn  misaligned( ) {{}}\nfn call() {{\n    let _ = x.map(|v| {{\n        \n        let s = \"{long}\";\n        \n        v\n    }});\n}}\n"
        );

        let formatted = format_rust_content(root.path(), &path, &content);

        assert!(formatted.starts_with("fn misaligned() {}\n"), "{formatted}");
        assert!(!logs_contain("could not format"));
    }
}
