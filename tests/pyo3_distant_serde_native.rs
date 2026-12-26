//! A data enum keeps its Python constructor and `to_json` when its serde impls come from
//! `serde_with` derives or sit in another module.

#[path = "support/python_native.rs"]
mod python_native;

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const CORE: &str = include_str!("fixtures/distant_serde/core.rs.txt");

const CORE_MANIFEST: &str = "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nserde={version='1',features=['derive']}\nserde_with='3'\n";

const BINDING_MANIFEST: &str = "[package]\nname='sample-py'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nsample-core={path='../sample-core'}\nserde={version='1',features=['derive']}\n\
    serde_json='1'\npyo3={version='0.29',features=['auto-initialize']}\n[workspace]\n";

const PROBE: &str = r#"
target = native.Target("named:x")
assert native.describe(target) == "named:x", native.describe(target)
assert target.to_json() == '"named:x"', target.to_json()
mode = native.Mode(7)
assert native.measure(mode) == 7
assert mode.to_json() == "7", mode.to_json()
assert hasattr(target, "named") and hasattr(mode, "sized")
print("distant serde: passed", flush=True)
"#;

/// Appended to the generated module: runs `probe.py` against it in an embedded interpreter.
const HARNESS: &str = r#"
#[cfg(test)]
mod distant_serde_tests {
    use super::*;
    #[test]
    fn data_enums_keep_their_json_surface() {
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

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn data_enums_with_distant_serde_impls_keep_their_json_surface() {
    let directory = tempfile::tempdir().expect("fixture directory");
    let core = directory.path().join("sample-core");
    let binding = directory.path().join("sample-py");
    std::fs::create_dir_all(core.join("src")).expect("core directory");
    std::fs::create_dir_all(binding.join("src")).expect("binding directory");
    std::fs::write(core.join("Cargo.toml"), CORE_MANIFEST).expect("core manifest");
    std::fs::write(core.join("src/lib.rs"), CORE).expect("core source");

    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample-core'\nsources=['src/lib.rs']\n\
         [crates.python]\nmodule_name='_sample'\n",
    )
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
    assert!(diagnostics.contains("distant serde: passed"), "{diagnostics}");
}
