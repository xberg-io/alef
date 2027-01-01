//! Unregister the stub backends a test registers, also when it fails or throws.

use crate::backends::swift::swift_trait_forwarder_name;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::e2e::codegen::{stub_returns, with_follow_up_steps};
use crate::e2e::config::E2eConfig;
use crate::e2e::escape::escape_swift;
use crate::e2e::fixture::Fixture;

/// One `defer` per stub that the test or one of its `follow_up` calls registers. A step is a
/// method of its own, whose `defer` would unregister the stub before the next step.
pub(super) fn deferred(
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    module_name: &str,
) -> Vec<String> {
    let mut lines = Vec::new();
    for step in with_follow_up_steps(fixture) {
        let call = e2e_config.resolve_call_for_fixture(
            step.call.as_deref(),
            &step.id,
            &step.resolved_category(),
            &step.tags,
            &step.input,
        );
        for arg in step
            .resolved_args(call)
            .iter()
            .filter(|arg| arg.arg_type == "test_backend")
        {
            let bridge = config
                .trait_bridges_for(Language::Swift)
                .find(|bridge| Some(&bridge.trait_name) == arg.trait_name.as_ref());
            let Some(unregister_fn) = bridge.and_then(|bridge| bridge.unregister_fn.as_deref()) else {
                continue;
            };
            let unregister = swift_trait_forwarder_name(unregister_fn);
            let name = escape_swift(&stub_returns::backend_name(&step));
            let line = format!("defer {{ try? {module_name}.{unregister}(\"{name}\") }}");
            if !lines.contains(&line) {
                lines.push(line);
            }
        }
    }
    lines
}
