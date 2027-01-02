//! Tests of the generated PHP facade (`[crates.php] wrapper_tests`).

use std::path::Path;

use crate::core::backend::GeneratedFile;
use crate::core::hash::{self, CommentStyle};

#[cfg(test)]
mod tests;

const SUITE: &str = include_str!("alef_wrappers_test.php.template");

/// The test of the facade class `facade` in `sources`, in `tests/` beside that directory.
pub(super) fn generate(sources: &Path, namespace: &str, facade: &str) -> GeneratedFile {
    let directory = sources.file_name().unwrap_or_default().to_string_lossy();
    let suite = SUITE
        .replace("@NAMESPACE@", namespace)
        .replace("@FACADE@", facade)
        .replace("@SOURCES@", &directory);
    GeneratedFile {
        path: sources
            .parent()
            .unwrap_or(Path::new(""))
            .join("tests/alef_wrappers_test.php"),
        content: format!("<?php\n\n{}{suite}", hash::header(CommentStyle::DoubleSlash)),
        generated_header: false,
    }
}
