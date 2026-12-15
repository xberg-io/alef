#[cfg(test)]
mod optional_container_getters {
    use super::*;

    #[test]
    fn should_read_none_and_copy_present_optional_containers() {
        Python::initialize();
        Python::attach(|py| {
            let module = PyModule::new(py, "_sample").unwrap();
            _sample(&module).unwrap();
            let empty = Bound::new(py, Metadata::from(sample_core::Metadata::default())).unwrap();
            let filled = Bound::new(
                py,
                Metadata::from(sample_core::Metadata {
                    authors: Some(vec!["ada".into()]),
                    extra: Some([("k".to_string(), "v".to_string())].into()),
                }),
            )
            .unwrap();
            let globals = pyo3::types::PyDict::new(py);
            globals.set_item("empty", &empty).unwrap();
            globals.set_item("filled", &filled).unwrap();
            let script = std::ffi::CString::new(include_str!("probe.py")).unwrap();
            py.run(&script, Some(&globals), None).unwrap();
        });
    }
}
