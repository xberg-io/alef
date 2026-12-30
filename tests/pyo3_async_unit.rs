//! #1409: an async method or function returning `()` resolves to `None` in Python.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn async_unit_results_are_none_in_python() {
    pyo3_probe::run(
        "pyo3-async-unit",
        "sample-core",
        "",
        include_str!("pyo3_async_unit/core.rs"),
        include_str!("pyo3_async_unit/probe.py"),
    );
}
