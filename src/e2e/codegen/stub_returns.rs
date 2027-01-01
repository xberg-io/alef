//! Return values a fixture authors for a trait-bridge stub.

use heck::ToLowerCamelCase;

use crate::codegen::naming::wire_variant_value;
use crate::core::ir::EnumDef;
use crate::e2e::fixture::Fixture;

pub(crate) mod wire;

/// The value `input.backend.<method>` gives the stub's `method`, so that an assertion on what
/// the call returns shows the registered backend was reached.
pub(crate) fn authored<'a>(fixture: &'a Fixture, method: &str) -> Option<&'a serde_json::Value> {
    authored_in(fixture.input.get("backend")?.as_object()?, method)
}

/// [`authored`] for a caller that holds `input.backend` already.
pub(crate) fn authored_in<'a>(
    backend: &'a serde_json::Map<String, serde_json::Value>,
    method: &str,
) -> Option<&'a serde_json::Value> {
    backend
        .get(method)
        .or_else(|| backend.get(&method.to_lower_camel_case()))
}

/// The name a stub registers under, which its teardown unregisters.
pub(crate) fn backend_name(fixture: &Fixture) -> String {
    if let Some(input) = fixture.input.as_object() {
        let nested = input.values().filter_map(|value| value.get("name"));
        let strings = input.values();
        if let Some(name) = input
            .get("name")
            .into_iter()
            .chain(nested)
            .chain(strings)
            .find_map(serde_json::Value::as_str)
        {
            return name.to_string();
        }
    }
    fixture.id.clone()
}

/// What a stub method says when it has no value to return, warning while generating.
pub(crate) fn must_author(language: &str, fixture_id: &str, method: &str) -> String {
    let message = format!("author input.backend.{method}: the stub has no default value for it");
    tracing::warn!(language, fixture = fixture_id, "{message}");
    message
}

/// The wire name serde reads for the default of an enum that a bare string can spell: the
/// `#[default]` variant, else the first one, among those without fields. `None` for a tagged or
/// untagged enum, or one whose variants all carry data.
pub(crate) fn default_variant(enums: &[EnumDef], name: &str) -> Option<String> {
    let definition = enums.iter().find(|definition| definition.name == name)?;
    if definition.serde_tag.is_some() || definition.serde_untagged {
        return None;
    }
    let mut fieldless = definition.variants.iter().filter(|variant| variant.fields.is_empty());
    let first = fieldless.clone().next();
    let variant = fieldless.find(|variant| variant.is_default).or(first)?;
    Some(wire_variant_value(
        &variant.name,
        variant.serde_rename.as_deref(),
        definition.serde_rename_all.as_deref(),
    ))
}
