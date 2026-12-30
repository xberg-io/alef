//! #1453: a list of maps of structs converts to the core type and back.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn a_list_of_maps_of_structs_converts_both_ways() {
    pyo3_probe::run(
        "pyo3-vec-of-maps",
        "sample-core",
        "",
        include_str!("pyo3_vec_of_maps/core.rs"),
        include_str!("pyo3_vec_of_maps/probe.py"),
    );
}
