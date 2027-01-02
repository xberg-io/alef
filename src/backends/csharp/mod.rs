//! C# (P/Invoke) binding generator backend for alef.

pub(crate) mod gen_bindings;
pub mod gen_visitor;
pub mod gen_visitor_bridge;
pub(crate) mod template_env;
pub mod trait_bridge;
pub(crate) mod type_map;
mod wrapper_tests;

pub use gen_bindings::CsharpBackend;
