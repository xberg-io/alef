//! Python (PyO3) binding generator backend for alef.

// pub(crate): e2e::codegen::python calls gen_bindings::crate_has_serde to mirror this backend's
// from_json eligibility gate. ~keep
#[cfg(test)]
mod adapter_return_type_tests;
#[cfg(test)]
mod builtin_shadowing_tests;
#[cfg(test)]
mod constructor_keyword_tests;
#[cfg(test)]
mod converter_keyword_tests;
mod enum_methods;
#[cfg(test)]
mod forwarded_method_tests;
pub(crate) mod gen_bindings;
mod gen_stubs;
mod keyword_params;
#[cfg(test)]
mod kwarg_unpack_tests;
#[cfg(test)]
mod method_conversion_tests;
#[cfg(test)]
mod optional_dto_argument_tests;
#[cfg(test)]
mod plain_function_dataclass_return_conversion_tests;
#[cfg(test)]
mod plain_function_typed_error_conversion_tests;
#[cfg(test)]
mod public_return_type_tests;
mod py_signature;
#[cfg(test)]
mod return_field_type_tests;
#[cfg(test)]
mod signature_agreement_tests;
mod template_env;
pub mod trait_bridge;
mod type_map;
mod value_traits;
mod wrapper_tests;

pub use gen_bindings::Pyo3Backend;
