//! Skips, per language, the calls to items the binding leaves out: it cannot lend one of their
//! borrowed parameters, or a field accessor takes the C symbol of a static method.

use std::borrow::Cow;

use crate::codegen::borrow_shapes::{covers, omissions};
use crate::codegen::c_consumer::field_accessor::FieldAccessors;
use crate::core::config::e2e::{CallConfig, E2eConfig};
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, EnumDef, FunctionDef, TypeDef};
use crate::e2e::codegen::client_factory::{call_client_factory, php_factory};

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
    let accessors = FieldAccessors::new(&api, config);
    let shadowed: Vec<(Option<&str>, &str)> = api
        .types
        .iter()
        .flat_map(|typ| {
            let methods = typ.methods.iter().filter(|method| accessors.shadows(typ, method));
            methods.map(|method| (Some(typ.name.as_str()), method.name.as_str()))
        })
        .collect();
    if omitted.is_empty() && shadowed.is_empty() {
        return Cow::Borrowed(e2e);
    }
    let mut narrowed = e2e.clone();
    for call in std::iter::once(&mut narrowed.call).chain(narrowed.calls.values_mut()) {
        for language in config.languages.iter().copied() {
            let (key, left_out) = if covers(language) {
                (language.to_string(), &omitted)
            } else if let Some(key) = c_abi_suite(language) {
                (key, &shadowed)
            } else {
                continue;
            };
            let Some(name) = call.core_lookup_name(&key).map(Cow::into_owned) else {
                continue;
            };
            // Read from the config as written: what a call inherits is what the renderers see.
            if leaves_out(&api, left_out, &name, has_client(e2e, call, &key)) {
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

/// The e2e suite of a binding on the C ABI. Java and Kotlin/Native are on it through the same
/// symbols as C, Go, C# and Zig.
fn c_abi_suite(language: Language) -> Option<String> {
    match language {
        Language::Ffi => Some("c".to_owned()),
        Language::Go | Language::Csharp | Language::Java | Language::Kotlin | Language::Zig => {
            Some(language.to_string())
        }
        _ => None,
    }
}

/// Whether the renderers of `language` call `call` as a method of a client.
fn has_client(e2e: &E2eConfig, call: &CallConfig, language: &str) -> bool {
    if language == "php" {
        php_factory(e2e, call).is_some_and(|factory| !factory.is_empty())
    } else {
        call_client_factory(e2e, call, language).is_some()
    }
}

/// Whether the binding of `language` lacks the item `call` names: a free function, or with a client
/// factory or no such function, a method that every owner of that name leaves out.
fn leaves_out(api: &ApiSurface, omitted: &[(Option<&str>, &str)], name: &str, has_client: bool) -> bool {
    let name = name.rsplit("::").next().unwrap_or_default();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{FieldDef, MethodDef, PrimitiveType, TypeRef};

    #[test]
    fn a_static_method_a_field_accessor_shadows_is_skipped_by_the_c_abi_suites_only() {
        let typ = TypeDef {
            name: "ServerConfig".into(),
            fields: vec![FieldDef {
                name: "development".into(),
                ty: TypeRef::Primitive(PrimitiveType::Bool),
                ..Default::default()
            }],
            methods: vec![MethodDef {
                name: "development".into(),
                is_static: true,
                ..Default::default()
            }],
            ..Default::default()
        };
        let config = ResolvedCrateConfig {
            languages: vec![Language::Ffi, Language::Go, Language::Python],
            ..Default::default()
        };
        let mut e2e = E2eConfig::default();
        e2e.call.function = "development".into();

        let narrowed = skip_omitted_calls(&e2e, &config, &[typ], &[], &[]);

        assert_eq!(narrowed.call.skip_languages, ["c", "go"]);
    }
}
