//! The committed record of the marker-carrying files `alef all` wrote under language output roots.
//!
//! An `alef:hash:` proves neither that alef wrote *that path* (a copy of a generated file carries a
//! valid one) nor that the content is still alef's (a later stamping pass gives a hand edit a valid
//! one). Only a path listed here, with exactly the content listed for it, may be removed as an
//! orphan on a checkout with no `.alef/` (ADR 0042).

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context as _, Result};

use super::render_record_assignment;

pub(crate) const OUTPUT_RECORD: &str = ".alef-outputs.toml";

const HEADER: &str = "\
# alef output record -- COMMIT THIS FILE, do not add it to .gitignore.
#
# The files `alef all` wrote under the language output directories. Once nothing generates one of
# them any more, `alef all` deletes it, if its content still matches the hash listed here. To keep
# such a file unedited, declare it in alef.toml under `[workspace.ownership] user_owned`.
#
# `extensions` lists the extensions of the binaries that wrote these files. A binary lacking one of
# them deletes nothing; remove the name here if the extension is gone for good.
";

#[derive(Debug, Default, serde::Deserialize)]
pub(crate) struct OutputRecord {
    #[serde(default)]
    pub(crate) extensions: BTreeSet<String>,
    /// Path relative to the workspace root, with `/` separators, to the [`content_hash`] alef
    /// left there.
    #[serde(default)]
    pub(crate) outputs: BTreeMap<String, String>,
}

/// The hash of a file's text, its `alef:hash:` line included. CRLF hashes as LF: a checkout under
/// `core.autocrlf` holds the same file.
pub(crate) fn content_hash(content: &str) -> String {
    blake3::hash(content.replace("\r\n", "\n").as_bytes())
        .to_hex()
        .to_string()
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
    let extensions: Vec<String> = record.extensions.iter().cloned().collect();
    let quoted = |value: &str| toml_edit::Value::from(value).to_string();
    let mut content = format!(
        "{HEADER}\n{}\n\n[outputs]\n",
        render_record_assignment("extensions", &extensions)
    );
    for (output, hash) in &record.outputs {
        content.push_str(&format!("{} = {}\n", quoted(output), quoted(hash)));
    }
    if existing.as_deref() == Some(content.as_str()) {
        return Ok(());
    }
    if existing.is_none() {
        tracing::info!("created the alef output record {OUTPUT_RECORD}: commit it");
    }
    std::fs::write(&path, content).with_context(|| format!("failed to write {}", path.display()))
}
