use crate::backends::pyo3::Pyo3Backend;
use crate::core::backend::Backend;
use crate::test_support::{dynamic_wrappers, toolchain};

#[test]
fn generated_python_tests_run_and_catch_broken_wrappers() {
    let config = dynamic_wrappers::config("python", "");
    let files = Pyo3Backend
        .generate_public_api(&dynamic_wrappers::surface(), &config)
        .expect("generate");
    let Some(python) = toolchain::PYTHON.open() else {
        return;
    };
    let directory = tempfile::tempdir().expect("temporary project");
    dynamic_wrappers::write(directory.path(), &files);
    let project = directory.path().join("packages/python");
    let api = project.join("demo/api.py");
    let options = project.join("demo/options.py");
    dynamic_wrappers::assert_suite_catches(
        &python,
        &["-B", "-m", "unittest", "discover", "-s", "tests"],
        &project,
        &[
            (&api, "weight=value.weight,", ""),
            (&api, "retries=value.retries,", "retries=value.name,"),
            (&api, "title=title, count=count", "title=count, count=title"),
            (&api, "_rust.fetch(url=url)", "_rust.fetch(url=\"\")"),
            (&options, "weight=native.weight,", ""),
        ],
    );
}
