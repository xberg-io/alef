use std::path::{Path, PathBuf};

use super::{PolyCoverage, format_owned_paths_reporting};

/// Give `alef scaffold`'s output the bytes `alef generate` would leave: format the paths among
/// `written` that poly's walk from `base_dir`, which `generate` formats, reaches (alef#1419).
pub(crate) fn format_scaffolded_paths(
    base_dir: &Path,
    written: &std::collections::BTreeSet<PathBuf>,
) -> anyhow::Result<()> {
    let coverage = PolyCoverage::probe(std::slice::from_ref(&base_dir.to_path_buf()), base_dir);
    let covered = written
        .iter()
        .filter(|path| coverage.covers(path) != Some(false))
        .cloned()
        .collect();
    format_owned_paths_reporting(base_dir, &covered, false)?;
    Ok(())
}
