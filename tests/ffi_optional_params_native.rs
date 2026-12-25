//! Optional enum and optional borrowed parameters compile in the generated C ABI crate.

#[path = "support/ffi_cancel.rs"]
mod ffi_cancel;

const FIXTURE: &str = include_str!("fixtures/ffi_optional_params/core.rs.txt");

#[test]
#[ignore = "requires Cargo FFI dependencies"]
fn should_compile_optional_enum_and_optional_borrowed_parameters_in_the_c_abi() {
    let directory = tempfile::tempdir().expect("native fixture");
    let root = directory.path();
    let (api, config) = ffi_cancel::prepare(root, FIXTURE);
    assert!(ffi_cancel::build_library(root, &api, &config).is_file());
}
