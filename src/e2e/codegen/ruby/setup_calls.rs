//! A fixture's `setup` calls, made before the main one.

use std::collections::HashMap;

use crate::core::config::ResolvedCrateConfig;
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

use super::args::build_args_and_setup;

/// Append each `setup` call to `lines`, and what undoes its arguments to `teardown`.
#[allow(clippy::too_many_arguments)]
pub(super) fn push(
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    call_receiver: &str,
    module_name: &str,
    enum_fields: &HashMap<String, String>,
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    lines: &mut Vec<String>,
    teardown: &mut Vec<String>,
) {
    for setup_call in &fixture.setup {
        let call = e2e_config.resolve_call_for_fixture(
            Some(&setup_call.call),
            &fixture.id,
            &fixture.resolved_category(),
            &fixture.tags,
            &setup_call.input,
        );
        // ~keep Trait-bridge registry operations carry an empty base `function` and name
        // themselves only per language; reading the base rendered `client.()`.
        let Some(function) = call.effective_function("ruby") else {
            continue;
        };
        let (declarations, arguments, undo) = build_args_and_setup(
            &setup_call.input,
            &call.args,
            call_receiver,
            module_name,
            None,
            enum_fields,
            false,
            fixture,
            None,
            config,
            type_defs,
        );
        lines.extend(declarations);
        lines.push(if arguments.is_empty() {
            format!("{call_receiver}.{function}()")
        } else {
            format!("{call_receiver}.{function}({arguments})")
        });
        teardown.extend(undo);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};

    use crate::e2e::config::{CallConfig, E2eConfig};
    use crate::e2e::field_access::FieldResolver;
    use crate::e2e::fixture::Fixture;

    fn render(assertion: &str) -> String {
        let fixture: Fixture = serde_json::from_str(&format!(
            r#"{{"id":"f","description":"d","setup":[{{"call":"make"}}],"assertions":[{assertion}]}}"#
        ))
        .expect("fixture parses");
        let mut e2e_config = E2eConfig::default();
        let make = CallConfig {
            function: "make".to_string(),
            ..CallConfig::default()
        };
        e2e_config.calls.insert("make".to_string(), make);
        let field_resolver = FieldResolver::new(
            &HashMap::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
            &HashSet::new(),
        );
        super::super::examples::render_example(
            &fixture,
            "process",
            "SampleCrate",
            "SampleCrate",
            "result",
            &[],
            &field_resolver,
            None,
            &HashMap::new(),
            &HashSet::new(),
            false,
            false,
            &e2e_config,
            None,
            &[],
            None,
            &crate::core::config::ResolvedCrateConfig::default(),
            &[],
            &[],
        )
    }

    #[test]
    fn a_non_streaming_example_makes_its_setup_calls_first() {
        let out = render("");
        let setup = out.find("SampleCrate.make()").expect("the setup call is rendered");
        assert!(setup < out.find("SampleCrate.process()").expect("main call"), "{out}");

        let out = render(r#"{"type":"error"}"#);
        let setup = out.find("SampleCrate.make()").expect("the setup call is rendered");
        assert!(setup < out.find("expect {").expect("error expectation"), "{out}");
    }
}
