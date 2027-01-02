//! How the generated Elixir facade is called and what it hands back, shared by the e2e tests and
//! the documentation snippets.

use crate::codegen::generators::trait_bridge::is_trait_bridge_managed_fn;
use crate::core::config::e2e::{CallConfig, CallOverride};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{FunctionDef, TypeRef};
use crate::e2e::config::E2eConfig;

/// Whether `call` is made with one keyword list.
///
/// The default call's override reaches only calls of the same function: every other function has
/// its own signature.
pub(super) fn keyword_args(e2e_config: &E2eConfig, call: &CallConfig, lang: &str) -> bool {
    let overrides_it = |call: &CallConfig| call.overrides.get(lang).is_some_and(|o| o.keyword_args);
    let default = &e2e_config.call;
    overrides_it(call) || (call.core_lookup_name(lang) == default.core_lookup_name(lang) && overrides_it(default))
}

/// The function of the IR whose facade `call` goes through, whose parameters then decide how it
/// is called. `None` for a call the facade does not build from such a function: a client method,
/// an adapter, a trait bridge's lifecycle function or an excluded one.
pub(super) fn facade_function<'a>(
    e2e_config: &E2eConfig,
    call: &CallConfig,
    config: &ResolvedCrateConfig,
    functions: &'a [FunctionDef],
) -> Option<&'a FunctionDef> {
    let has_client_factory = [call, &e2e_config.call]
        .iter()
        .any(|call| call.overrides.get("elixir").is_some_and(|o| o.client_factory.is_some()));
    let name = call.core_lookup_name("elixir")?;
    let bridges: Vec<_> = config.trait_bridges_for(Language::Elixir).cloned().collect();
    let excluded = config
        .elixir
        .as_ref()
        .is_some_and(|elixir| elixir.exclude_functions.iter().any(|excluded| *excluded == name));
    let replaced = has_client_factory
        || excluded
        || is_trait_bridge_managed_fn(&name, &bridges)
        || config.adapters.iter().any(|adapter| adapter.name == name);
    functions.iter().find(|function| !replaced && function.name == name)
}

/// The assertion that a bare value is not a failure: `nil`, `:error` or `{:error, message}`.
pub(super) fn refutes_failure(value: &str) -> String {
    format!("refute match?({{:error, _}}, {value}) or {value} in [nil, :error]")
}

pub(super) struct ResultShape {
    /// The call returns `{:ok, value} | {:error, reason}`.
    pub returns_result: bool,
    /// The success value carries nothing.
    pub returns_void: bool,
}

/// The facade tags the result of a fallible or async function. A trait bridge's lifecycle NIF
/// answers `:ok | {:error, message}` instead, never `{:ok, _}`. An override states otherwise, and the call config
/// answers for a function the facade does not take from the IR. ~keep
pub(super) fn result_shape(
    call: &CallConfig,
    call_override: Option<&CallOverride>,
    function_name: &str,
    has_client_factory: bool,
    config: &ResolvedCrateConfig,
    functions: &[FunctionDef],
) -> ResultShape {
    let stated = call_override.and_then(|o| o.returns_result);
    // The same bridges `native.rs` replaces the ordinary NIF for. ~keep
    let bridges: Vec<_> = config.trait_bridges_for(Language::Elixir).cloned().collect();
    if !has_client_factory && is_trait_bridge_managed_fn(function_name, &bridges) {
        return ResultShape {
            returns_result: stated.unwrap_or(false),
            returns_void: call.returns_void,
        };
    }
    let excluded = config
        .elixir
        .as_ref()
        .is_some_and(|elixir| elixir.exclude_functions.iter().any(|name| name == function_name));
    let function = functions
        .iter()
        .find(|function| !has_client_factory && !excluded && function.name == function_name);
    let tagged = function.map(|function| function.is_async || function.error_type.is_some());
    ResultShape {
        returns_result: stated
            .or(has_client_factory.then_some(true))
            .or(tagged)
            .unwrap_or(call.returns_result),
        returns_void: call.returns_void
            || (tagged == Some(true) && function.is_some_and(|f| matches!(f.return_type, TypeRef::Unit))),
    }
}
