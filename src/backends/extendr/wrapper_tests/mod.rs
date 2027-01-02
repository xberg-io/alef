//! Tests of the generated R wrappers (`[crates.r] wrapper_tests`).

use std::path::Path;

use crate::core::backend::GeneratedFile;
use crate::core::hash::{self, CommentStyle};

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("alef_wrappers.R.template");

/// The test script, in `tools/` of the package at `package_dir`: `R CMD check` runs every script
/// in `tests/` against the installed package, where the R sources this one reads are gone.
pub(super) fn generate(package_dir: &Path) -> GeneratedFile {
    GeneratedFile {
        path: package_dir.join("tools/alef_wrappers.R"),
        content: format!("{}{SUITE}", hash::header(CommentStyle::Hash)),
        generated_header: true,
    }
}
