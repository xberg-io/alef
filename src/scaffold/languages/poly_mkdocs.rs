//! Markdown in the MkDocs / Zensical dialect keeps the body of an admonition (`!!!`, `???`) or content
//! tab (`===`) by indentation alone. poly's default Markdown formatter removes that indentation; its
//! rule-based one, selected by `[engines.rumdl.lang.markdown.format]`, does not.

use std::path::Path;

/// Directories holding dependencies or build output rather than the project's own pages.
const SKIPPED_DIRS: &[&str] = &["_build", "build", "deps", "dist", "node_modules", "target", "vendor"];

/// Whether any Markdown file under `base_dir` opens an admonition or a content tab.
pub(crate) fn uses_mkdocs_blocks(base_dir: &Path) -> bool {
    let root = if base_dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        base_dir
    };
    walkdir::WalkDir::new(root)
        .into_iter()
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            entry.depth() == 0
                || !entry.file_type().is_dir()
                || !(name.starts_with('.') || SKIPPED_DIRS.contains(&name.as_ref()))
        })
        .filter_map(Result::ok)
        .filter(|entry| entry.file_type().is_file() && entry.path().extension().is_some_and(|ext| ext == "md"))
        .any(|entry| std::fs::read_to_string(entry.path()).is_ok_and(|page| page.lines().any(opens_block)))
}

fn opens_block(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("=== \"")
        || ["!!! ", "??? ", "???+ "].iter().any(|marker| {
            line.strip_prefix(marker)
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_alphabetic()))
        })
}
