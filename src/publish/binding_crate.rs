//! Where a language's native binding crate lives and where cargo puts what it builds.
//!
//! `alef build`, `alef publish build` and the artifact search share these, so a binding crate the
//! consumer workspace excludes is built and then found in the same place. ~keep

use crate::core::config::extras::Language;
use crate::core::config::{ResolvedCrateConfig, resolve_helpers::default_binding_crate_root};
use std::path::{Path, PathBuf};

/// The Cargo manifest of `lang`'s binding crate, relative to the workspace root.
///
/// The languages that link the C FFI library share its manifest.
pub(crate) fn manifest_path(config: &ResolvedCrateConfig, lang: Language) -> Option<PathBuf> {
    let root = match lang {
        Language::Ffi | Language::Go | Language::Java | Language::Csharp | Language::Zig => {
            explicit_crate_root(config.explicit_output.ffi.as_deref())
                .or_else(|| default_binding_crate_root(&config.name, "ffi").map(PathBuf::from))?
        }
        Language::Php => explicit_crate_root(config.explicit_output.php.as_deref())
            .unwrap_or_else(|| PathBuf::from(format!("crates/{}-php", config.core_crate_dir()))),
        Language::Jni => PathBuf::from(format!("crates/{}-jni", config.jni_crate_base())),
        Language::R => Path::new(&config.package_dir(Language::R)).join("src/rust"),
        Language::Ruby => return Some(crate::scaffold::ruby_native_manifest_path(config)),
        Language::Elixir => PathBuf::from(crate::scaffold::elixir_native_crate_dir(config)),
        Language::Dart => return Some(crate::backends::dart::gen_rust_crate::dart_native_manifest_path(config)),
        _ => return None,
    };
    Some(root.join("Cargo.toml"))
}

/// The crate root a configured output path names: `crates/x-ffi/src/` is `crates/x-ffi`.
fn explicit_crate_root(output: Option<&Path>) -> Option<PathBuf> {
    let path = output?;
    let root = if path.file_name().is_some_and(|name| name == "src") {
        path.parent()?
    } else {
        path
    };
    Some(root.components().collect())
}

/// The target directory cargo builds `lang`'s binding crate into.
///
/// A crate outside the consumer workspace has its own. `CARGO_TARGET_DIR` overrides both, and a
/// relative value is relative to the workspace root, where the builds run. ~keep
pub(crate) fn target_dir(config: &ResolvedCrateConfig, lang: Language, workspace_root: &Path) -> PathBuf {
    let manifest = manifest_path(config, lang)
        .map(|manifest| workspace_root.join(manifest))
        .filter(|manifest| manifest.is_file());
    let redirected = std::env::var_os("CARGO_TARGET_DIR").is_some_and(|value| !value.is_empty());
    match manifest {
        Some(manifest) if !redirected => {
            crate::core::cargo_target_dir::resolve(&manifest, None).unwrap_or_else(|error| {
                tracing::debug!(manifest = %manifest.display(), "cargo metadata failed: {error:#}");
                crate::core::cargo_target_dir::for_workspace_root(workspace_root)
            })
        }
        _ => crate::core::cargo_target_dir::for_workspace_root(workspace_root),
    }
}
