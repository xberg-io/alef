//! Fixtures calling what a binding's configured features compile out.
//!
//! These bindings drop `#[cfg]`-gated items from their surface by their own feature list, so a test
//! or snippet naming one does not compile. Kotlin Android is not listed: its generator renders such
//! fixtures as disabled tests. ~keep

use std::collections::HashSet;

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, cfg_feature_satisfied};
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::{Fixture, FixtureGroup};
use crate::e2e::fixture_api::FixtureApi;

/// The calls one language's binding does not declare.
#[derive(Default)]
pub(crate) struct CompiledOut {
    /// Call name to the gate that removes it.
    calls: std::collections::HashMap<String, String>,
}

impl CompiledOut {
    pub(crate) fn new(language: &str, config: &ResolvedCrateConfig, api: FixtureApi<'_>) -> Self {
        let Some(enabled) = enabled_features(language, config, api) else {
            return Self::default();
        };
        let enabled: HashSet<&str> = enabled.iter().map(String::as_str).collect();
        Self::from_features(api, &enabled)
    }

    fn from_features(api: FixtureApi<'_>, enabled: &HashSet<&str>) -> Self {
        let holds = |cfg: &Option<String>| cfg_feature_satisfied(cfg.as_deref(), enabled);
        let functions = api.functions.iter().map(|f| (&f.name, f.cfg.clone(), holds(&f.cfg)));
        let methods = (api.type_defs.iter().map(|t| (&t.cfg, &t.methods)))
            .chain(api.enums.iter().map(|e| (&e.cfg, &e.methods)))
            .flat_map(|(owner, methods)| {
                methods.iter().map(move |m| {
                    (
                        &m.name,
                        m.cfg.clone().or_else(|| owner.clone()),
                        holds(owner) && holds(&m.cfg),
                    )
                })
            })
            .chain(
                api.errors
                    .iter()
                    .flat_map(|e| e.methods.iter().map(|m| (&m.name, m.cfg.clone(), holds(&m.cfg)))),
            );
        let mut kept = HashSet::new();
        let mut calls = std::collections::HashMap::new();
        for (name, cfg, enabled) in functions.chain(methods) {
            match (enabled, cfg) {
                (false, Some(cfg)) => {
                    calls.insert(name.clone(), cfg);
                }
                _ => {
                    kept.insert(name.clone());
                }
            }
        }
        calls.retain(|name, _| !kept.contains(name));
        Self { calls }
    }

    /// The gate that removes the fixture's call, or one of its `follow_up` calls.
    pub(crate) fn gate(&self, fixture: &Fixture, language: &str, e2e_config: &E2eConfig) -> Option<&str> {
        // A protocol fixture drives a server and makes no call. ~keep
        if fixture.http.is_some() || fixture.websocket.is_some() || fixture.asyncapi.is_some() {
            return None;
        }
        let gated = |call: &Fixture| {
            let resolved = e2e_config.resolve_call_for_fixture(
                call.call.as_deref(),
                &call.id,
                &call.resolved_category(),
                &call.tags,
                &call.input,
            );
            let name = resolved.core_lookup_name(language)?;
            self.calls.get(name.as_ref()).map(String::as_str)
        };
        gated(fixture).or_else(|| fixture.follow_up_fixtures().find_map(|step| gated(&step)))
    }

    /// `groups` without the fixtures whose calls are compiled out, naming each one left out.
    pub(crate) fn retain(&self, groups: &[FixtureGroup], language: &str, e2e_config: &E2eConfig) -> Vec<FixtureGroup> {
        groups
            .iter()
            .filter_map(|group| {
                let mut group = group.clone();
                group.fixtures.retain(|fixture| {
                    let gate = self.gate(fixture, language, e2e_config);
                    if let Some(gate) = gate {
                        tracing::warn!(
                            "[{language}] fixture `{}` is left out: its call is gated on {gate}, \
                             which the language's features do not enable",
                            fixture.id
                        );
                    }
                    gate.is_none()
                });
                (!group.fixtures.is_empty()).then_some(group)
            })
            .collect()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.calls.is_empty()
    }
}

/// The features the language's binding generator filters its surface with.
fn enabled_features(language: &str, config: &ResolvedCrateConfig, api: FixtureApi<'_>) -> Option<Vec<String>> {
    let binding = match language {
        "go" => Language::Go,
        "java" => Language::Java,
        "csharp" => Language::Csharp,
        "zig" => Language::Zig,
        "kotlin" => Language::Kotlin,
        "swift" => {
            let surface = ApiSurface {
                types: api.type_defs.to_vec(),
                enums: api.enums.to_vec(),
                functions: api.functions.to_vec(),
                errors: api.errors.to_vec(),
                ..ApiSurface::default()
            };
            let core_crate_dir = config.core_crate_for_language(Language::Swift);
            return Some(
                crate::backends::swift::gen_rust_crate::feature_gate::effective_swift_codegen_features(
                    &surface,
                    config,
                    &core_crate_dir,
                ),
            );
        }
        _ => return None,
    };
    Some(crate::codegen::cfg::enabled_features_for_language(config, binding))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::ir::{FunctionDef, MethodDef, TypeDef};

    fn gated(name: &str) -> FunctionDef {
        FunctionDef {
            name: name.to_string(),
            cfg: Some("feature = \"extra\"".to_string()),
            ..FunctionDef::default()
        }
    }

    fn compiled_out(functions: &[FunctionDef], type_defs: &[TypeDef]) -> CompiledOut {
        let api = FixtureApi::new(type_defs, &[], functions, &[]);
        CompiledOut::from_features(api, &HashSet::new())
    }

    #[test]
    fn a_fixture_that_makes_no_call_is_never_gated() {
        let config: E2eConfig = toml::from_str("[call]\nfunction = \"extract\"").expect("e2e config");
        let out = compiled_out(&[gated("extract")], &[]);
        let fixture = |extra: &str| -> Fixture {
            serde_json::from_str(&format!(r#"{{"id":"one","description":"one"{extra}}}"#)).expect("fixture")
        };
        assert!(out.gate(&fixture(""), "go", &config).is_some());
        for protocol in [
            r#","http":{"handler":{"route":"/","method":"GET"},"request":{"method":"GET","path":"/"},
                "expected_response":{"status_code":200}}"#,
            r#","websocket":{"handler":{"route":"/ws","behavior":"echo"},"session":{}}"#,
            r#","asyncapi":{"spec":{}}"#,
        ] {
            assert_eq!(out.gate(&fixture(protocol), "go", &config), None, "{protocol}");
        }
    }

    #[test]
    fn an_enabled_method_keeps_a_name_a_gated_function_shares() {
        let method = MethodDef {
            name: "extract".to_string(),
            ..MethodDef::default()
        };
        let owner = TypeDef {
            methods: vec![method],
            ..TypeDef::default()
        };
        assert!(compiled_out(&[gated("extract")], &[owner]).is_empty());
        assert!(!compiled_out(&[gated("extract")], &[]).is_empty());
    }
}
