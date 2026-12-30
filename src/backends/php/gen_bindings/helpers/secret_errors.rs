//! The `from_json` error of a PHP class, without the input for a type that holds a secret.

use crate::codegen::secret_errors::{json_message, secret_type_in};

/// The `map_err` closure for JSON decoded into `name`.
pub(crate) fn json_error_closure(name: &str) -> String {
    match secret_type_in(name) {
        Some(secret) => format!("|e| PhpException::from_message({})", json_message(&secret)),
        None => "|e| PhpException::from_message(e.to_string())".to_string(),
    }
}
