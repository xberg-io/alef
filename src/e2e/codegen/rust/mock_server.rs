//! Mock server source generation for Rust e2e tests.

mod binary;
mod common_module;
mod origins;
mod request_counter;
mod response_body;
mod route_loading;
mod runtime_server;
mod server_module;
mod setup;
mod tls;

#[cfg(test)]
mod request_counter_and_origins_tests;

#[cfg(test)]
mod tests;

#[cfg(test)]
mod tls_tests;

#[cfg(test)]
mod truncation_tests;

pub use binary::render_mock_server_binary;
pub(super) use binary::render_mock_server_binary_with;
pub use common_module::{render_common_module, render_runtime_module};
pub use server_module::render_mock_server_module;
pub(super) use server_module::render_mock_server_module_with;
pub use setup::render_mock_server_setup;
