//! `[crates.core_cancellation]`: the core's own per-call cancellation token.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Routes exported async functions to a core entry point that takes per-call options, so that a
/// host that cancels a call also signals the core's token.
///
/// The generated Python, Node and C FFI bindings (and the hosts built on the FFI) create one token
/// for each call and cancel it when the call's future is dropped before it returns.
///
/// ```toml
/// [crates.core_cancellation]
/// token = "my_crate::CancellationToken"
/// options = "my_crate::CallOptions"
///
/// [crates.core_cancellation.functions]
/// process = "my_crate::process_with_options"
/// ```
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CoreCancellationConfig {
    /// Rust path of the token type. It implements `Default` and `Clone` and has `cancel(&self)`.
    pub token: String,
    /// Rust path of the per-call options type. It implements `Default`.
    pub options: String,
    /// Method of the options type that takes the token by value and returns the options.
    #[serde(default = "default_attach")]
    pub attach: String,
    /// Exported async function name to the Rust path of its per-call entry point, which takes the
    /// same parameters followed by `&options`.
    pub functions: BTreeMap<String, String>,
}

fn default_attach() -> String {
    "with_cancel".to_string()
}
