#[cfg(test)]
mod signature_agreement {
    use super::*;

    #[test]
    fn should_agree_with_the_stub_signatures() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals.set_item("_sample", &module).unwrap();
            globals.set_item("stubs", include_str!("stubs.pyi")).unwrap();
            globals.set_item("facade", include_str!("api.py")).unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
