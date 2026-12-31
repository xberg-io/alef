//! #1452: `async` methods of a struct bound field by field run the core method.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn async_methods_of_a_value_struct_delegate_to_the_core() {
    pyo3_probe::run(
        "pyo3-async-value-methods",
        "sample-core",
        "",
        include_str!("pyo3_async_value_methods/core.rs"),
        include_str!("pyo3_async_value_methods/probe.py"),
    );
}
