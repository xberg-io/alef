//! Orchestration for [`crate::core::backend::PostBuildStep::SaltFrbContentHash`]: read alef's
//! DTO-layout digest from the generated FRB facade and fold it into the content hash reported by
//! both FRB-generated sides.
//!
//! A missing facade or missing generated pair is not an error: `alef build` can run without a
//! preceding generation, and a tree generated before this step has no salt constant yet.
//! Skipping leaves the FRB hash untouched rather than half-salting one side.

use crate::backends::dart::gen_rust_crate::schema_salt;
use anyhow::Context as _;
use std::path::Path;
use tracing::{debug, info};

pub(super) fn run(source: &Path, rust_target: &Path, dart_target: &Path) -> anyhow::Result<()> {
    if !source.is_file() {
        debug!(
            "SaltFrbContentHash: facade not found at {}; leaving the FRB content hash unchanged",
            source.display()
        );
        return Ok(());
    }
    if !rust_target.is_file() || !dart_target.is_file() {
        debug!(
            "SaltFrbContentHash: generated pair not found ({} / {}); leaving the FRB content hash unchanged",
            rust_target.display(),
            dart_target.display()
        );
        return Ok(());
    }

    let source_content =
        std::fs::read_to_string(source).with_context(|| format!("failed to read {}", source.display()))?;
    let Some(salt) = schema_salt::extract_salt(&source_content) else {
        debug!(
            "SaltFrbContentHash: no {} in {}; leaving the FRB content hash unchanged",
            schema_salt::SALT_CONST_NAME,
            source.display()
        );
        return Ok(());
    };

    rewrite_if_changed(rust_target, |content| {
        schema_salt::salt_rust_content_hash(content, salt)
    })?;
    rewrite_if_changed(dart_target, |content| {
        schema_salt::salt_dart_content_hash(content, salt)
    })?;
    Ok(())
}

fn rewrite_if_changed(path: &Path, rewrite: impl FnOnce(&str) -> anyhow::Result<String>) -> anyhow::Result<()> {
    let content = std::fs::read_to_string(path).with_context(|| format!("failed to read {}", path.display()))?;
    let rewritten = rewrite(&content)?;
    if rewritten != content {
        std::fs::write(path, &rewritten).with_context(|| format!("failed to write {}", path.display()))?;
        info!("Salted FRB content hash in {}", path.display());
    } else {
        debug!(
            "SaltFrbContentHash: {} already carries the current salt",
            path.display()
        );
    }
    Ok(())
}
