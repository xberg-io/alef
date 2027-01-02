//! Tests of the generated JavaScript around the addon (`[crates.node] wrapper_tests`).

use std::path::Path;

use crate::core::backend::GeneratedFile;
use crate::core::hash::{self, CommentStyle};

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("alef_wrappers.test.mjs.template");

/// The suite, beside `binding.cjs` in the binding crate.
pub(super) fn generate(crate_root: &Path) -> GeneratedFile {
    GeneratedFile {
        path: crate_root.join("alef_wrappers.test.mjs"),
        content: format!("{}{SUITE}", hash::header(CommentStyle::DoubleSlash)),
        generated_header: true,
    }
}
