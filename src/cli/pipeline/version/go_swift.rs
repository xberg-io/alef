use super::*;

fn sync_go_ffi_loader(version: &str, updated: &mut Vec<String>) -> anyhow::Result<()> {
    if let Ok(content) = std::fs::read_to_string("packages/go/ffi_loader.go")
        && let Some(new_content) = replace_version_pattern(&content, r#"defaultFFIVersion\s*=\s*"[^"]*""#, version)
    {
        std::fs::write("packages/go/ffi_loader.go", &new_content)?;
        updated.push("packages/go/ffi_loader.go".to_string());
    }
    Ok(())
}

fn sync_go_cmd_setup_main(
    writable: &crate::cli::git::IgnoreFilter,
    version: &str,
    go_version_ident: &str,
    updated: &mut Vec<String>,
) -> anyhow::Result<()> {
    for entry in writable.glob("packages/go/cmd/setup/main.go") {
        if let Ok(content) = std::fs::read_to_string(&entry) {
            let mut new_content = content.clone();
            let mut changed = false;
            if let Some(c) = replace_version_pattern(&new_content, r#"moduleVersion\s*=\s*"[^"]*""#, version) {
                new_content = c;
                changed = true;
            }
            if let Some(c) = sync_go_cmd_setup_version_ident(&new_content, go_version_ident) {
                new_content = c;
                changed = true;
            }
            if changed {
                std::fs::write(&entry, &new_content).with_context(|| format!("failed to write {}", entry.display()))?;
                updated.push(entry.to_string_lossy().to_string());
            }
        }
    }
    Ok(())
}

fn sync_go_native_setup(go_version_ident: &str, version: &str, updated: &mut Vec<String>) -> anyhow::Result<()> {
    if let Ok(content) = std::fs::read_to_string("packages/go/native_setup.go")
        && let Some(new_content) = sync_go_native_setup_sentinel(&content, go_version_ident, version)
    {
        std::fs::write("packages/go/native_setup.go", &new_content)
            .context("failed to write packages/go/native_setup.go")?;
        updated.push("packages/go/native_setup.go".to_string());
    }
    Ok(())
}

fn sync_package_swift_placeholder(version: &str, updated: &mut Vec<String>) -> anyhow::Result<()> {
    if let Ok(content) = std::fs::read_to_string("Package.swift") {
        let placeholder_applied = content.replace("v__ALEF_SWIFT_VERSION__", &format!("v{version}"));
        let new_content = sync_swift_binary_release_url(&placeholder_applied, version).unwrap_or(placeholder_applied);
        if new_content != content {
            std::fs::write("Package.swift", &new_content)?;
            updated.push("Package.swift".to_string());
        }
    }
    Ok(())
}

pub(super) fn sync_go_and_swift(
    config: &ResolvedCrateConfig,
    version: &str,
    writable: &crate::cli::git::IgnoreFilter,
    state: &mut SyncState,
) -> anyhow::Result<()> {
    sync_go_ffi_loader(version, &mut state.updated)?;

    // `cmd/setup/main.go`'s `versionIdent` const and `native_setup.go`'s
    // `RequireNativeSetup_<ident>` sentinel must always carry the identical identifier --
    // both are derived from this single `to_go_version_ident` call, so a sync-versions run
    // can never move one file's identifier without moving the other's. See
    // `sync_go_native_setup_sentinel`'s doc for the alef#159 incident this
    // single-source computation closes.
    let go_version_ident = to_go_version_ident(version);
    sync_go_cmd_setup_main(writable, version, &go_version_ident, &mut state.updated)?;
    sync_go_native_setup(&go_version_ident, version, &mut state.updated)?;

    sync_package_swift_placeholder(version, &mut state.updated)?;
    sync_swift_package_versions(config, version, writable, &mut state.updated)?;
    Ok(())
}
