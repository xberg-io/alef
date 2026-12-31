//! #1454: a parameter that is a map of structs or enums converts to the core map.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn map_of_structs_parameters_convert_to_the_core() {
    pyo3_probe::run(
        "pyo3-map-params",
        "sample-core",
        "",
        include_str!("pyo3_map_params/core.rs"),
        include_str!("pyo3_map_params/probe.py"),
    );
}
