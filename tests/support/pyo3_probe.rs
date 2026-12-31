//! Extracts a real core crate, builds the generated PyO3 binding and drives it from Python.

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;
use std::path::Path;
use std::process::Command;

#[path = "python_native.rs"]
mod python_native;

const PROBE: &str = r#"
#[cfg(test)]
mod probe {
    use super::*;

    #[test]
    fn should_run_the_python_probe() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals.set_item("_sample", &module).unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
"#;

/// Runs `probe_py` against the binding of `core_rs` after `clippy -D warnings` passes on it.
///
/// The script gets the native module as `_sample` and may `import sample`, the public package.
/// `config_name` is the `[[crates]]` name, `extra_config` is appended to that table, and the core crate
/// is always the package `sample-core`.
pub(crate) fn run(name: &str, config_name: &str, extra_config: &str, core_rs: &str, probe_py: &str) {
    run_installed(None, name, config_name, extra_config, core_rs, probe_py);
}

/// Like [`run`], with `namespace` also holding the package: the extension module is imported as
/// `{namespace}.sample._sample`, and the script may import `{namespace}.sample`.
pub(crate) fn run_installed(
    namespace: Option<&str>,
    name: &str,
    config_name: &str,
    extra_config: &str,
    core_rs: &str,
    probe_py: &str,
) {
    let config = toml::from_str::<NewAlefConfig>(&format!(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='{config_name}'\nsources=[]\n{extra_config}\n[crates.python]\nmodule_name='_sample'\n[crates.python.stubs]\noutput='sample'\n"
    ))
    .unwrap()
    .resolve()
    .unwrap()
    .remove(0);
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    write(
        root,
        "core/Cargo.toml",
        "[package]\nname='sample-core'\nversion='0.0.0'\nedition='2024'\n[features]\nextra=[]\n[dependencies]\nserde={version='1',features=['derive']}\nserde_json='1'\nahash='0.8'\n",
    );
    write(root, "core/src/lib.rs", core_rs);
    let source = root.join("core/src/lib.rs");
    let mut api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    // The pipeline names the merged surface after the config, not after the source crate. ~keep
    api.crate_name = config_name.to_string();

    write(
        root,
        "py/Cargo.toml",
        &format!(
            "[package]\nname='{name}-probe'\nversion='0.0.0'\nedition='2024'\n[dependencies]\nsample-core={{path='../core'}}\npyo3={{version='0.30',features=['auto-initialize']}}\nserde={{version='1',features=['derive']}}\nserde_json='1'\ntokio={{version='1',features=['rt-multi-thread']}}\npyo3-async-runtimes={{version='0.30',features=['tokio-runtime']}}\nahash='0.8'\n[features]\nextra=['sample-core/extra']\n"
        ),
    );
    let binding = &Pyo3Backend.generate_bindings(&api, &config).unwrap()[0].content;
    let probe = match namespace {
        Some(namespace) => PROBE.replace(
            r#"PyModule::new(py, "_sample")"#,
            &format!(r#"PyModule::new(py, "{namespace}.sample._sample")"#),
        ),
        None => PROBE.to_owned(),
    };
    write(root, "py/src/lib.rs", &format!("{binding}\n{probe}"));
    for file in Pyo3Backend.generate_public_api(&api, &config).unwrap() {
        let file_name = file.path.file_name().unwrap().to_str().unwrap().to_string();
        write(root, &format!("public/sample/{file_name}"), &file.content);
        if let Some(namespace) = namespace {
            write(root, &format!("public/{namespace}/sample/{file_name}"), &file.content);
        }
    }
    let prelude = format!(
        "import sys\nsys.modules['sample._sample'] = _sample\nsys.path.insert(0, {:?})\n",
        root.join("public").display().to_string()
    );
    let prelude = match namespace {
        Some(namespace) => {
            write(root, &format!("public/{namespace}/__init__.py"), "");
            format!("{prelude}sys.modules['{namespace}.sample._sample'] = _sample\n")
        }
        None => prelude,
    };
    write(root, "py/src/probe.py", &format!("{prelude}{probe_py}"));

    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("target/{name}-probe"));
    for args in [
        &["clippy", "--quiet", "--lib", "--", "-D", "warnings"][..],
        &["test", "--quiet", "--lib"][..],
    ] {
        let mut command = Command::new("cargo");
        python_native::configure_python(&mut command);
        let output = command
            .args(args)
            .current_dir(root.join("py"))
            .env("CARGO_TARGET_DIR", &target)
            .env("RUSTC_WRAPPER", "")
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "cargo {args:?} failed:\n{stdout}\n{}\n--- binding ---\n{binding}",
            String::from_utf8_lossy(&output.stderr)
        );
        if args[0] == "test" {
            assert!(stdout.contains("1 passed"), "the probe did not run:\n{stdout}");
        }
    }
}

fn write(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, content).unwrap();
}
