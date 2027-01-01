//! Rust target triple parsing and per-language platform name mapping.

use crate::core::config::extras::Language;
use crate::core::config::intel_macos::{INTEL_MACOS_TRIPLE, UNSUPPORTED};
use anyhow::{Context, Result, bail};
use std::fmt;

/// CPU architecture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Arch {
    X86_64,
    Aarch64,
    Arm,
    Wasm32,
}

impl fmt::Display for Arch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Arch::X86_64 => write!(f, "x86_64"),
            Arch::Aarch64 => write!(f, "aarch64"),
            Arch::Arm => write!(f, "arm"),
            Arch::Wasm32 => write!(f, "wasm32"),
        }
    }
}

/// Operating system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Linux,
    MacOs,
    Windows,
    Unknown,
}

impl fmt::Display for Os {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Os::Linux => write!(f, "linux"),
            Os::MacOs => write!(f, "macos"),
            Os::Windows => write!(f, "windows"),
            Os::Unknown => write!(f, "unknown"),
        }
    }
}

/// C runtime / ABI environment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Env {
    Gnu,
    Musl,
    Msvc,
    GnuEabihf,
    None,
}

/// A parsed Rust target triple with helpers for per-language platform naming.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RustTarget {
    /// The original Rust target triple (e.g. `x86_64-unknown-linux-gnu`).
    pub triple: String,
    pub arch: Arch,
    pub os: Os,
    pub env: Env,
}

impl RustTarget {
    /// Parse a Rust target triple string.
    pub fn parse(triple: &str) -> Result<Self> {
        if triple == INTEL_MACOS_TRIPLE {
            bail!("unsupported target {triple}: {UNSUPPORTED}");
        }
        let parts: Vec<&str> = triple.split('-').collect();
        if parts.len() < 2 {
            bail!("invalid target triple: {triple}");
        }

        let arch = match parts[0] {
            "x86_64" => Arch::X86_64,
            "aarch64" => Arch::Aarch64,
            "arm" | "armv7" => Arch::Arm,
            "wasm32" => Arch::Wasm32,
            other => bail!("unsupported architecture: {other}"),
        };

        let os = if triple.contains("linux") {
            Os::Linux
        } else if triple.contains("apple") || triple.contains("darwin") {
            Os::MacOs
        } else if triple.contains("windows") || triple.contains("pc-windows") {
            Os::Windows
        } else if triple.contains("wasm") {
            Os::Unknown
        } else {
            bail!("unsupported OS in target triple: {triple}");
        };

        let env = if triple.contains("gnueabihf") {
            Env::GnuEabihf
        } else if triple.contains("musl") {
            Env::Musl
        } else if triple.contains("gnu") {
            Env::Gnu
        } else if triple.contains("msvc") {
            Env::Msvc
        } else {
            Env::None
        };

        Ok(Self {
            triple: triple.to_string(),
            arch,
            os,
            env,
        })
    }

    /// Return the platform string for a given language.
    ///
    /// Each language ecosystem uses different platform naming conventions.
    /// This method maps the Rust target triple to the correct convention.
    pub fn platform_for(&self, lang: Language) -> String {
        match lang {
            Language::Go => self.go_java_platform(),
            Language::Java => self.java_platform(),
            Language::Zig => self.triple.clone(),
            Language::Csharp => self.csharp_rid(),
            Language::Node => self.node_platform(),
            Language::Ruby => self.ruby_platform(),
            Language::Elixir | Language::Ffi | Language::Rust => self.triple.clone(),
            Language::Python => self.python_platform(),
            Language::Php => self.go_java_platform(),
            Language::Wasm => "wasm32".to_string(),
            Language::R => self.triple.clone(),
            Language::Kotlin
            | Language::KotlinAndroid
            | Language::Swift
            | Language::Dart
            | Language::Gleam
            | Language::C
            | Language::Jni => self.triple.clone(),
        }
    }

    /// Java natives classifier: the Go / PHP label, except that musl Linux puts `musl` before the
    /// architecture (`linux-musl-x86_64`). The generated Java loader reads this name.
    fn java_platform(&self) -> String {
        match self.env {
            Env::Musl if self.os == Os::Linux => format!("linux-musl-{}", self.go_java_arch()),
            _ => self.go_java_platform(),
        }
    }

    fn go_java_arch(&self) -> &'static str {
        match (self.os, self.arch) {
            (Os::MacOs, Arch::Aarch64) => "arm64",
            (_, Arch::X86_64) => "x86_64",
            (_, Arch::Aarch64) => "aarch64",
            (_, Arch::Arm) => "arm",
            (_, Arch::Wasm32) => "wasm32",
        }
    }

    /// Go / PHP platform label (e.g. `linux-x86_64`, `macos-arm64`, `linux-x86_64-musl`).
    fn go_java_platform(&self) -> String {
        let os = match self.os {
            Os::Linux => "linux",
            Os::MacOs => "macos",
            Os::Windows => "windows",
            Os::Unknown => "unknown",
        };
        let arch = self.go_java_arch();
        let suffix = match self.env {
            Env::Musl => "-musl",
            _ => "",
        };
        format!("{os}-{arch}{suffix}")
    }

    /// C# Runtime Identifier (e.g. `linux-x64`, `osx-arm64`, `win-x64`).
    fn csharp_rid(&self) -> String {
        let os = match self.os {
            Os::Linux => "linux",
            Os::MacOs => "osx",
            Os::Windows => "win",
            Os::Unknown => "unknown",
        };
        let arch = match self.arch {
            Arch::X86_64 => "x64",
            Arch::Aarch64 => "arm64",
            Arch::Arm => "arm",
            Arch::Wasm32 => "wasm32",
        };
        let suffix = match self.env {
            Env::Musl if self.os == Os::Linux => format!("-musl-{arch}"),
            _ => format!("-{arch}"),
        };
        format!("{os}{suffix}")
    }

    /// Node / npm platform label (e.g. `linux-x64-gnu`, `darwin-arm64`, `win32-x64-msvc`).
    fn node_platform(&self) -> String {
        let os = match self.os {
            Os::Linux => "linux",
            Os::MacOs => "darwin",
            Os::Windows => "win32",
            Os::Unknown => "unknown",
        };
        let arch = match self.arch {
            Arch::X86_64 => "x64",
            Arch::Aarch64 => "arm64",
            Arch::Arm => "arm",
            Arch::Wasm32 => "wasm32",
        };
        let env = match self.env {
            Env::Gnu => "-gnu",
            Env::Musl => "-musl",
            Env::Msvc => "-msvc",
            Env::GnuEabihf => "-gnueabihf",
            Env::None => "",
        };
        format!("{os}-{arch}{env}")
    }

    /// Ruby platform label (e.g. `x86_64-linux`, `arm64-darwin`).
    fn ruby_platform(&self) -> String {
        let arch = match self.arch {
            Arch::X86_64 => "x86_64",
            Arch::Aarch64 => "aarch64",
            Arch::Arm => "arm",
            Arch::Wasm32 => "wasm32",
        };
        let os = match self.os {
            Os::Linux => "linux",
            Os::MacOs => "darwin",
            Os::Windows => "mingw-ucrt",
            Os::Unknown => "unknown",
        };
        let arch_display = if self.arch == Arch::Aarch64 && self.os == Os::MacOs {
            "arm64"
        } else {
            arch
        };
        let suffix = match self.env {
            Env::Musl if self.os == Os::Linux => "-musl",
            _ => "",
        };
        format!("{arch_display}-{os}{suffix}")
    }

    /// Python platform tag fragment (e.g. `linux-x86_64`, `macos-arm64`).
    fn python_platform(&self) -> String {
        self.go_java_platform()
    }

    /// Return the shared library filename for an FFI crate on this target.
    pub fn shared_lib_name(&self, lib_name: &str) -> String {
        match self.os {
            Os::Linux => format!("lib{lib_name}.so"),
            Os::MacOs => format!("lib{lib_name}.dylib"),
            Os::Windows => format!("{lib_name}.dll"),
            Os::Unknown => format!("lib{lib_name}.so"),
        }
    }

    /// Return the static library filename for this target.
    pub fn static_lib_name(&self, lib_name: &str) -> String {
        match self.os {
            Os::Windows => format!("{lib_name}.lib"),
            _ => format!("lib{lib_name}.a"),
        }
    }

    /// Return the appropriate archive extension for this target.
    pub fn archive_ext(&self) -> &str {
        match self.os {
            Os::Windows => "zip",
            _ => "tar.gz",
        }
    }

    /// Return the binary extension for this target.
    pub fn binary_ext(&self) -> &str {
        match self.os {
            Os::Windows => ".exe",
            _ => "",
        }
    }

    /// PIE OS family string: `"linux"` | `"darwin"` | `"windows"`.
    ///
    /// Returns an error for `Os::Unknown` (e.g. wasm32 targets).
    pub fn pie_os_family(&self) -> Result<&'static str> {
        match self.os {
            Os::Linux => Ok("linux"),
            Os::MacOs => Ok("darwin"),
            Os::Windows => Ok("windows"),
            Os::Unknown => bail!("unsupported OS for PIE packaging: {}", self.triple),
        }
    }

    /// PIE architecture string: `"x86_64"` | `"arm64"` | `"x86"`.
    ///
    /// Maps `Aarch64` → `"arm64"` on all platforms (unlike `go_java_platform`
    /// which uses `"aarch64"` on Linux). Returns an error for wasm32.
    pub fn pie_arch(&self) -> Result<&'static str> {
        match self.arch {
            Arch::X86_64 => Ok("x86_64"),
            Arch::Aarch64 => Ok("arm64"),
            Arch::Arm => bail!("arm32 is not supported by PIE; PIE supports x86, x86_64, arm64"),
            Arch::Wasm32 => bail!("wasm32 is not supported for PIE packaging"),
        }
    }

    /// PIE libc string: `"glibc"` (Linux+Gnu) | `"musl"` (Linux+Musl) | `"bsdlibc"` (macOS).
    ///
    /// Returns an error on Windows (use the Windows filename scheme instead) or unknown OS.
    pub fn pie_libc(&self) -> Result<&'static str> {
        match self.os {
            Os::Linux => match self.env {
                Env::Musl => Ok("musl"),
                _ => Ok("glibc"),
            },
            Os::MacOs => Ok("bsdlibc"),
            Os::Windows => bail!("pie_libc is not applicable on Windows; use the Windows filename scheme"),
            Os::Unknown => bail!("unsupported OS for PIE libc: {}", self.triple),
        }
    }

    /// The canonical `[targets]` opt-out key for this triple, if it belongs to a
    /// toggleable target family.
    ///
    /// Windows matches by `(arch, os)` regardless of ABI, so `windows_x64` covers
    /// the msvc / gnu / mingw variants alike; Linux distinguishes musl from glibc.
    /// Returns `None` for `arm` / `wasm32` / unknown targets, which are never
    /// filtered by the toggle.
    pub fn canonical_target_key(&self) -> Option<&'static str> {
        match (self.arch, self.os, self.env) {
            (Arch::Aarch64, Os::MacOs, _) => Some("mac_arm"),
            (Arch::X86_64, Os::Linux, Env::Musl) => Some("linux_x64_musl"),
            (Arch::Aarch64, Os::Linux, Env::Musl) => Some("linux_arm64_musl"),
            (Arch::X86_64, Os::Linux, _) => Some("linux_x64"),
            (Arch::Aarch64, Os::Linux, _) => Some("linux_arm64"),
            (Arch::X86_64, Os::Windows, _) => Some("windows_x64"),
            (Arch::Aarch64, Os::Windows, _) => Some("windows_arm64"),
            _ => None,
        }
    }
}

/// Canonical friendly keys accepted in the workspace `[targets]` opt-out table.
///
/// Each key selects a family of build targets by `(arch, os, libc)`; setting a
/// key to `false` drops every matching triple from every language's generated
/// target list (napi platforms, nif targets, C# RIDs, ruby cross-platforms,
/// dart native RIDs). Keys default to enabled, so an absent or empty table
/// leaves generated output byte-identical.
pub const CANONICAL_TARGET_KEYS: &[&str] = &[
    "linux_x64",
    "linux_arm64",
    "linux_x64_musl",
    "linux_arm64_musl",
    "mac_arm",
    "windows_x64",
    "windows_arm64",
];

/// Whether a target triple is enabled given the resolved `[targets]` toggle map.
///
/// A triple is disabled only when its [`RustTarget::canonical_target_key`] is
/// present in `toggles` with an explicit `false`. Triples with no canonical key
/// (arm/wasm32) and keys absent from the map are always enabled.
pub fn target_triple_enabled(toggles: &std::collections::BTreeMap<String, bool>, triple: &str) -> bool {
    if toggles.is_empty() {
        return true;
    }
    match RustTarget::parse(triple).ok().and_then(|t| t.canonical_target_key()) {
        Some(key) => *toggles.get(key).unwrap_or(&true),
        None => true,
    }
}

impl fmt::Display for RustTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.triple)
    }
}

/// Build the `rustc --version --verbose` command used by [`host_target`], pinned to
/// [`std::env::temp_dir`] rather than left to inherit the ambient process working directory.
///
/// This crate's test binary runs every `#[test]` as a thread in one process, and other tests
/// move the process-wide cwd into a tempdir that is later deleted (see
/// `crate::test_support::CwdGuard`). An unpinned `rustc` spawn that races one of those inherits
/// a deleted directory and fails with "Could not locate working directory" -- a failure with
/// nothing to do with the code under test. `rustc --version --verbose` reads nothing relative to
/// its cwd, so any directory guaranteed to exist for the process lifetime works; the system temp
/// directory decouples this call from process-global state entirely, matching 22baa34ac's fix
/// for the same race in the compile-harness tests. Split out from [`host_target`] so the pin can
/// be asserted directly on the built [`std::process::Command`] (see
/// `tests::rustc_version_command_is_pinned_to_a_stable_directory`) instead of by reproducing a
/// deleted ambient cwd against the live process -- that reproduction corrupted
/// `std::env::current_dir()` for every other thread in the shared test binary, not just this
/// one, which is its own instance of the same race class this pin exists to prevent. ~keep
pub fn rustc_version_command() -> std::process::Command {
    let mut command = std::process::Command::new("rustc");
    command
        .arg("--version")
        .arg("--verbose")
        .current_dir(std::env::temp_dir());
    command
}

/// Get the current host Rust target triple by parsing rustc output.
///
/// Parses `rustc --version --verbose` to extract the `host:` line, returning the target triple
/// (e.g. `aarch64-apple-darwin`). Shared by every pipeline stage that stages a just-built host
/// artifact (`alef build`'s FFI staging, `alef test --e2e`'s FFI staging) so they can never
/// disagree about which platform "the build we just ran" means. ~keep
pub fn host_target() -> Result<RustTarget> {
    let output = rustc_version_command()
        .output()
        .context("failed to run rustc --version --verbose")?;

    if !output.status.success() {
        bail!("rustc --version --verbose exited with non-zero status");
    }

    let stdout = String::from_utf8(output.stdout).context("rustc output is not valid UTF-8")?;

    for line in stdout.lines() {
        if let Some(triple) = line.strip_prefix("host:") {
            let triple = triple.trim();
            return RustTarget::parse(triple).with_context(|| format!("failed to parse host target triple: {triple}"));
        }
    }

    bail!("rustc --version --verbose did not output a 'host:' line")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Guards the fix for the exact race class fixed for the compile-harness tests in
    /// 22baa34ac: an unpinned `rustc` spawn that inherits a deleted ambient cwd fails with
    /// "Could not locate working directory", a failure with nothing to do with the code under
    /// test.
    ///
    /// Asserts the pin directly on the built [`std::process::Command`] rather than by
    /// reproducing a deleted ambient cwd against the live process (entering a tempdir as the
    /// process cwd, deleting it out from under that cwd, then calling `host_target`, as an
    /// earlier version of this test did). `std::env::set_current_dir` and
    /// `std::env::current_dir` are process-global, not per-thread: deleting the directory that
    /// backs the live process cwd makes `current_dir()` fail for *every* thread in this shared
    /// test binary for as long as the deletion is in effect, not just the thread running this
    /// test. `crate::test_support::CwdGuard`'s lock only serializes against other lock-holders;
    /// it does not, and structurally cannot, protect the crate's many unguarded
    /// `std::env::current_dir()` readers (for example
    /// `commands::test_apps::start_mock_server`) from observing that corruption. The earlier
    /// version of this test was therefore itself an instance of the very race class it existed
    /// to guard against. Inspecting `Command::get_current_dir()` proves the same property --
    /// that the spawn does not depend on the ambient cwd -- without ever mutating process-global
    /// state. ~keep
    #[test]
    fn rustc_version_command_is_pinned_to_a_stable_directory() {
        let command = rustc_version_command();
        assert_eq!(
            command.get_current_dir(),
            Some(std::env::temp_dir().as_path()),
            "the rustc spawn must be pinned to std::env::temp_dir(), not inherit the ambient cwd"
        );
    }

    #[test]
    fn parse_linux_gnu() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.arch, Arch::X86_64);
        assert_eq!(t.os, Os::Linux);
        assert_eq!(t.env, Env::Gnu);
    }

    #[test]
    fn parse_darwin() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.arch, Arch::Aarch64);
        assert_eq!(t.os, Os::MacOs);
        assert_eq!(t.env, Env::None);
    }

    #[test]
    fn parse_windows_msvc() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.arch, Arch::X86_64);
        assert_eq!(t.os, Os::Windows);
        assert_eq!(t.env, Env::Msvc);
    }

    #[test]
    fn parse_musl() {
        let t = RustTarget::parse("x86_64-unknown-linux-musl").unwrap();
        assert_eq!(t.arch, Arch::X86_64);
        assert_eq!(t.os, Os::Linux);
        assert_eq!(t.env, Env::Musl);
    }

    #[test]
    fn parse_arm_gnueabihf() {
        let t = RustTarget::parse("arm-unknown-linux-gnueabihf").unwrap();
        assert_eq!(t.arch, Arch::Arm);
        assert_eq!(t.os, Os::Linux);
        assert_eq!(t.env, Env::GnuEabihf);
    }

    #[test]
    fn parse_wasm() {
        let t = RustTarget::parse("wasm32-unknown-unknown").unwrap();
        assert_eq!(t.arch, Arch::Wasm32);
        assert_eq!(t.os, Os::Unknown);
    }

    #[test]
    fn parse_invalid() {
        assert!(RustTarget::parse("invalid").is_err());
    }

    #[test]
    fn go_java_platform_linux_x86() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.platform_for(Language::Go), "linux-x86_64");
        assert_eq!(t.platform_for(Language::Java), "linux-x86_64");
    }

    #[test]
    fn go_platform_linux_musl_keeps_libc_suffix() {
        let t = RustTarget::parse("x86_64-unknown-linux-musl").unwrap();
        assert_eq!(t.platform_for(Language::Go), "linux-x86_64-musl");
        let t = RustTarget::parse("aarch64-unknown-linux-musl").unwrap();
        assert_eq!(t.platform_for(Language::Go), "linux-aarch64-musl");
        assert_eq!(t.platform_for(Language::Php), "linux-aarch64-musl");
    }

    #[test]
    fn java_platform_linux_musl_puts_libc_before_the_architecture() {
        let t = RustTarget::parse("x86_64-unknown-linux-musl").unwrap();
        assert_eq!(t.platform_for(Language::Java), "linux-musl-x86_64");
        let t = RustTarget::parse("aarch64-unknown-linux-musl").unwrap();
        assert_eq!(t.platform_for(Language::Java), "linux-musl-aarch64");
    }

    #[test]
    fn arm_targets_label_the_architecture_arm_for_go_and_java() {
        let t = RustTarget::parse("arm-unknown-linux-gnueabihf").unwrap();
        assert_eq!(t.platform_for(Language::Go), "linux-arm");
        assert_eq!(t.platform_for(Language::Java), "linux-arm");
        let t = RustTarget::parse("arm-unknown-linux-musleabihf").unwrap();
        assert_eq!(t.platform_for(Language::Go), "linux-arm-musl");
        assert_eq!(t.platform_for(Language::Java), "linux-musl-arm");
    }

    #[test]
    fn go_java_platform_macos_arm64() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.platform_for(Language::Go), "macos-arm64");
        assert_eq!(t.platform_for(Language::Java), "macos-arm64");
    }

    #[test]
    fn go_java_platform_windows() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.platform_for(Language::Go), "windows-x86_64");
    }

    #[test]
    fn go_java_platform_linux_aarch64() {
        let t = RustTarget::parse("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!(t.platform_for(Language::Go), "linux-aarch64");
        assert_eq!(t.platform_for(Language::Java), "linux-aarch64");
    }

    #[test]
    fn csharp_rid_linux_x64() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.platform_for(Language::Csharp), "linux-x64");
    }

    #[test]
    fn csharp_rid_osx_arm64() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.platform_for(Language::Csharp), "osx-arm64");
    }

    #[test]
    fn csharp_rid_win_x64() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.platform_for(Language::Csharp), "win-x64");
    }

    #[test]
    fn node_platform_linux_x64_gnu() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.platform_for(Language::Node), "linux-x64-gnu");
    }

    #[test]
    fn node_platform_darwin_arm64() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.platform_for(Language::Node), "darwin-arm64");
    }

    #[test]
    fn node_platform_win32_x64_msvc() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.platform_for(Language::Node), "win32-x64-msvc");
    }

    #[test]
    fn node_platform_linux_musl() {
        let t = RustTarget::parse("x86_64-unknown-linux-musl").unwrap();
        assert_eq!(t.platform_for(Language::Node), "linux-x64-musl");
    }

    #[test]
    fn ruby_platform_x86_64_linux() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.platform_for(Language::Ruby), "x86_64-linux");
    }

    #[test]
    fn ruby_platform_arm64_darwin() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.platform_for(Language::Ruby), "arm64-darwin");
    }

    #[test]
    fn ruby_platform_aarch64_linux() {
        let t = RustTarget::parse("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!(t.platform_for(Language::Ruby), "aarch64-linux");
    }

    #[test]
    fn elixir_uses_rust_triple() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.platform_for(Language::Elixir), "x86_64-unknown-linux-gnu");
    }

    #[test]
    fn ffi_uses_rust_triple() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.platform_for(Language::Ffi), "aarch64-apple-darwin");
    }

    #[test]
    fn shared_lib_linux() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.shared_lib_name("demo_markup_ffi"), "libdemo_markup_ffi.so");
    }

    #[test]
    fn shared_lib_macos() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.shared_lib_name("demo_markup_ffi"), "libdemo_markup_ffi.dylib");
    }

    #[test]
    fn shared_lib_windows() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.shared_lib_name("demo_markup_ffi"), "demo_markup_ffi.dll");
    }

    #[test]
    fn static_lib_unix() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.static_lib_name("demo_markup_ffi"), "libdemo_markup_ffi.a");
    }

    #[test]
    fn static_lib_windows() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.static_lib_name("demo_markup_ffi"), "demo_markup_ffi.lib");
    }

    #[test]
    fn archive_ext_unix() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.archive_ext(), "tar.gz");
    }

    #[test]
    fn archive_ext_windows() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.archive_ext(), "zip");
    }

    #[test]
    fn binary_ext_unix() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.binary_ext(), "");
    }

    #[test]
    fn binary_ext_windows() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.binary_ext(), ".exe");
    }

    #[test]
    fn pie_os_family_linux() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.pie_os_family().unwrap(), "linux");
    }

    #[test]
    fn pie_os_family_darwin() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.pie_os_family().unwrap(), "darwin");
    }

    #[test]
    fn pie_os_family_windows() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(t.pie_os_family().unwrap(), "windows");
    }

    #[test]
    fn pie_arch_x86_64() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.pie_arch().unwrap(), "x86_64");
    }

    #[test]
    fn pie_arch_aarch64_linux_maps_to_arm64() {
        let t = RustTarget::parse("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!(t.pie_arch().unwrap(), "arm64");
    }

    #[test]
    fn pie_arch_aarch64_darwin_maps_to_arm64() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.pie_arch().unwrap(), "arm64");
    }

    #[test]
    fn pie_arch_arm32_errors() {
        let t = RustTarget::parse("armv7-unknown-linux-gnueabihf").unwrap();
        assert!(t.pie_arch().is_err());
    }

    #[test]
    fn pie_libc_linux_gnu_is_glibc() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(t.pie_libc().unwrap(), "glibc");
    }

    #[test]
    fn pie_libc_linux_musl_is_musl() {
        let t = RustTarget::parse("x86_64-unknown-linux-musl").unwrap();
        assert_eq!(t.pie_libc().unwrap(), "musl");
    }

    #[test]
    fn pie_libc_darwin_is_bsdlibc() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(t.pie_libc().unwrap(), "bsdlibc");
    }

    #[test]
    fn pie_libc_windows_errors() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert!(t.pie_libc().is_err());
    }

    fn key_of(triple: &str) -> Option<&'static str> {
        RustTarget::parse(triple).unwrap().canonical_target_key()
    }

    #[test]
    fn canonical_target_key_maps_each_family() {
        assert_eq!(key_of("aarch64-apple-darwin"), Some("mac_arm"));
        assert_eq!(key_of("x86_64-unknown-linux-gnu"), Some("linux_x64"));
        assert_eq!(key_of("aarch64-unknown-linux-gnu"), Some("linux_arm64"));
        assert_eq!(key_of("x86_64-unknown-linux-musl"), Some("linux_x64_musl"));
        assert_eq!(key_of("aarch64-unknown-linux-musl"), Some("linux_arm64_musl"));
    }

    #[test]
    fn canonical_target_key_windows_ignores_abi() {
        assert_eq!(key_of("x86_64-pc-windows-msvc"), Some("windows_x64"));
        assert_eq!(key_of("x86_64-pc-windows-gnu"), Some("windows_x64"));
        assert_eq!(key_of("aarch64-pc-windows-msvc"), Some("windows_arm64"));
    }

    #[test]
    fn canonical_target_key_none_for_untoggleable() {
        assert_eq!(key_of("arm-unknown-linux-gnueabihf"), None);
        assert_eq!(key_of("wasm32-unknown-unknown"), None);
    }

    #[test]
    fn every_canonical_key_is_reachable() {
        // Guard against a key in CANONICAL_TARGET_KEYS that no triple maps to. ~keep
        let reachable: std::collections::BTreeSet<&str> = [
            "aarch64-apple-darwin",
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
            "x86_64-unknown-linux-musl",
            "aarch64-unknown-linux-musl",
            "x86_64-pc-windows-msvc",
            "aarch64-pc-windows-msvc",
        ]
        .iter()
        .filter_map(|t| key_of(t))
        .collect();
        for key in CANONICAL_TARGET_KEYS {
            assert!(reachable.contains(key), "no triple maps to canonical key `{key}`");
        }
    }

    #[test]
    fn target_triple_enabled_empty_map_is_all_on() {
        let toggles = std::collections::BTreeMap::new();
        assert!(target_triple_enabled(&toggles, "aarch64-apple-darwin"));
        assert!(target_triple_enabled(&toggles, "aarch64-unknown-linux-gnu"));
    }

    #[test]
    fn target_triple_enabled_disables_only_matching_family() {
        let mut toggles = std::collections::BTreeMap::new();
        toggles.insert("mac_arm".to_string(), false);
        assert!(!target_triple_enabled(&toggles, "aarch64-apple-darwin"));
        assert!(target_triple_enabled(&toggles, "x86_64-unknown-linux-gnu"));
        assert!(target_triple_enabled(&toggles, "wasm32-unknown-unknown"));
    }

    #[test]
    fn target_triple_enabled_windows_toggle_covers_all_abis() {
        let mut toggles = std::collections::BTreeMap::new();
        toggles.insert("windows_x64".to_string(), false);
        assert!(!target_triple_enabled(&toggles, "x86_64-pc-windows-msvc"));
        assert!(!target_triple_enabled(&toggles, "x86_64-pc-windows-gnu"));
    }

    #[test]
    fn target_triple_enabled_explicit_true_is_on() {
        let mut toggles = std::collections::BTreeMap::new();
        toggles.insert("linux_x64".to_string(), true);
        assert!(target_triple_enabled(&toggles, "x86_64-unknown-linux-gnu"));
    }

    #[test]
    fn parse_rejects_intel_macos_by_name() {
        let error = RustTarget::parse("x86_64-apple-darwin").unwrap_err().to_string();
        assert!(error.contains("Intel macOS (x86_64) is not supported"), "{error}");
    }

    #[test]
    fn x86_64_ios_simulator_still_parses_and_is_not_a_mac_target() {
        assert_eq!(key_of("x86_64-apple-ios"), None);
    }
}
