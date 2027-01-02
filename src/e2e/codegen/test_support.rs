#[path = "typed_variant_list_native_support.rs"]
pub(crate) mod typed_variant_list_native_support;
#[path = "typed_variant_list_test_support.rs"]
pub(crate) mod typed_variant_list_test_support;

#[cfg(test)]
mod preserved_url_tests {
    use super::super::{preserved_url_list, preserved_url_literal};

    #[test]
    fn scalar_url_is_preserved_only_when_requested() {
        let value = serde_json::json!("http://127.0.0.1/private");
        assert_eq!(preserved_url_literal(true, &value), Some("http://127.0.0.1/private"));
        assert_eq!(preserved_url_literal(false, &value), None);
    }

    #[test]
    fn url_list_is_preserved_atomically() {
        let value = serde_json::json!(["http://host-a.test/", "file:///tmp/example"]);
        assert_eq!(
            preserved_url_list(true, &value),
            Some(vec!["http://host-a.test/", "file:///tmp/example"])
        );
        assert_eq!(
            preserved_url_list(true, &serde_json::json!(["https://host.test", 7])),
            None
        );
    }
}

#[cfg(test)]
mod unimplemented_test_backend_tests {
    use super::super::emit_test_backend;
    use crate::core::config::TraitBridgeConfig;
    use crate::e2e::fixture::Fixture;

    fn registered_bridge() -> TraitBridgeConfig {
        TraitBridgeConfig {
            trait_name: "SampleBackend".into(),
            ..TraitBridgeConfig::default()
        }
    }

    fn sample_fixture() -> Fixture {
        Fixture {
            id: "register_sample_backend".into(),
            ..Fixture::default()
        }
    }

    /// Every language with no real `test_backend` stub generator (including a
    /// language string the dispatch `match` doesn't even recognize) must panic
    /// through the public dispatcher rather than hand back a placeholder
    /// `TestBackendEmission`. There is no sentinel value left to construct — the
    /// `unimplemented()` constructor and `UNIMPLEMENTED_MARKER` were removed —
    /// so this is the structural proof that a caller can never receive a
    /// stand-in emission for these targets, whether or not the trait is
    /// registered: a language with no real generator fails the same way
    /// regardless of `trait_bridges` config.
    #[test]
    fn languages_without_a_real_emitter_panic_through_the_dispatcher() {
        for language in ["gleam", "brew", "php_ext", "homebrew", "not-a-real-language"] {
            let bridge = registered_bridge();
            let fixture = sample_fixture();
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                emit_test_backend(language, &bridge, &[], &fixture, &[], "")
            }));
            assert!(
                result.is_err(),
                "expected `{language}` to panic instead of returning a TestBackendEmission, but it returned a value"
            );
        }
    }
}

/// Run one backend over `alef.toml` text and fixture JSON, returning every generated file
/// concatenated, so a test asserts on the code a consumer would compile.
#[cfg(test)]
pub(crate) fn generate_from_toml(
    codegen: &dyn super::E2eCodegen,
    config: &str,
    fixtures: &[serde_json::Value],
    type_defs: &[crate::core::ir::TypeDef],
    functions: &[crate::core::ir::FunctionDef],
) -> String {
    generate_files_from_toml(codegen, config, fixtures, type_defs, functions)
        .iter()
        // Build manifests add nothing to assert on and bury a failure message.
        .filter(|file| {
            !file
                .path
                .extension()
                .is_some_and(|extension| ["xml", "kts", "csproj", "properties"].iter().any(|it| extension == *it))
        })
        .map(|file| format!("// ==== {} ====\n{}\n", file.path.display(), file.content))
        .collect()
}

/// Run one backend over `alef.toml` text and fixture JSON.
#[cfg(test)]
pub(crate) fn generate_files_from_toml(
    codegen: &dyn super::E2eCodegen,
    config: &str,
    fixtures: &[serde_json::Value],
    type_defs: &[crate::core::ir::TypeDef],
    functions: &[crate::core::ir::FunctionDef],
) -> Vec<crate::core::backend::GeneratedFile> {
    generate_files_with_enums(codegen, config, fixtures, type_defs, functions, &[])
}

/// [`generate_files_from_toml`] for an API that also declares enums.
pub(crate) fn generate_files_with_enums(
    codegen: &dyn super::E2eCodegen,
    config: &str,
    fixtures: &[serde_json::Value],
    type_defs: &[crate::core::ir::TypeDef],
    functions: &[crate::core::ir::FunctionDef],
    enums: &[crate::core::ir::EnumDef],
) -> Vec<crate::core::backend::GeneratedFile> {
    let parsed: crate::core::config::NewAlefConfig = toml::from_str(config).expect("config parses");
    let e2e = parsed.crates[0].e2e.clone().expect("e2e config");
    let resolved = parsed.resolve().expect("config resolves").remove(0);
    let group = crate::e2e::fixture::FixtureGroup {
        category: "sample".to_string(),
        fixtures: fixtures
            .iter()
            .map(|fixture| serde_json::from_value(fixture.clone()).expect("fixture parses"))
            .collect(),
    };
    codegen
        .generate(&[group], &e2e, &resolved, type_defs, enums, functions, &[])
        .expect("e2e codegen succeeds")
}
