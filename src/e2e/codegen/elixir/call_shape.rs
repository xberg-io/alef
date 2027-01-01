//! How the generated Elixir facade is called and what it hands back, shared by the e2e tests and
//! the documentation snippets.

use crate::core::config::e2e::{CallConfig, CallOverride};
use crate::core::ir::{FunctionDef, TypeRef};
use crate::e2e::config::{ArgMapping, E2eConfig};

/// Whether `call` is made with one keyword list.
///
/// The default call's override reaches only calls of the same function: every other function has
/// its own signature.
pub(super) fn keyword_args(e2e_config: &E2eConfig, call: &CallConfig, lang: &str) -> bool {
    let overrides_it = |call: &CallConfig| call.overrides.get(lang).is_some_and(|o| o.keyword_args);
    overrides_it(call) || (call.function == e2e_config.call.function && overrides_it(&e2e_config.call))
}

pub(super) struct ResultShape {
    /// The call returns `{:ok, value} | {:error, reason}`.
    pub returns_result: bool,
    /// The success value carries nothing.
    pub returns_void: bool,
}

/// The facade tags the result of a fallible or async function. An override states otherwise, and
/// the call config answers for a function the IR does not declare, and for a registration, which
/// goes through the trait bridge's `:ok | :error` delegate. ~keep
pub(super) fn result_shape(
    call: &CallConfig,
    call_override: Option<&CallOverride>,
    function_name: &str,
    has_client_factory: bool,
    args: &[ArgMapping],
    functions: &[FunctionDef],
) -> ResultShape {
    let registers_backend = args.iter().any(|arg| arg.arg_type == "test_backend");
    let function = functions
        .iter()
        .find(|function| !has_client_factory && !registers_backend && function.name == function_name);
    let tagged = function.map(|function| function.is_async || function.error_type.is_some());
    ResultShape {
        returns_result: call_override
            .and_then(|o| o.returns_result)
            .or(has_client_factory.then_some(true))
            .or(tagged)
            .unwrap_or(call.returns_result),
        returns_void: call.returns_void
            || (tagged == Some(true) && function.is_some_and(|f| matches!(f.return_type, TypeRef::Unit))),
    }
}
