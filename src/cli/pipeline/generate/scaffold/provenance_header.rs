//! Refresh the command lines of the provenance header a merged file keeps from disk.

use crate::core::hash::{self, CommentStyle};

const COMMAND_PREFIXES: [&str; 2] = ["# To regenerate: ", "# To verify freshness: "];

/// Rewrite the regenerate and verify commands in the leading comment block of an alef-marked,
/// `#`-commented file to the current ones; a merge otherwise keeps removed flags forever.
pub(super) fn refresh(content: &str) -> String {
    if !hash::content_has_alef_marker(content) {
        return content.to_string();
    }
    let current = hash::header(CommentStyle::Hash);
    let mut in_header = true;
    content
        .split_inclusive('\n')
        .map(|line| {
            in_header &= line.starts_with('#');
            let replacement = COMMAND_PREFIXES
                .iter()
                .filter(|prefix| in_header && line.starts_with(*prefix))
                .find_map(|prefix| current.split_inclusive('\n').find(|line| line.starts_with(prefix)));
            replacement.unwrap_or(line)
        })
        .collect()
}
