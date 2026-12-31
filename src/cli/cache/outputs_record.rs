//! The committed record of the marker-carrying files `alef all` wrote under language output roots.
//!
//! An `alef:hash:` proves a file's bytes are alef's, not that alef wrote *that path*: a copy of a
//! generated file carries a valid one. Only a path listed here may be removed as an orphan on a
//! checkout with no `.alef/` (ADR 0042).

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context as _, Result};

use super::render_record_assignment;

pub(crate) const OUTPUT_RECORD: &str = ".alef-outputs.toml";

const HEADER: &str = "\
# alef output record -- COMMIT THIS FILE, do not add it to .gitignore.
#
# The files `alef all` wrote under the language output directories. Once nothing generates one of
# them any more, `alef all` deletes it, unless it was edited. To keep such a file, declare it in
# alef.toml under `[workspace.ownership] user_owned`.
#
# `extensions` lists the extensions of the binaries that wrote these files. A binary lacking one of
# them deletes nothing; remove the name here if the extension is gone for good.
";

/// Paths relative to the workspace root, with `/` separators.
#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct OutputRecord {
    #[serde(default)]
    pub(crate) extensions: BTreeSet<String>,
    #[serde(default)]
    pub(crate) outputs: BTreeSet<String>,
}

/// The record under `base_dir`, empty when there is none.
///
/// An unreadable record is an error: treating it as empty would rewrite it without its entries.
pub(crate) fn read(base_dir: &Path) -> Result<OutputRecord> {
    let path = base_dir.join(OUTPUT_RECORD);
    match std::fs::read_to_string(&path) {
        Ok(content) => toml::from_str(&content).with_context(|| format!("failed to parse {}", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(OutputRecord::default()),
        Err(error) => Err(error).with_context(|| format!("failed to read {}", path.display())),
    }
}

/// Write `record`, leaving an unchanged or never-needed file alone.
pub(crate) fn write(base_dir: &Path, record: &OutputRecord) -> Result<()> {
    let path = base_dir.join(OUTPUT_RECORD);
    let existing = std::fs::read_to_string(&path).ok();
    if existing.is_none() && record.outputs.is_empty() {
        return Ok(());
    }
    let list = |values: &BTreeSet<String>| values.iter().cloned().collect::<Vec<_>>();
    let content = format!(
        "{HEADER}\n{}\n{}\n",
        render_record_assignment("extensions", &list(&record.extensions)),
        render_record_assignment("outputs", &list(&record.outputs)),
    );
    if existing.as_deref() == Some(content.as_str()) {
        return Ok(());
    }
    if existing.is_none() {
        tracing::info!("created the alef output record {OUTPUT_RECORD}: commit it");
    }
    std::fs::write(&path, content).with_context(|| format!("failed to write {}", path.display()))
}
