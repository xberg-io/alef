//! #1414: the accessors of a single-variant data enum compile under `-D warnings`.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn single_variant_enum_accessors_compile_without_warnings() {
    pyo3_probe::run(
        "pyo3-single-variant",
        "sample-core",
        "",
        include_str!("pyo3_single_variant/core.rs"),
        include_str!("pyo3_single_variant/probe.py"),
    );
}
