//! Default for a call that sets no `module`.
//!
//! Without one, a generator that imports the binding by `module` writes `from  import ..` or
//! `.greet(..)`. The default is the name the binding is published under in that language, so it is
//! set per language. Languages with their own fallback (C#, Go, Java, PHP, Rust) are left to it.

use crate::core::config::ResolvedCrateConfig;
use crate::core::config::e2e::{CallConfig, E2eConfig};
use std::borrow::Cow;

fn binding_modules(config: &ResolvedCrateConfig) -> [(&'static str, String); 7] {
    let crate_ident = config.name.replace('-', "_");
    [
        ("elixir", config.elixir_app_name()),
        ("gleam", crate_ident),
        ("node", config.node_package_name()),
        ("python", python_import_name(config)),
        ("r", config.r_package_name()),
        ("ruby", config.ruby_gem_name()),
        ("wasm", config.wasm_package_name()),
    ]
}

/// The import name of the public Python package.
pub(crate) fn python_import_name(config: &ResolvedCrateConfig) -> String {
    crate::scaffold::naming::python_pip_name(config).replace('-', "_")
}

/// `e2e_config` with a per-language module on every call that declares none.
pub(crate) fn with_default_call_modules<'a>(
    e2e_config: &'a E2eConfig,
    config: &ResolvedCrateConfig,
) -> Cow<'a, E2eConfig> {
    let needs_default = |call: &CallConfig| call.module.is_empty();
    if !needs_default(&e2e_config.call) && !e2e_config.calls.values().any(needs_default) {
        return Cow::Borrowed(e2e_config);
    }
    let modules = binding_modules(config);
    let mut resolved = e2e_config.clone();
    for call in std::iter::once(&mut resolved.call).chain(resolved.calls.values_mut()) {
        if !needs_default(call) {
            continue;
        }
        for (language, default) in &modules {
            // A call with no `function` is skipped for a language it has no override for, so an
            // override added here would un-skip it.
            if call.effective_function(language).is_none() && !call.overrides.contains_key(*language) {
                continue;
            }
            // These generators read the base call's whole override for a named call that has
            // none, which a new entry here would hide.
            let reads_base_entry = matches!(*language, "elixir" | "python");
            if reads_base_entry
                && !call.overrides.contains_key(*language)
                && e2e_config.call.overrides.contains_key(*language)
            {
                continue;
            }
            // A named call without a module of its own takes the base call's.
            let inherited = e2e_config
                .call
                .overrides
                .get(*language)
                .and_then(|base| base.module.clone())
                .or_else(|| Some(e2e_config.call.module.clone()).filter(|module| !module.is_empty()));
            let entry = call.overrides.entry((*language).to_string()).or_default();
            entry
                .module
                .get_or_insert_with(|| inherited.unwrap_or_else(|| default.clone()));
        }
    }
    Cow::Owned(resolved)
}

#[cfg(test)]
mod tests {
    use super::with_default_call_modules;
    use crate::core::config::new_config::NewAlefConfig;

    #[test]
    fn a_project_without_a_call_module_imports_the_published_package_names() {
        let fixtures = tempfile::tempdir().expect("fixtures directory");
        std::fs::write(
            fixtures.path().join("greet.json"),
            r#"{"id": "greet_name", "description": "greets", "input": {"name": "ada"},
                "assertions": [{"type": "equals", "field": "result", "value": "hello ada"}]}"#,
        )
        .expect("write fixture");
        let toml = format!(
            r#"
[workspace]
languages = ["python", "ruby", "go"]

[[crates]]
name = "cov-lib"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = '{}'
languages = ["python", "ruby", "go"]

[crates.e2e.call]
function = "greet"
result_var = "result"
result_is_simple = true
args = [{{ name = "name", field = "input.name", type = "string" }}]
"#,
            fixtures.path().display()
        );
        let config: NewAlefConfig = toml::from_str(&toml).expect("alef.toml parses");
        let config = config.resolve().expect("alef.toml resolves").remove(0);
        let e2e = config.e2e.as_ref().expect("e2e section");

        let (files, error) =
            crate::e2e::generate_e2e(&config, e2e, None, &[], &[], &[], &[]).expect("e2e generation succeeds");

        assert!(error.is_none(), "{error:?}");
        let content = |suffix: &str| {
            &files
                .iter()
                .find(|file| file.path.ends_with(suffix))
                .unwrap_or_else(|| {
                    panic!(
                        "{suffix} is generated: {:?}",
                        files.iter().map(|f| &f.path).collect::<Vec<_>>()
                    )
                })
                .content
        };
        let python_test = content("python/tests/test_default.py");
        assert!(python_test.contains("from cov_lib import greet"), "{python_test}");
        let pyproject = content("python/pyproject.toml");
        assert!(pyproject.contains("name = \"cov-lib-e2e\""), "{pyproject}");
        assert!(pyproject.contains("sources.cov-lib = "), "{pyproject}");
        toml::from_str::<toml::Table>(pyproject).expect("pyproject.toml is valid TOML");
        let ruby_spec = content("ruby/spec/default_spec.rb");
        assert!(ruby_spec.contains("require 'cov_lib'"), "{ruby_spec}");
        assert!(ruby_spec.contains("CovLib.greet('ada')"), "{ruby_spec}");
    }

    #[test]
    fn a_named_call_keeps_inheriting_the_base_override() {
        use crate::core::config::e2e::{CallConfig, CallOverride, E2eConfig};
        let factory = CallOverride {
            client_factory: Some("create_client".to_string()),
            ..Default::default()
        };
        let chat = CallConfig {
            function: "chat".to_string(),
            ..Default::default()
        };
        let e2e = E2eConfig {
            call: CallConfig {
                function: "greet".to_string(),
                overrides: [("python".to_string(), factory.clone()), ("elixir".to_string(), factory)].into(),
                ..Default::default()
            },
            calls: [("chat".to_string(), chat)].into(),
            ..Default::default()
        };

        let resolved = with_default_call_modules(&e2e, &crate::core::config::ResolvedCrateConfig::default());

        let chat = &resolved.calls["chat"];
        assert!(!chat.overrides.contains_key("python"));
        assert!(!chat.overrides.contains_key("elixir"));
        assert!(chat.overrides.contains_key("ruby"));
        assert_eq!(
            resolved.call.overrides["python"].client_factory.as_deref(),
            Some("create_client")
        );
    }

    #[test]
    fn a_configured_module_is_left_alone() {
        let e2e = crate::core::config::e2e::E2eConfig {
            call: crate::core::config::e2e::CallConfig {
                module: "mine".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };

        let resolved = with_default_call_modules(&e2e, &crate::core::config::ResolvedCrateConfig::default());

        assert!(matches!(resolved, std::borrow::Cow::Borrowed(_)));
    }
}
