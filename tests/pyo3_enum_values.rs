//! #1357, #1358, #1365: unit variants of mixed enums, inherent enum methods and value comparisons.
//! Extracts a real core crate, builds the generated binding and drives it from Python.

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::path::Path;
use std::process::Command;

#[path = "support/python_native.rs"]
mod python_native;

#[test]
fn enum_variants_methods_and_comparisons_work_from_python() {
    let config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=[]\n[crates.python]\nmodule_name='_sample'\n[crates.python.stubs]\noutput='sample'\n",
    )
    .unwrap()
    .resolve()
    .unwrap()
    .remove(0);
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    write(
        root,
        "sample-core/Cargo.toml",
        "[package]\nname='sample-core'\nversion='0.0.0'\nedition='2024'\n[features]\nextra=[]\n[dependencies]\nserde={version='1',features=['derive']}\nserde_json='1'\n",
    );
    write(root, "sample-core/src/lib.rs", include_str!("pyo3_enum_values/core.rs"));
    let source = root.join("sample-core/src/lib.rs");
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();

    let stubs = &Pyo3Backend.generate_type_stubs(&api, &config).unwrap()[0].content;
    for declaration in [
        "CPU: Backend",
        "def threads(self) -> int: ...",
        "def label(self) -> str | None: ...",
        "def fastest() -> Backend: ...",
        "def value(self) -> int: ...",
        "def __eq__(self, other: object) -> bool: ...",
        "def __lt__(self, other: Revision) -> bool: ...",
        "def __hash__(self) -> int: ...",
    ] {
        assert!(stubs.contains(declaration), "missing `{declaration}` in:\n{stubs}");
    }

    write(
        root,
        "sample-py/Cargo.toml",
        "[package]\nname='enum-values-probe'\nversion='0.0.0'\nedition='2024'\n[dependencies]\nsample-core={path='../sample-core'}\npyo3={version='0.30',features=['auto-initialize']}\nserde={version='1',features=['derive']}\nserde_json='1'\ntokio={version='1',features=['rt-multi-thread']}\npyo3-async-runtimes={version='0.30',features=['tokio-runtime']}\n[features]\nextra=['sample-core/extra']\n",
    );
    let binding = &Pyo3Backend.generate_bindings(&api, &config).unwrap()[0].content;
    write(
        root,
        "sample-py/src/lib.rs",
        &format!("{binding}\n{}", include_str!("pyo3_enum_values/probe.rs")),
    );
    // The public package, imported over the probe module, shows what a caller sees. ~keep
    for file in Pyo3Backend.generate_public_api(&api, &config).unwrap() {
        let name = file.path.file_name().unwrap().to_str().unwrap().to_string();
        write(root, &format!("public/sample/{name}"), &file.content);
    }
    // Python reads a backslash in the literal as an escape, and takes `/` on Windows too. ~keep
    let public = root.join("public").display().to_string().replace('\\', "/");
    write(
        root,
        "sample-py/src/probe.py",
        &include_str!("pyo3_enum_values/probe.py").replace("__PUBLIC__", &public),
    );
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/pyo3-enum-values-probe");
    for args in [
        vec!["clippy", "--quiet", "--lib", "--", "-D", "warnings"],
        vec!["test", "--quiet", "--lib"],
        vec![
            "clippy",
            "--quiet",
            "--lib",
            "--features",
            "extra",
            "--",
            "-D",
            "warnings",
        ],
        vec!["test", "--quiet", "--lib", "--features", "extra"],
    ] {
        let mut command = Command::new("cargo");
        python_native::configure_python(&mut command);
        let output = command
            .args(&args)
            .current_dir(root.join("sample-py"))
            .env("CARGO_TARGET_DIR", &target)
            .env("RUSTC_WRAPPER", "")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "cargo {args:?} failed:\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if args[0] == "test" {
            assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        }
    }
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
