//! #1489: `options.py` spells enum defaults as serde reads them, renames included.
//! Extracts a real core crate, builds the generated binding and drives it from Python.

#[path = "support/pyo3_probe.rs"]
mod pyo3_probe;

#[test]
fn options_defaults_carry_the_serde_wire_name() {
    pyo3_probe::run(
        "pyo3-enum-default-wire",
        "sample-core",
        "",
        include_str!("pyo3_enum_default_wire/core.rs"),
        include_str!("pyo3_enum_default_wire/probe.py"),
    );
}
