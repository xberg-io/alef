use crate::cli::pipeline::helpers::{self, check_precondition};
use crate::core::config::output::{SetupConfig, StringOrVec};
use crate::core::config::{Language, ResolvedCrateConfig};
use anyhow::Context as _;
use rayon::prelude::*;
use std::path::Path;
use tracing::{error, info, warn};

/// Install dependencies for each language.
///
/// If `timeout_override` is Some, all languages use that timeout; otherwise each
/// language uses its configured `timeout_seconds` (defaulting to 600 seconds).
pub fn setup(
    config: &ResolvedCrateConfig,
    languages: &[Language],
    timeout_override: Option<u64>,
) -> anyhow::Result<()> {
    let base_dir = std::env::current_dir()?;
    let results: Vec<(Language, anyhow::Result<()>)> = languages
        .par_iter()
        .map(|lang| {
            let setup_cfg = config.setup_config_for_language(*lang);
            let timeout_secs = timeout_override.unwrap_or(setup_cfg.timeout_seconds);

            if !check_precondition(*lang, setup_cfg.precondition.as_deref()) {
                return (*lang, Ok(()));
            }
            let cwd: Option<std::path::PathBuf> = setup_cfg.workdir.as_ref().and_then(|w| {
                let joined = base_dir.join(w);
                if joined.exists() {
                    Some(joined)
                } else {
                    warn!(
                        "setup workdir {} for {lang} does not exist; running from repo root",
                        joined.display()
                    );
                    None
                }
            });
            let result = run_setup_commands(*lang, &setup_cfg, timeout_secs, cwd.as_deref());
            (*lang, result)
        })
        .collect();

    let mut first_error: Option<anyhow::Error> = None;
    for (lang, result) in results {
        if let Err(e) = result {
            error!("setup failed: {lang} — {e:#}");
            warn!("Setup failed for {lang}: {e:#}");
            if first_error.is_none() {
                first_error = Some(e);
            }
        }
    }
    if let Some(e) = first_error {
        return Err(e);
    }

    Ok(())
}

/// Run one language's before hook and install commands, stopping at the first failure.
fn run_setup_commands(lang: Language, cfg: &SetupConfig, timeout_secs: u64, cwd: Option<&Path>) -> anyhow::Result<()> {
    run_before_with_timeout(lang, cfg.before.as_ref(), timeout_secs)?;
    let Some(commands) = &cfg.install else {
        return Ok(());
    };
    let label = lang.to_string();
    for cmd in commands.commands() {
        helpers::run_command_streamed_with_cwd_and_timeout(cmd, Some(&label), Some(timeout_secs), cwd)
            .with_context(|| format!("setup for {lang} failed"))?;
    }
    Ok(())
}

/// Run before-hook commands with timeout consideration. Returns `Ok(())` on success.
fn run_before_with_timeout(lang: Language, before: Option<&StringOrVec>, timeout_secs: u64) -> anyhow::Result<()> {
    let Some(cmds) = before else {
        return Ok(());
    };
    for cmd in cmds.commands() {
        info!("Running before hook for {lang}: {cmd}");
        let (stdout, stderr) = helpers::run_command_captured_with_timeout(cmd, Some(timeout_secs))
            .with_context(|| format!("before hook failed for {lang}: {cmd}"))?;
        if !stdout.is_empty() {
            info!("[{lang} before] {stdout}");
        }
        if !stderr.is_empty() {
            info!("[{lang} before] {stderr}");
        }
    }
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn failure_chain(before: Option<&str>, install: Option<&str>, timeout_secs: u64) -> String {
        let cfg = SetupConfig {
            precondition: None,
            before: before.map(|cmd| StringOrVec::Single(cmd.to_string())),
            install: install.map(|cmd| StringOrVec::Single(cmd.to_string())),
            timeout_seconds: timeout_secs,
            workdir: None,
        };
        let error = run_setup_commands(Language::Php, &cfg, timeout_secs, None).expect_err("the command must fail");
        format!("{error:#}")
    }

    #[test]
    fn a_nonzero_install_exit_is_not_reported_as_a_timeout() {
        assert_eq!(
            failure_chain(None, Some("exit 3"), 60),
            "setup for php failed: Command failed: exit 3"
        );
    }

    #[test]
    fn a_nonzero_before_hook_exit_is_not_reported_as_a_timeout() {
        assert_eq!(
            failure_chain(Some("exit 3"), None, 60),
            "before hook failed for php: exit 3: Command failed: exit 3\n"
        );
    }

    #[test]
    fn an_install_that_exceeds_its_budget_is_still_reported_as_a_timeout() {
        assert_eq!(
            failure_chain(None, Some("sleep 30"), 1),
            "setup for php failed: Command timed out after 1s: sleep 30"
        );
    }
}
