use super::*;

fn sync_download_ffi_scripts(
    writable: &crate::cli::git::IgnoreFilter,
    version: &str,
    updated: &mut Vec<String>,
) -> anyhow::Result<()> {
    for sh_pattern in &["e2e/c/download_ffi.sh", "test_apps/c/download_ffi.sh"] {
        for sh_script in writable.glob(sh_pattern) {
            if let Ok(content) = std::fs::read_to_string(&sh_script)
                && let Some(new_content) = replace_version_pattern(&content, r#"VERSION="[^"]*""#, version)
            {
                std::fs::write(&sh_script, &new_content)
                    .with_context(|| format!("failed to write {}", sh_script.display()))?;
                updated.push(sh_script.to_string_lossy().to_string());
            }
        }
    }
    Ok(())
}

fn sync_e2e_java_pom_file(version: &str, updated: &mut Vec<String>) -> anyhow::Result<()> {
    let e2e_java_pom = std::path::Path::new("e2e/java/pom.xml");
    if let Ok(content) = std::fs::read_to_string(e2e_java_pom)
        && let Some(new_content) = sync_e2e_java_pom(&content, version)
    {
        std::fs::write(e2e_java_pom, &new_content).context("failed to write e2e/java/pom.xml")?;
        updated.push("e2e/java/pom.xml".to_string());
    }
    Ok(())
}

fn sync_e2e_go_mod_file(
    go_module: &str,
    writable: &crate::cli::git::IgnoreFilter,
    version: &str,
    updated: &mut Vec<String>,
) -> anyhow::Result<()> {
    for entry in writable.glob("e2e/go/go.mod") {
        if let Ok(content) = std::fs::read_to_string(&entry)
            && let Some(new_content) = sync_e2e_go_mod(&content, go_module, version)
        {
            std::fs::write(&entry, &new_content).with_context(|| format!("failed to write {}", entry.display()))?;
            updated.push(entry.to_string_lossy().to_string());
        }
    }
    Ok(())
}

fn sync_e2e_dart_pubspec_lock_file(version: &str, updated: &mut Vec<String>) -> anyhow::Result<()> {
    let e2e_dart_lock = std::path::Path::new("e2e/dart/pubspec.lock");
    if e2e_dart_lock.exists()
        && let Ok(content) = std::fs::read_to_string(e2e_dart_lock)
        && let Some(new_content) = sync_e2e_dart_pubspec_lock(&content, version)
    {
        std::fs::write(e2e_dart_lock, &new_content).context("failed to write e2e/dart/pubspec.lock")?;
        updated.push("e2e/dart/pubspec.lock".to_string());
    }
    Ok(())
}

pub(super) fn sync_e2e_harness_files(
    config: &ResolvedCrateConfig,
    version: &str,
    ruby_version: &str,
    writable: &crate::cli::git::IgnoreFilter,
    state: &mut SyncState,
) -> anyhow::Result<()> {
    sync_download_ffi_scripts(writable, version, &mut state.updated)?;
    sync_e2e_java_pom_file(version, &mut state.updated)?;
    sync_ruby_gemfile_lock_at("e2e/ruby/Gemfile.lock", ruby_version, &mut state.updated)?;
    sync_e2e_go_mod_file(&config.go_module(), writable, version, &mut state.updated)?;
    sync_e2e_dart_pubspec_lock_file(version, &mut state.updated)?;
    Ok(())
}
