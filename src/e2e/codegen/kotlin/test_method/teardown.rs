//! Unregister the stub backends a test registers, also when an assertion throws.

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::e2e::codegen::{stub_returns, with_follow_up_steps};
use crate::e2e::config::E2eConfig;
use crate::e2e::escape::escape_kotlin;
use crate::e2e::fixture::Fixture;

/// One `unregister` statement per stub that the test or one of its `follow_up` calls registers.
pub(super) fn statements(
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    language: Language,
) -> Vec<String> {
    let mut statements = Vec::new();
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
            let registered = config
                .trait_bridges_for(Language::Kotlin)
                .filter(|bridge| Some(&bridge.trait_name) == arg.trait_name.as_ref())
                .find_map(|bridge| Some((bridge, bridge.unregister_fn.as_deref()?)));
            let Some((bridge, unregister_fn)) = registered else {
                continue;
            };
            let unregister = if language == Language::KotlinAndroid {
                format!(
                    "{}.{}",
                    crate::backends::kotlin_android::naming::bridge_object_name(&bridge.trait_name),
                    crate::backends::kotlin_android::trait_bridge::UNREGISTER_METHOD
                )
            } else {
                format!(
                    "{}.{}.{}",
                    config.java_package(),
                    crate::backends::java::naming::public_class_name(&config.name),
                    crate::codegen::naming::to_java_name(unregister_fn)
                )
            };
            let name = escape_kotlin(&stub_returns::backend_name(&step));
            let statement = format!("{unregister}(\"{name}\")");
            if !statements.contains(&statement) {
                statements.push(statement);
            }
        }
    }
    statements
}

/// Run the body of the test method that `out` holds from `start` inside `try`, then `statements`
/// inside `finally`. Fails when the method has no body to wrap, rather than drop the cleanup.
pub(super) fn guard(out: &mut String, start: usize, statements: &[String]) -> anyhow::Result<()> {
    if statements.is_empty() {
        return Ok(());
    }
    let method = &out[start..];
    let body_start = method
        .find("    fun ")
        .and_then(|at| method[at..].find("{\n").map(|brace| at + brace + 2));
    let (Some(body_start), Some(end)) = (body_start, method.rfind("\n    }\n")) else {
        anyhow::bail!(
            "cannot emit `{}`: the test method has no body to guard",
            statements.join("; ")
        );
    };
    let (body_start, end) = (start + body_start, start + end + 1);
    let mut block = String::from("        try {\n");
    for line in out[body_start..end].lines() {
        if !line.is_empty() {
            block.push_str("    ");
        }
        block.push_str(line);
        block.push('\n');
    }
    block.push_str("        } finally {\n");
    for statement in statements {
        block.push_str(&format!("            {statement}\n"));
    }
    block.push_str("        }\n");
    out.replace_range(body_start..end, &block);
    Ok(())
}
