use heck::ToUpperCamelCase;

use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::FixtureGroup;

/// The class a Kotlin (JVM) test instantiates for `fixture`'s backend.
pub(super) fn class_name(fixture: &crate::e2e::fixture::Fixture) -> String {
    format!("TestStub{}", fixture.id.to_upper_camel_case())
}

/// Emit a Kotlin (JVM) test backend: an instance of the Java class [`java_stub_files`] declares.
pub fn emit_test_backend(
    _trait_bridge: &crate::core::config::TraitBridgeConfig,
    _methods: &[&crate::core::ir::MethodDef],
    fixture: &crate::e2e::fixture::Fixture,
) -> crate::e2e::codegen::TestBackendEmission {
    crate::e2e::codegen::TestBackendEmission {
        setup_block: String::new(),
        arg_expr: format!("{}()", class_name(fixture)),
        type_imports: Vec::new(),
        teardown_block: String::new(),
    }
}

/// One Java source per backend the tests of `groups` register. The Kotlin package wraps the Java
/// binding, so the stub implements its `I<Trait>` through the Java emitter.
pub(super) fn java_stub_files(
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    enums: &[crate::core::ir::EnumDef],
) -> Vec<GeneratedFile> {
    if !crate::backends::kotlin::wraps_java_binding(config) {
        return Vec::new();
    }
    let package = format!("{}.e2e", config.kotlin_package());
    let mut directory = std::path::PathBuf::from(e2e_config.effective_output()).join("kotlin/src/test/java");
    directory.extend(package.split('.'));
    let facade = format!(
        "{}.{}",
        config.java_package(),
        crate::backends::java::naming::public_class_name(&config.name)
    );
    let mut files = std::collections::BTreeMap::new();
    let fixtures = groups
        .iter()
        .flat_map(|group| &group.fixtures)
        .filter(|fixture| crate::e2e::codegen::should_include_fixture(fixture, "kotlin", e2e_config));
    for step in fixtures.flat_map(crate::e2e::codegen::with_follow_up_steps) {
        let call = e2e_config.resolve_call_for_fixture(
            step.call.as_deref(),
            &step.id,
            &step.resolved_category(),
            &step.tags,
            &step.input,
        );
        for arg in step.resolved_args(call) {
            if arg.arg_type != "test_backend" {
                continue;
            }
            let Some(bridge) = config
                .trait_bridges_for(Language::Kotlin)
                .find(|bridge| Some(&bridge.trait_name) == arg.trait_name.as_ref())
            else {
                continue;
            };
            let class = class_name(&step);
            let stub = crate::e2e::codegen::java::bridge_stub(bridge, config, type_defs, enums, &step, &facade);
            files.insert(class, format!("package {package};\n\n{}", stub.setup_block));
        }
    }
    files
        .into_iter()
        .map(|(class, content)| GeneratedFile {
            path: directory.join(format!("{class}.java")),
            content,
            generated_header: true,
        })
        .collect()
}
