//! Java JNI classifier-staged JAR packaging.
//!
//! Takes the FFI shared library for a target and stages it under
//! `src/main/resources/natives/{classifier}/` ready for Maven to package as a
//! classifier JAR. Optionally invokes `mvn package` to produce the JAR.
//!
//! The directory is the name the generated loader resolves (`platform_for(Java)`):
//! `linux-x86_64`, `linux-aarch64`, `linux-musl-<arch>`, `macos-arm64`, `macos-x86_64`
//! and `windows-x86_64`.

use super::PackageArtifact;
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::extras::Language;
use crate::publish::platform::RustTarget;
use anyhow::{Context, Result};
use std::fs;
use std::path::{Path, PathBuf};

/// Package the Java JNI native library for the given target.
///
/// Produces a staged directory layout and optionally a classified JAR.
pub fn package_java(
    config: &ResolvedCrateConfig,
    target: &RustTarget,
    workspace_root: &Path,
    output_dir: &Path,
    version: &str,
) -> Result<PackageArtifact> {
    let lib_name = config.ffi_lib_name();
    let shared_lib = target.shared_lib_name(&lib_name);
    let classifier = jni_classifier(config, target);

    // Packaging always ships a `--release` build -- nothing here is publishable in `debug`. ~keep
    let lib_src = crate::publish::package::find_binding_artifact(
        config,
        crate::core::config::extras::Language::Ffi,
        workspace_root,
        target,
        &shared_lib,
        crate::publish::package::BuildProfile::Release,
    )?;

    let pkg_dir_str = config.package_dir(crate::core::config::extras::Language::Java);
    let natives_dir = workspace_root
        .join(&pkg_dir_str)
        .join("src/main/resources/natives")
        .join(&classifier);
    fs::create_dir_all(&natives_dir).with_context(|| format!("creating natives dir {}", natives_dir.display()))?;

    let staged = natives_dir.join(&shared_lib);
    fs::copy(&lib_src, &staged).with_context(|| format!("staging {} to {}", lib_src.display(), staged.display()))?;

    let jar_path = build_maven_jar(config, workspace_root, output_dir, version, &classifier)?;

    Ok(PackageArtifact {
        path: jar_path.clone(),
        name: jar_path
            .file_name()
            .context("jar has no filename")?
            .to_string_lossy()
            .to_string(),
        checksum: None,
    })
}

/// Return the JNI classifier string for this target.
///
/// Tries the per-language config override first, then derives from the target triple.
fn jni_classifier(config: &ResolvedCrateConfig, target: &RustTarget) -> String {
    if let Some(publish) = &config.publish
        && let Some(lang_cfg) = publish.languages.get("java")
        && let Some(override_cls) = &lang_cfg.jni_classifier
    {
        return override_cls.clone();
    }
    derive_jni_classifier(target)
}

/// Derive the JNI classifier from a Rust target triple.
///
/// This is `platform_for(Java)`, the one spelling the generated loader, the FFI staging and
/// `alef publish` all read: `linux-aarch64` (not `linux-aarch_64`), `macos-arm64` (not
/// `osx-aarch_64`), and the musl names. An explicit `[publish.languages.java].jni_classifier`
/// still overrides it.
pub fn derive_jni_classifier(target: &RustTarget) -> String {
    target.platform_for(Language::Java)
}

fn build_maven_jar(
    config: &ResolvedCrateConfig,
    workspace_root: &Path,
    output_dir: &Path,
    _version: &str,
    classifier: &str,
) -> Result<PathBuf> {
    let pkg_dir_str = config.package_dir(crate::core::config::extras::Language::Java);
    let pkg_dir = workspace_root.join(&pkg_dir_str);

    if !pkg_dir.join("pom.xml").exists() {
        anyhow::bail!("pom.xml not found in {}", pkg_dir.display());
    }

    let cmd = format!("mvn --batch-mode package -Dclassifier={classifier} -DskipTests");
    crate::publish::run_shell_command_in(&cmd, &pkg_dir)?;

    let jar = find_jar(&pkg_dir.join("target"), classifier)?;
    let jar_name = jar
        .file_name()
        .context("jar has no filename")?
        .to_string_lossy()
        .to_string();
    let dest = output_dir.join(&jar_name);
    fs::copy(&jar, &dest)?;
    Ok(dest)
}

fn find_jar(target_dir: &Path, classifier: &str) -> Result<PathBuf> {
    if !target_dir.exists() {
        anyhow::bail!("Maven target/ directory not found: {}", target_dir.display());
    }
    let candidates: Vec<PathBuf> = fs::read_dir(target_dir)?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            p.extension().is_some_and(|e| e == "jar")
                && p.file_name().is_some_and(|n| {
                    let n = n.to_string_lossy();
                    n.contains(classifier) && !n.contains("sources") && !n.contains("javadoc")
                })
        })
        .collect();
    candidates
        .into_iter()
        .next()
        .with_context(|| format!("no classified JAR for '{classifier}' in {}", target_dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn jni_classifier_linux_x86_64() {
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(derive_jni_classifier(&t), "linux-x86_64");
    }

    #[test]
    fn jni_classifier_linux_aarch64() {
        let t = RustTarget::parse("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!(derive_jni_classifier(&t), "linux-aarch64");
    }

    #[test]
    fn jni_classifier_linux_musl_keeps_the_library_out_of_the_glibc_directory() {
        let t = RustTarget::parse("x86_64-unknown-linux-musl").unwrap();
        assert_eq!(derive_jni_classifier(&t), "linux-musl-x86_64");
        let t = RustTarget::parse("aarch64-unknown-linux-musl").unwrap();
        assert_eq!(derive_jni_classifier(&t), "linux-musl-aarch64");
    }

    /// `package_java` and `alef publish` (the FFI staging) must put a library in the one directory
    /// the generated loader reads.
    #[test]
    fn package_java_and_ffi_stage_name_a_musl_target_with_one_directory() {
        let cfg: crate::core::config::NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["java"]
[[crates]]
name = "mylib"
sources = ["src/lib.rs"]
"#,
        )
        .unwrap();
        let config = cfg.resolve().unwrap().remove(0);
        for triple in [
            "x86_64-unknown-linux-musl",
            "aarch64-unknown-linux-musl",
            "armv7-unknown-linux-musleabihf",
        ] {
            let t = RustTarget::parse(triple).unwrap();
            let staged = crate::publish::ffi_stage::staging_dir(&config, Language::Java, &t, Path::new("/ws")).unwrap();
            let staged_name = staged.file_name().unwrap().to_str().unwrap();
            assert_eq!(derive_jni_classifier(&t), staged_name, "{triple}");
        }
    }

    #[test]
    fn jni_classifier_is_the_loader_platform_name_for_every_target() {
        for triple in [
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
            "x86_64-unknown-linux-musl",
            "aarch64-unknown-linux-musl",
            "aarch64-apple-darwin",
            "x86_64-apple-darwin",
            "x86_64-pc-windows-msvc",
        ] {
            let t = RustTarget::parse(triple).unwrap();
            assert_eq!(derive_jni_classifier(&t), t.platform_for(Language::Java), "{triple}");
        }
        let glibc_arm = RustTarget::parse("aarch64-unknown-linux-gnu").unwrap();
        assert_eq!(derive_jni_classifier(&glibc_arm), "linux-aarch64");
    }

    #[test]
    fn jni_classifier_macos_arm64() {
        let t = RustTarget::parse("aarch64-apple-darwin").unwrap();
        assert_eq!(derive_jni_classifier(&t), "macos-arm64");
    }

    #[test]
    fn jni_classifier_macos_x64() {
        let t = RustTarget::parse("x86_64-apple-darwin").unwrap();
        assert_eq!(derive_jni_classifier(&t), "macos-x86_64");
    }

    #[test]
    fn jni_classifier_windows_x86_64() {
        let t = RustTarget::parse("x86_64-pc-windows-msvc").unwrap();
        assert_eq!(derive_jni_classifier(&t), "windows-x86_64");
    }

    #[test]
    fn jni_classifier_config_override() {
        let cfg: crate::core::config::NewAlefConfig = toml::from_str(
            r#"
[workspace]
languages = ["java"]
[[crates]]
name = "mylib"
sources = ["src/lib.rs"]
[crates.publish.languages.java]
jni_classifier = "linux-x86_64-custom"
"#,
        )
        .unwrap();
        let config = cfg.resolve().unwrap().remove(0);
        let t = RustTarget::parse("x86_64-unknown-linux-gnu").unwrap();
        assert_eq!(jni_classifier(&config, &t), "linux-x86_64-custom");
    }

    #[test]
    fn find_jar_returns_classified() {
        let tmp = tempfile::TempDir::new().unwrap();
        let target_dir = tmp.path().join("target");
        fs::create_dir_all(&target_dir).unwrap();
        fs::write(target_dir.join("mylib-1.0.0-linux-x86_64.jar"), b"fake").unwrap();
        fs::write(target_dir.join("mylib-1.0.0-sources.jar"), b"src").unwrap();

        let result = find_jar(&target_dir, "linux-x86_64").unwrap();
        assert!(result.file_name().unwrap().to_str().unwrap().contains("linux-x86_64"));
    }
}
