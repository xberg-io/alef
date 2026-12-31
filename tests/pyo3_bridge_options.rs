//! A trait-bridge host receives the public dataclass the package exports, not the native object.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

const BRIDGE: &str = "error_type='CoreError'\nerror_constructor='sample_core::CoreError::new({msg})'\n\
                      [[crates.trait_bridges]]\ntrait_name='Worker'\ntype_alias='Worker'\nparam_name='worker'\n";

#[test]
fn a_host_receives_the_public_dataclass() {
    pyo3_probe::run(
        "pyo3-bridge-options",
        "sample-core",
        BRIDGE,
        include_str!("pyo3_bridge_options/core.rs"),
        include_str!("pyo3_bridge_options/probe.py"),
    );
}

#[test]
fn a_host_of_a_namespaced_package_receives_the_public_dataclass() {
    pyo3_probe::run_installed(
        Some("vendor"),
        "pyo3-bridge-options-namespaced",
        "sample-core",
        BRIDGE,
        include_str!("pyo3_bridge_options/core.rs"),
        include_str!("pyo3_bridge_options/namespaced_probe.py"),
    );
}
