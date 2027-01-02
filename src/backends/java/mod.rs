//! Java (Panama FFM) binding generator backend for alef.

pub mod gen_bindings;
pub mod gen_visitor;
pub(crate) mod naming;
pub(crate) mod template_env;
pub(crate) mod type_map;
mod wrapper_tests;

pub use gen_bindings::JavaBackend;
