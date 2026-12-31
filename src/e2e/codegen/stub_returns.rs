//! Return values a fixture authors for a trait-bridge stub.

use crate::e2e::fixture::Fixture;

pub(crate) mod wire;

/// The value `input.backend.<method>` gives the stub's `method`, so that an assertion on what
/// the call returns shows the registered backend was reached.
pub(crate) fn authored<'a>(fixture: &'a Fixture, method: &str) -> Option<&'a serde_json::Value> {
    fixture.input.get("backend")?.get(method)
}
