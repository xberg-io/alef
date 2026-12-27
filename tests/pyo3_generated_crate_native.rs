//! Generated Python bindings that build and behave: data enums without serde (#1289).

#[path = "support/python_native.rs"]
mod python_native;

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

const CORE_MANIFEST: &str = "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nserde={version='1',features=['derive']}\nthiserror='2'\n";

const BINDING_MANIFEST: &str = "[package]\nname='sample-py'\nversion='0.1.0'\nedition='2024'\n\
    [dependencies]\nsample-core={path='../sample-core'}\nserde={version='1',features=['derive']}\n\
    serde_json='1'\npyo3={version='0.29',features=['auto-initialize']}\n\
    pyo3-async-runtimes={version='0.29',features=['tokio-runtime']}\n\
    tokio={version='1',features=['full']}\n[workspace]\n";

/// Appended to the generated module: runs `probe.py` against it in an embedded interpreter.
const HARNESS: &str = r#"
#[cfg(test)]
mod generated_crate_tests {
    use super::*;
    #[test]
    fn probe() {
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

/// Generate the bindings for `core_source`, build them and run `probe` against the module.
fn run_probe(core_source: &str, probe: &str) {
    let directory = tempfile::tempdir().expect("fixture directory");
    let core = directory.path().join("sample-core");
    let binding = directory.path().join("sample-py");
    std::fs::create_dir_all(core.join("src")).expect("core directory");
    std::fs::create_dir_all(binding.join("src")).expect("binding directory");
    std::fs::write(core.join("Cargo.toml"), CORE_MANIFEST).expect("core manifest");
    std::fs::write(core.join("src/lib.rs"), core_source).expect("core source");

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
    std::fs::write(binding.join("src/probe.py"), probe).expect("probe");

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
    assert!(diagnostics.contains("probe: passed"), "{diagnostics}");
}

const PLAIN_ENUM_CORE: &str = r#"
#[derive(Clone)]
pub enum Algorithm {
    Single { key: u64 },
    Dual { key: u64, alpha: f64 },
}

#[derive(Clone)]
pub enum Source {
    Named(String),
    Empty,
}

#[derive(Clone)]
pub struct Profile {
    pub algorithm: Algorithm,
    pub sources: Vec<Source>,
}

#[derive(Clone)]
pub struct Batch {
    pub profiles: Vec<Profile>,
}

pub fn inspect(profile: Profile) -> bool {
    matches!(profile.algorithm, Algorithm::Single { .. })
}

pub fn count(batch: Batch) -> usize {
    batch.profiles.len()
}
"#;

const PLAIN_ENUM_PROBE: &str = r#"
single = native.Profile(native.Algorithm.single(key=1), [])
assert native.inspect(single) is True
dual = native.Profile(native.Algorithm.dual(key=1, alpha=0.5), [])
assert native.inspect(dual) is False
assert native.count(native.Batch([single, dual])) == 2
print("probe: passed", flush=True)
"#;

#[test]
#[ignore = "requires Python and cached PyO3 dependencies"]
fn a_record_holding_a_data_enum_without_serde_compiles() {
    run_probe(PLAIN_ENUM_CORE, PLAIN_ENUM_PROBE);
}
