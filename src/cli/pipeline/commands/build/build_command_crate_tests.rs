//! The default build command of each `cargo`-built binding, run against a real workspace.
#![cfg(unix)]

use super::build_command::build_command_for;
use crate::core::backend::{BuildConfig, BuildDependency};
use crate::core::config::Language;

/// `alef build` compiles each binding crate where the scaffold writes it, under the name the
/// scaffold gives it, also when the consumer's workspace excludes it (alef #1498). ~keep
#[test]
fn default_binding_crates_build_outside_the_consumer_workspace() {
    let _cargo = crate::test_support::RealCargoGuard::acquire();
    let config: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample-lib"
sources = ["crates/sample-core/src/lib.rs"]
"#,
    )
    .expect("config parses");
    let config = config.resolve().expect("config resolves").remove(0);
    let crates = [
        (Language::Php, "-php", "crates/sample-core-php", "sample-core-php"),
        (Language::Jni, "-jni", "crates/sample-lib-jni", "sample-lib-jni"),
        (
            Language::Ruby,
            "-rb",
            "packages/ruby/ext/sample_core_rb/native",
            "sample-core-rb",
        ),
        (Language::R, "-extendr", "packages/r/src/rust", "sample-core-r"),
    ];
    let temp = tempfile::tempdir().expect("tempdir");
    let write = |dir: &str, name: &str| {
        let dir = temp.path().join(dir);
        std::fs::create_dir_all(dir.join("src")).expect("create crate");
        std::fs::write(dir.join("src/lib.rs"), "").expect("write lib.rs");
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        )
        .expect("write manifest");
    };
    let excluded: Vec<String> = crates.iter().map(|(_, _, dir, _)| format!("\"{dir}\"")).collect();
    std::fs::write(
        temp.path().join("Cargo.toml"),
        format!(
            "[workspace]\nresolver = \"2\"\nmembers = [\"member\"]\nexclude = [{}]\n",
            excluded.join(", ")
        ),
    )
    .expect("write workspace");
    write("member", "member");

    let mut failed = Vec::new();
    for (lang, crate_suffix, dir, name) in crates {
        write(dir, name);
        let build_config = BuildConfig {
            tool: "cargo",
            crate_suffix,
            build_dep: BuildDependency::None,
            post_build: Vec::new(),
        };
        let command = build_command_for(lang, &build_config, &config, false);
        let output = std::process::Command::new("sh")
            .args(["-c", &command])
            .env("CARGO_TARGET_DIR", temp.path().join("target"))
            .current_dir(temp.path())
            .output()
            .expect("run build command");
        if !output.status.success() {
            failed.push(format!(
                "{lang}: `{command}`: {}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// The configured default build command names the crate the scaffold writes: its directory follows
/// the core crate, not `name` (alef #1520). ~keep
#[cfg(unix)]
#[test]
fn default_build_config_builds_the_scaffolded_binding_crates() {
    let _cargo = crate::test_support::RealCargoGuard::acquire();
    let config: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "foo-rs"
sources = ["crates/foo/src/lib.rs"]
"#,
    )
    .expect("config parses");
    let config = config.resolve().expect("config resolves").remove(0);
    let crates = [
        (Language::Php, "crates/foo-php", "foo-php"),
        (Language::Ruby, "packages/ruby/ext/foo_rb/native", "foo-rb"),
        (Language::R, "packages/r/src/rust", "foo-r"),
    ];
    let temp = tempfile::tempdir().expect("tempdir");
    let write = |dir: &str, name: &str| {
        let dir = temp.path().join(dir);
        std::fs::create_dir_all(dir.join("src")).expect("create crate");
        std::fs::write(dir.join("src/lib.rs"), "").expect("write lib.rs");
        std::fs::write(
            dir.join("Cargo.toml"),
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        )
        .expect("write manifest");
    };
    let excluded: Vec<String> = crates.iter().map(|(_, dir, _)| format!("\"{dir}\"")).collect();
    std::fs::write(
        temp.path().join("Cargo.toml"),
        format!(
            "[workspace]\nresolver = \"2\"\nmembers = [\"member\"]\nexclude = [{}]\n",
            excluded.join(", ")
        ),
    )
    .expect("write workspace");
    write("member", "member");

    let mut failed = Vec::new();
    for (lang, dir, name) in crates {
        write(dir, name);
        let defaults = config.build_command_config_for_language(lang);
        for commands in [defaults.build, defaults.build_release] {
            for command in commands.expect("a default command").commands() {
                let output = std::process::Command::new("sh")
                    .args(["-c", command])
                    .env("CARGO_TARGET_DIR", temp.path().join("target"))
                    .current_dir(temp.path())
                    .output()
                    .expect("run build command");
                if !output.status.success() {
                    failed.push(format!(
                        "{lang}: `{command}`: {}",
                        String::from_utf8_lossy(&output.stderr)
                    ));
                }
            }
        }
    }

    assert!(failed.is_empty(), "{failed:#?}");
}
