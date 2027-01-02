//! Elixir (Rustler) binding generator backend for alef.

mod elixir_escape;
mod wrapper_tests;
pub(crate) use elixir_escape::elixir_atom_body;
pub(crate) mod gen_bindings;
pub(crate) mod template_env;
pub mod trait_bridge;
mod type_map;

pub use gen_bindings::RustlerBackend;
pub(crate) use gen_bindings::{ElixirParamShape, elixir_param_shape, has_bridge_param};
