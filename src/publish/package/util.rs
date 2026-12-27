//! Shared utilities for the package sub-modules.

use crate::publish::platform::{Os, RustTarget};
use anyhow::{Context, Result};
use std::fs;
use std::path::Path;
use std::process::Command;

/// Recursively copy a directory tree, skipping hidden dirs and common build artifacts.
///
/// Skips:
/// - Any entry whose name starts with `.`
/// - `target`, `node_modules`, `__pycache__`, `.git`, `zig-cache`
pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    for entry in fs::read_dir(src).context("reading source directory")? {
        let entry = entry?;
        let path = entry.path();
        let file_name = entry.file_name();
        let dest_path = dst.join(&file_name);

        if path.is_dir() {
            let name = file_name.to_string_lossy();
            if name.starts_with('.') {
                continue;
            }
            if matches!(
                name.as_ref(),
                "target" | "node_modules" | "__pycache__" | ".git" | "zig-cache"
            ) {
                continue;
            }
            fs::create_dir_all(&dest_path)?;
            copy_dir_recursive(&path, &dest_path)?;
        } else {
            fs::copy(&path, &dest_path)?;
        }
    }
    Ok(())
}

/// Copy an optional top-level file (README, CHANGELOG, LICENSE) from workspace_root into dst.
///
/// Silently skips the copy if the file does not exist.
pub fn copy_optional_file(workspace_root: &Path, filename: &str, dst: &Path) -> Result<()> {
    let src = workspace_root.join(filename);
    if src.exists() {
        fs::copy(&src, dst.join(filename)).with_context(|| format!("copying {filename}"))?;
    }
    Ok(())
}

/// Ship a Linux shared library under its SONAME too, so a program linked against `library` finds
/// it at run time. A no-op without `[crates.ffi] abi_version`, and for every target whose library
/// keeps its unversioned name. `link` writes a relative symlink where the host can, else a copy.
pub(crate) fn add_soname_alias(
    target: &RustTarget,
    abi_version: Option<u32>,
    library: &Path,
    link: bool,
) -> Result<()> {
    let Some(abi_version) = abi_version else {
        return Ok(());
    };
    if target.os != Os::Linux || target.triple.contains("android") {
        return Ok(());
    }
    let Some(file_name) = library.file_name().and_then(|name| name.to_str()) else {
        anyhow::bail!("shared library path {} has no UTF-8 file name", library.display());
    };
    let Some(stem) = file_name.strip_suffix(".so") else {
        anyhow::bail!("Linux shared library {file_name} does not end in .so");
    };
    let alias = library.with_file_name(crate::codegen::c_consumer::versioned_so_name(stem, abi_version));
    match fs::remove_file(&alias) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error).with_context(|| format!("removing stale {}", alias.display()));
        }
        _ => {}
    }
    #[cfg(unix)]
    if link {
        return std::os::unix::fs::symlink(file_name, &alias).with_context(|| format!("linking {}", alias.display()));
    }
    #[cfg(not(unix))]
    let _ = link;
    fs::copy(library, &alias).with_context(|| format!("copying {}", alias.display()))?;
    Ok(())
}

/// Rewrite a macOS dylib install name from the absolute CI build path to `@rpath/<name>`.
///
/// On non-macOS targets this is a no-op. Callers must invoke this immediately after copying
/// the `.dylib` into its package staging directory so that consumers can locate the library
/// via `@rpath` rather than the absolute runner path baked in during the cross-compile step.
pub(super) fn fix_macos_dylib_id(target: &RustTarget, path: &Path, shared_lib: &str) -> Result<()> {
    if target.os != Os::MacOs {
        return Ok(());
    }
    let status = Command::new("install_name_tool")
        .arg("-id")
        .arg(format!("@rpath/{shared_lib}"))
        .arg(path)
        .status()
        .with_context(|| format!("running install_name_tool for {}", path.display()))?;
    if !status.success() {
        anyhow::bail!("install_name_tool failed for {}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod soname_alias_tests {
    use super::*;

    fn alias(triple: &str, abi_version: Option<u32>, link: bool) -> Option<std::fs::Metadata> {
        let directory = tempfile::tempdir().expect("tempdir");
        let library = directory.path().join("libdemo_ffi.so");
        fs::write(&library, "library").expect("library");
        let target = RustTarget::parse(triple).expect("target");
        add_soname_alias(&target, abi_version, &library, link).expect("first alias");
        add_soname_alias(&target, abi_version, &library, link).expect("a rerun replaces the alias");
        fs::symlink_metadata(directory.path().join("libdemo_ffi.so.2")).ok()
    }

    #[test]
    #[cfg(unix)]
    fn a_linux_library_is_also_shipped_under_its_soname() {
        for triple in ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-musl"] {
            assert!(alias(triple, Some(2), true).expect("linked").is_symlink(), "{triple}");
            assert!(alias(triple, Some(2), false).expect("copied").is_file(), "{triple}");
        }
    }

    #[test]
    fn a_target_without_a_versioned_soname_gets_no_alias() {
        for (triple, abi_version) in [
            ("aarch64-linux-android", Some(2)),
            ("aarch64-apple-darwin", Some(2)),
            ("x86_64-unknown-linux-gnu", None),
        ] {
            assert!(alias(triple, abi_version, true).is_none(), "{triple}");
        }
    }
}
