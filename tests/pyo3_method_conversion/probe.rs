#[cfg(test)]
mod method_conversion_runtime {
    use super::*;

    #[test]
    fn should_convert_public_types_on_class_methods() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            py.import("sys")
                .unwrap()
                .getattr("modules")
                .unwrap()
                .set_item("sample._sample", &module)
                .unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals
                .set_item("package_root", concat!(env!("CARGO_MANIFEST_DIR"), "/.."))
                .unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
