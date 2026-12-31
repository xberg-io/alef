//! Skips, per language, the calls to items the binding leaves out because it cannot lend one of
//! their borrowed parameters.

use std::borrow::Cow;

use crate::codegen::borrow_shapes::{covers, omissions};
use crate::core::config::ResolvedCrateConfig;
use crate::core::config::e2e::{CallConfig, E2eConfig};
use crate::core::ir::{ApiSurface, EnumDef, FunctionDef, TypeDef};

/// `e2e` with each covered language added to `skip_languages` of the calls its binding cannot make,
/// which is what every test and snippet renderer already honors.
pub(crate) fn skip_omitted_calls<'a>(
    e2e: &'a E2eConfig,
    config: &ResolvedCrateConfig,
    types: &[TypeDef],
    enums: &[EnumDef],
    functions: &[FunctionDef],
) -> Cow<'a, E2eConfig> {
    let api = ApiSurface {
        types: types.to_vec(),
        enums: enums.to_vec(),
        functions: functions.to_vec(),
        ..ApiSurface::default()
    };
    let omitted: Vec<(Option<&str>, &str)> = omissions(&api, config).iter().map(|o| (o.owner, o.name)).collect();
    if omitted.is_empty() {
        return Cow::Borrowed(e2e);
    }
    let mut narrowed = e2e.clone();
    for call in std::iter::once(&mut narrowed.call).chain(narrowed.calls.values_mut()) {
        for language in config.languages.iter().copied().filter(|language| covers(*language)) {
            let key = language.to_string();
            let Some(name) = call.core_lookup_name(&key).map(Cow::into_owned) else {
                continue;
            };
            if leaves_out(&api, &omitted, &name, call, &key) {
                tracing::warn!(
                    language = %key,
                    function = %name,
                    "e2e calls are skipped: the binding leaves this item out"
                );
                call.skip_languages.push(key);
            }
        }
    }
    Cow::Owned(narrowed)
}

/// Whether the binding of `language` lacks the item `call` names: a free function, or with a client
/// factory or no such function, a method that every owner of that name leaves out.
fn leaves_out(
    api: &ApiSurface,
    omitted: &[(Option<&str>, &str)],
    name: &str,
    call: &CallConfig,
    language: &str,
) -> bool {
    let name = name.rsplit("::").next().unwrap_or_default();
    let has_client = call
        .overrides
        .get(language)
        .is_some_and(|over| over.client_factory.is_some());
    if !has_client && api.functions.iter().any(|function| function.name == name) {
        return omitted.contains(&(None, name));
    }
    let types = api
        .types
        .iter()
        .filter(|typ| !typ.is_trait)
        .map(|typ| (&typ.name, &typ.methods));
    let enums = api.enums.iter().map(|item| (&item.name, &item.methods));
    let mut owners = types
        .chain(enums)
        .filter(|(_, methods)| methods.iter().any(|method| method.name == name))
        .map(|(owner, _)| owner.as_str())
        .peekable();
    owners.peek().is_some() && owners.all(|owner| omitted.contains(&(Some(owner), name)))
}
