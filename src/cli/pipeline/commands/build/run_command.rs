use crate::process::capture::{OUTPUT_DRAIN_GRACE, collect_output_within, output_reader_tee};
use crate::process::timed::{Deadline, GroupChild};
use anyhow::Context as _;
use std::path::Path;
use tracing::{info, warn};

/// Default hard upper bound on how long a post-build `RunCommand` may run before alef
/// considers it hung and kills it. Cold-cache `cargo build --release` for the
/// swift binding crate against a polyglot project's full feature set
/// legitimately takes 10-20 minutes; FRB codegen on a warm cache finishes in
/// under a minute.
///
/// 30 minutes did not accommodate both, and the measurement that shows it is a pair of
/// `E2E (swift)` runs one commit apart in a downstream polyglot consumer: the green one's
/// post-build step reported
/// `Finished release profile [optimized] target(s) in 29m 00s` -- 60 seconds inside the old
/// 1800s budget -- and the next one was killed at exactly 1800s with no change to any path that
/// feeds the Swift build graph. A budget that lands within a minute of the step's own duration
/// censors the measurement rather than catching a hang: the step's true cost is unknowable while
/// the ceiling sits on top of it. 3600s leaves that headroom.
///
/// `[build_commands.<lang>].timeout_seconds` was the per-language escape hatch (alef #364), but
/// 0.82.0 removed that table from the schema, so no real `alef.toml` can raise this any more;
/// [`RUN_COMMAND_TIMEOUT_ENV`] is the override a consumer gets instead. ~keep
pub(super) const RUN_COMMAND_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(3600);

/// Environment override for [`RUN_COMMAND_TIMEOUT`], in whole seconds. A fat-LTO release build of
/// a large consumer on a single Cargo job runs past an hour while still making progress, and
/// since 0.82.0 no `alef.toml` setting can raise the ceiling. ~keep
pub(super) const RUN_COMMAND_TIMEOUT_ENV: &str = "ALEF_RUN_COMMAND_TIMEOUT_SECS";

/// The post-build `RunCommand` ceiling: `raw` (the value of [`RUN_COMMAND_TIMEOUT_ENV`]) when
/// set, else [`RUN_COMMAND_TIMEOUT`]. A value that is not a positive whole number of seconds is
/// an error rather than a silent fallback to the default.
pub(super) fn run_command_timeout(raw: Option<&str>) -> anyhow::Result<std::time::Duration> {
    let Some(raw) = raw else {
        return Ok(RUN_COMMAND_TIMEOUT);
    };
    match raw.trim().parse::<u64>() {
        Ok(seconds) if seconds > 0 => Ok(std::time::Duration::from_secs(seconds)),
        _ => anyhow::bail!("{RUN_COMMAND_TIMEOUT_ENV} must be a positive whole number of seconds, got '{raw}'"),
    }
}

/// Execute a `RunCommand` post-build step.
///
/// Spawns `cmd` with `args` in `base_dir`, streaming stdout/stderr through
/// alef's own stdio so interactive subprocess progress is visible. Enforces `timeout` as a
/// ceiling; on timeout the child's whole process group is SIGKILL'd and the call returns an
/// error. Returns an error on non-zero exit status.
///
/// Returns `Ok(true)` when `cmd` actually ran (and exited zero), `Ok(false)` when it was
/// skipped -- either via the `ALEF_SKIP_COMMANDS` escape hatch below or because `cmd` isn't
/// on `PATH`. Both skips are deliberately non-fatal (falling back to whatever generated output
/// is already committed is the point), but the caller needs to tell "skipped" apart from "ran
/// and produced current output" -- see [`PostBuildOutcome`].
///
/// Escape hatch: the env var `ALEF_SKIP_COMMANDS` accepts a comma-separated
/// list of `cmd` names to skip without running. Useful in environments where
/// a post-build tool is unavailable, hangs (e.g. `flutter_rust_bridge_codegen`
/// installing Flutter via FVM under CI), or simply isn't desired this run.
/// Each skipped command logs a `warn!` so the omission is visible.
pub(super) fn run_run_command(
    cmd: &str,
    args: &[&str],
    base_dir: &Path,
    cache_scope: &str,
    timeout: std::time::Duration,
) -> anyhow::Result<bool> {
    run_run_command_with_spawn(cmd, args, base_dir, cache_scope, timeout, &|_| Ok(()))
}

pub(super) fn run_run_command_with_spawn(
    cmd: &str,
    args: &[&str],
    base_dir: &Path,
    cache_scope: &str,
    timeout: std::time::Duration,
    before_spawn: &dyn Fn(&mut std::process::Command) -> anyhow::Result<()>,
) -> anyhow::Result<bool> {
    if let Ok(skip_list) = std::env::var("ALEF_SKIP_COMMANDS")
        && skip_list.split(',').any(|s| s.trim() == cmd)
    {
        warn!("[{cmd}] skipped via ALEF_SKIP_COMMANDS env var");
        return Ok(false);
    }
    let Some(mut child) = spawn_command(cmd, args, base_dir, cache_scope, before_spawn)? else {
        return Ok(false);
    };

    // Mirrored to alef's own stderr as they arrive (so a cold release build still looks alive)
    // and captured at the same time, so a failure below can quote what the child actually said
    // instead of just its exit code. Taken before the wait, not after: a child that fills the OS
    // pipe buffer blocks on the write and never exits if nothing is draining it concurrently.
    let stdout = child.take_stdout().map(output_reader_tee);
    let stderr = child.take_stderr().map(output_reader_tee);

    // `flutter_rust_bridge_codegen` and the cargo builds it drives are trees, not processes:
    // killing the direct child leaves whatever it started running past this ceiling. ~keep
    let waited = child
        .wait_within(timeout, &cmd)
        .with_context(|| format!("failed to wait for '{cmd}'"))?;
    let Deadline::Exited(status) = waited else {
        anyhow::bail!("'{cmd}' exceeded {}s timeout; killed", timeout.as_secs());
    };

    let drained = collect_output_within(stdout, stderr, OUTPUT_DRAIN_GRACE)
        .with_context(|| format!("failed to read the output of '{cmd}'"))?;
    if !drained.complete {
        warn!(
            command = cmd,
            grace_seconds = OUTPUT_DRAIN_GRACE.as_secs(),
            "a descendant outlived the command still holding its output pipes; killing the process group"
        );
        child.kill_tree();
    }

    if !status.success() {
        let code = status.code().unwrap_or(-1);
        // Both streams, not just stderr: `flutter_rust_bridge_codegen` and cargo wrapped by
        // sccache both put real diagnostics on stdout, so stderr alone can be empty on the run
        // that most needs explaining. ~keep
        anyhow::bail!(
            "'{cmd}' exited with status {code}\n--- stderr (tail) ---\n{}\n--- stdout (tail) ---\n{}",
            tail(&drained.stderr, ERROR_TAIL_BYTES),
            tail(&drained.stdout, ERROR_TAIL_BYTES)
        );
    }

    Ok(true)
}

/// Spawn `cmd` with piped output in `base_dir`, or `None` when it is not on `PATH`.
fn spawn_command(
    cmd: &str,
    args: &[&str],
    base_dir: &Path,
    cache_scope: &str,
    before_spawn: &dyn Fn(&mut std::process::Command) -> anyhow::Result<()>,
) -> anyhow::Result<Option<GroupChild>> {
    let mut command = std::process::Command::new(cmd);
    command
        .args(args)
        .current_dir(base_dir)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    super::frb_cache::configure(&mut command, cmd, cache_scope)?;

    // The post-build step is routinely the longest thing in a consumer's CI job -- a cold Swift
    // release build measured 40 minutes -- and until alef#481 nothing recorded what it ran.
    // Establishing why that build recompiled took a full CI-log forensic pass that this one line
    // would have made unnecessary, because the invocation was simply absent from the log. ~keep
    info!(
        command = cmd,
        args = %args.join(" "),
        cwd = %base_dir.display(),
        "running post-build command"
    );
    before_spawn(&mut command)?;
    match GroupChild::spawn(&mut command) {
        Ok(child) => Ok(Some(child)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            warn!(
                "[{cmd}] not on PATH -- post-build step skipped, using the committed generated files. Install \
                 '{cmd}' to regenerate at build time."
            );
            Ok(None)
        }
        Err(err) => Err(anyhow::Error::new(err).context(format!("failed to spawn '{cmd}'"))),
    }
}

/// How much of a failed command's captured stdout/stderr to quote in its error, from the end of
/// each stream.
///
/// Enough to carry a real compiler diagnostic (the whole point) without letting a linker
/// invocation's thousands of lines of "ignoring duplicate libraries" and "built for newer macOS
/// version" warnings — a real case that motivated this — balloon the propagated error. ~keep
pub(super) const ERROR_TAIL_BYTES: usize = 4096;

/// Keeps roughly the last `max_bytes` of `text`, snapped forward to the next line boundary so a
/// truncated diagnostic reads as whole lines instead of a byte fragment.
pub(super) fn tail(text: &str, max_bytes: usize) -> &str {
    let Some(mut start) = text.len().checked_sub(max_bytes) else {
        return text;
    };
    // `text.len() - max_bytes` can land inside a multi-byte character; a `String` decoded
    // lossily from a compiler's output is not guaranteed ASCII. ~keep
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    match text[start..].find('\n') {
        Some(offset) => &text[start + offset + 1..],
        None => &text[start..],
    }
}
