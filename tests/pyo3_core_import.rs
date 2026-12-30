//! #1417: `core_import`, not the config's crate name, decides which enum gates the binding owns.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn a_gated_host_enum_keeps_comparisons_when_core_import_names_the_core() {
    pyo3_probe::run(
        "pyo3-core-import",
        "sample",
        "core_import='sample_core'",
        include_str!("pyo3_core_import/core.rs"),
        include_str!("pyo3_core_import/probe.py"),
    );
}
