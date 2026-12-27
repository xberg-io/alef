//! Cancelling the asyncio task of a generated Python binding drops the Rust future (#1244).

#[path = "support/python_native.rs"]
mod python_native;

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const CORE: &str = include_str!("fixtures/pyo3_cancel/core.rs.txt");
const PROBE: &str = include_str!("fixtures/pyo3_cancel/probe.py.txt");

const CORE_MANIFEST: &str = "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nfutures='0.3'\nthiserror='2'\ntokio={version='1',features=['time']}\n";

const BINDING_MANIFEST: &str = "[package]\nname='sample-py'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nsample-core={path='../sample-core'}\nfutures='0.3'\n\
    serde={version='1',features=['derive']}\nserde_json='1'\n\
    pyo3={version='0.29',features=['auto-initialize']}\n\
    pyo3-async-runtimes={version='0.29',features=['tokio-runtime']}\n\
    tokio={version='1',features=['full']}\n[workspace]\n";

/// Appended to the generated module: runs `probe.py` against it in an embedded interpreter.
const HARNESS: &str = r#"
#[cfg(test)]
mod cancel_tests {
    use super::*;
    #[test]
    fn cancelled_tasks_drop_their_futures() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals.set_item("native", module).unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
"#;

fn run_probe(async_runtime: &str) {
    let directory = tempfile::tempdir().expect("fixture directory");
    let core = directory.path().join("sample-core");
    let binding = directory.path().join("sample-py");
    std::fs::create_dir_all(core.join("src")).expect("core directory");
    std::fs::create_dir_all(binding.join("src")).expect("binding directory");
    std::fs::write(core.join("Cargo.toml"), CORE_MANIFEST).expect("core manifest");
    std::fs::write(core.join("src/lib.rs"), CORE).expect("core source");

    let raw: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=['src/lib.rs']\n\
         [crates.python]\nmodule_name='_sample'\nasync_runtime='{async_runtime}'\n\
         [[crates.adapters]]\nname='items'\npattern='streaming'\ncore_path='items'\nowner_type='Feed'\n\
         item_type='String'\nerror_type='CoreError'\n\
         [[crates.adapters]]\nname='numbers'\npattern='streaming'\ncore_path='sample_core::Feed::numbers'\nowner_type='Feed'\n\
         item_type='String'\nerror_type='CoreError'\n\
         [[crates.adapters]]\nname='frames'\npattern='streaming'\ncore_path='frames'\nowner_type='Tape'\n\
         item_type='String'\nerror_type='CoreError'\n\
         [[crates.adapters]]\nname='stalled'\npattern='streaming'\ncore_path='stalled'\nowner_type='Tape'\n\
         item_type='String'\nerror_type='CoreError'\n"
    ))
    .expect("configuration");
    let config = raw.resolve().expect("resolved configuration").remove(0);
    let api = alef::extract::extractor::extract(&[&core.join("src/lib.rs")], "sample_core", "0.1.0", None)
        .expect("public extraction");
    let mut source = Pyo3Backend
        .generate_bindings(&api, &config)
        .expect("bindings")
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("native source")
        .content;

    source.push_str(HARNESS);
    std::fs::write(binding.join("Cargo.toml"), BINDING_MANIFEST).expect("binding manifest");
    std::fs::write(binding.join("src/lib.rs"), source).expect("binding source");
    std::fs::write(binding.join("src/probe.py"), PROBE).expect("probe");

    let mut command = std::process::Command::new("cargo");
    python_native::configure_python(&mut command);
    let output = command
        .args(["test", "--manifest-path"])
        .arg(binding.join("Cargo.toml"))
        .args(["--", "--nocapture"])
        .current_dir(&binding)
        .env("CARGO_TARGET_DIR", directory.path().join("target"))
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("cargo");
    let diagnostics = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{diagnostics}");
    assert!(diagnostics.contains("cancellation: 10 checks passed"), "{diagnostics}");
}

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn cancelling_a_task_drops_the_future_on_the_default_runtime() {
    run_probe("tokio");
}

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn cancelling_a_task_drops_the_future_on_the_managed_runtime() {
    run_probe("managed");
}
