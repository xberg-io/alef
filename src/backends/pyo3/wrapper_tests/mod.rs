//! Tests of the generated Python wrappers (`[crates.python] wrapper_tests`).

use std::path::Path;

use crate::core::backend::GeneratedFile;
use crate::core::hash::{self, CommentStyle};

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("test_alef_wrappers.py.template");

/// The suite and the native-module declaration it fakes, in `tests/` beside the package.
pub(super) fn generate(package_dir: &Path, module_name: &str, stub: String) -> Vec<GeneratedFile> {
    let package = package_dir.file_name().unwrap_or_default().to_string_lossy();
    let tests = package_dir.parent().unwrap_or(Path::new("")).join("tests");
    let suite = SUITE.replace("@PACKAGE@", &package).replace("@MODULE@", module_name);
    [("test_alef_wrappers.py", suite), ("alef_native_surface.pyi", stub)]
        .into_iter()
        .map(|(name, body)| GeneratedFile {
            path: tests.join(name),
            content: format!("{}{body}", hash::header(CommentStyle::Hash)),
            generated_header: true,
        })
        .collect()
}
