#[cfg(test)]
mod enum_values {
    use super::*;

    #[test]
    fn should_expose_unit_variants_enum_methods_and_value_comparisons() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals.set_item("_sample", &module).unwrap();
            globals.set_item("EXTRA", cfg!(feature = "extra")).unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
