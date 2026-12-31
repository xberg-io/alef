//! #1415: a dataclass holding maps of dataclasses and enums converts to the native class.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn maps_of_dataclasses_convert_to_native() {
    pyo3_probe::run(
        "pyo3-nested-map",
        "sample-core",
        "",
        include_str!("pyo3_nested_map/core.rs"),
        include_str!("pyo3_nested_map/probe.py"),
    );
}
