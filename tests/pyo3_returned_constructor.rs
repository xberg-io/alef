//! #1459: the native constructor of a returned struct accepts the public nested dataclasses.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::NewAlefConfig;

#[test]
fn the_native_constructor_accepts_public_dataclasses() {
    pyo3_probe::run(
        "pyo3-returned-constructor",
        "sample",
        "",
        include_str!("pyo3_returned_constructor/core.rs"),
        include_str!("pyo3_returned_constructor/probe.py"),
    );
}

/// The package the module's own `__name__` names, which is not the configured one here.
#[test]
fn the_native_constructor_follows_the_installed_package() {
    pyo3_probe::run_installed(
        Some("vendor"),
        "pyo3-namespaced-constructor",
        "sample",
        "",
        include_str!("pyo3_returned_constructor/core.rs"),
        include_str!("pyo3_returned_constructor/namespaced_probe.py"),
    );
}

#[test]
fn the_stub_of_that_constructor_names_both_classes() {
    let config = toml::from_str::<NewAlefConfig>(
        "[workspace]\nlanguages=['python']\n[[crates]]\nname='sample'\nsources=[]\n[crates.python]\nmodule_name='_sample'\n[crates.python.stubs]\noutput='sample'\n",
    )
    .unwrap()
    .resolve()
    .unwrap()
    .remove(0);
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("lib.rs");
    std::fs::write(&source, include_str!("pyo3_returned_constructor/core.rs")).unwrap();
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample", "0.0.0", None).unwrap();

    let stub = &Pyo3Backend.generate_type_stubs(&api, &config).unwrap()[0].content;

    assert!(stub.contains("from . import options"), "{stub}");
    for annotation in [
        "retry: Retry | options.Retry | None = None",
        "maybe: Retry | options.Retry | None = None",
        "listed: list[Retry] | list[options.Retry]",
        "named: dict[str, Retry] | dict[str, options.Retry]",
    ] {
        assert!(stub.contains(annotation), "missing `{annotation}` in:\n{stub}");
    }
}
