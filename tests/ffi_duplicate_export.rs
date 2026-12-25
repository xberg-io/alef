//! A free function named like a field accessor must fail FFI generation, not the FFI crate build.

#[allow(dead_code)]
#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

use alef::backends::ffi::FfiBackend;
use alef::core::backend::Backend;

const GAUGE: &str = "
#[derive(Clone, serde::Serialize, serde::Deserialize)]
pub struct Gauge {
    pub level: u32,
}
";

fn generate(function: &str) -> anyhow::Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let (api, config) = ffi_cancel::prepare(dir.path(), &format!("{GAUGE}pub fn {function}() -> u32 {{ 0 }}\n"));
    FfiBackend.generate_bindings(&api, &config).map(|_| ())
}

#[test]
fn should_reject_a_free_function_named_like_a_field_accessor() {
    let error = generate("gauge_level").expect_err("the two share the symbol `sample_gauge_level`");

    assert!(error.to_string().contains("sample_gauge_level"), "{error}");
}

#[test]
fn should_generate_when_the_names_differ() {
    generate("read_level").expect("generates");
}
