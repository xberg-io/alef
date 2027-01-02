//! Swift e2e test generator using XCTest.
//!
//! Generates a standalone Swift package at `e2e/swift_e2e/` that depends on the
//! binding at `packages/swift/` via `.package(path:)`.
//!
//! IMPORTANT: SwiftPM 6.0 derives the identity of path-based dependencies from
//! the path's *basename* and ignores any explicit `name:` override. If the
//! consumer (`e2e/swift/`) and the dep (`packages/swift/`) share the same path
//! basename `swift`, SwiftPM treats them as the same package and fails
//! resolution with: `product '<X>' required by package 'swift' target '...' not
//! found in package 'swift'`. The e2e package is therefore emitted under
//! `swift_e2e/` to guarantee a distinct identity from any sibling
//! `packages/swift/` dep.

use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::e2e::codegen::registry_isolation;
use crate::e2e::config::E2eConfig;
use crate::e2e::escape::sanitize_filename;
use crate::e2e::fixture::{Fixture, FixtureGroup};
use anyhow::Result;
use heck::ToUpperCamelCase;
use std::collections::HashMap;
use std::path::PathBuf;

use super::E2eCodegen;

// Empty `result_field_accessor` map shared across calls that don't configure
// one. Using a `OnceLock` lets `render_test_method` hand out a stable
// reference without rebuilding the empty `HashMap` for every fixture.
static EMPTY_FIELD_ACCESSOR_MAP: std::sync::OnceLock<HashMap<String, String>> = std::sync::OnceLock::new();

fn empty_field_accessor_map() -> &'static HashMap<String, String> {
    EMPTY_FIELD_ACCESSOR_MAP.get_or_init(HashMap::new)
}

/// Swift e2e code generator.
pub struct SwiftE2eCodegen;

impl SwiftE2eCodegen {
    #[allow(clippy::too_many_arguments)]
    fn generate_files(
        &self,
        groups: &[FixtureGroup],
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
        functions: &[crate::core::ir::FunctionDef],
        errors: &[crate::core::ir::ErrorDef],
        excluded_type_names: &[String],
    ) -> Result<Vec<GeneratedFile>> {
        let normalized_types = text_projection::normalized_fields(type_defs);
        let type_defs = normalized_types.as_slice();
        let lang = self.language_name();
        // Emit under `<output>/swift_e2e/` so the consumer's SwiftPM identity
        // (derived from path basename) does not collide with the dep at
        // `packages/swift/` (also basename `swift`). SwiftPM 6.0 deprecated the
        // `name:` parameter on `.package(path:)` and uses the path basename as
        // the package's identity unconditionally, so disambiguation must happen
        // at the filesystem level. Consumers of the alef-emitted e2e must
        // `cd e2e/swift_e2e/` to run `swift test`.
        let output_base = PathBuf::from(e2e_config.effective_output()).join("swift_e2e");

        let mut files = Vec::new();

        // Check if any fixture is an HTTP test (needs app harness and HTTP framework).
        let has_http_fixtures = groups.iter().any(|g| g.fixtures.iter().any(|f| f.is_http_test()));

        // Resolve call config with overrides.
        let call = &e2e_config.call;
        let overrides = call.overrides.get(lang);
        let function_name = overrides
            .and_then(|o| o.function.as_ref())
            .cloned()
            .unwrap_or_else(|| call.function.clone());
        let result_var = call.effective_result_var();
        let result_is_simple = overrides.is_some_and(|o| o.result_is_simple);

        // Resolve package config.
        let swift_pkg = e2e_config.resolve_package("swift");
        let pkg_name = swift_pkg
            .as_ref()
            .and_then(|p| p.name.as_ref())
            .cloned()
            .unwrap_or_else(|| config.name.to_upper_camel_case());
        let pkg_path = swift_pkg
            .as_ref()
            .and_then(|p| p.path.as_ref())
            .cloned()
            .unwrap_or_else(|| "../../packages/swift".to_string());
        let pkg_version = swift_pkg
            .as_ref()
            .and_then(|p| p.version.as_ref())
            .cloned()
            .or_else(|| config.resolved_version())
            .unwrap_or_else(|| "0.1.0".to_string());

        // The Swift module name: UpperCamelCase of the package name.
        // Swift convention requires module names to be PascalCase (capitalized).
        // Ensure capitalization even if pkg_name was provided explicitly as lowercase.
        let module_name_str = pkg_name.to_upper_camel_case();
        let module_name = module_name_str.as_str();

        // Resolve the registry URL: derive from the configured repository when
        // available (with a `.git` suffix per SwiftPM convention). Falls back
        // to a vendor-neutral placeholder when no repo is configured.
        let registry_url = config
            .try_github_repo()
            .map(|repo| {
                let base = repo.trim_end_matches('/').trim_end_matches(".git");
                format!("{base}.git")
            })
            .unwrap_or_else(|_| format!("https://example.invalid/{module_name}.git"));

        // Generate Package.swift for the standalone e2e consumer at
        // `<output>/swift_e2e/`. `swift test` is run from that directory.
        // Thread harness_extras when in Local mode to inject extra dependencies into
        // the e2e test harness's Package.swift. Registry mode omits harness_extras since
        // the published package under test_apps/ only imports the under-test package
        // and never needs harness-specific dev deps.
        let package_swift_extras = match e2e_config.dep_mode {
            crate::e2e::config::DependencyMode::Local => e2e_config.harness_extras.get(self.language_name()),
            crate::e2e::config::DependencyMode::Registry => None,
        };
        files.push(GeneratedFile {
            path: output_base.join("Package.swift"),
            content: project::render_package_swift(
                &crate::scaffold::naming::swift_min_macos(config),
                &crate::scaffold::naming::swift_min_ios(config),
                module_name,
                &registry_url,
                &pkg_path,
                &pkg_version,
                e2e_config.dep_mode,
                has_http_fixtures,
                package_swift_extras,
            ),
            // `true`, unlike the root/package scaffold's `Package.swift` (which is a
            // hand-grown, create-once seed): this manifest is fully re-rendered from
            // config on every run, and `version_swift::sync_swift_package_versions`
            // keeps its dependency pin current between full regenerations. Both need
            // the write guard to recognise this file as alef-owned so it is neither
            // frozen (no marker => refused forever) nor silently overwritten with an
            // unmarked file that re-freezes itself on the next run -- see
            // `write::ensure_generated_header`'s `swift-tools-version` case for how the
            // header is kept off the mandatory first line.
            generated_header: true,
        });

        // For registry mode, SwiftPM fetches the package directly from GitHub.
        // No pre-test artifact download script is needed.

        // The server-pattern harness executable (`Sources/Harness/main.swift`,
        // the SUT-as-server) is delegated to a consumer extension via
        // `Extension::emit_e2e`; alef no longer emits it. The shared test-file
        // spawn wiring stays generic in alef.

        // Tests are placed alongside Package.swift under `<output>/swift_e2e/Tests/...`.
        let tests_base = output_base.clone();

        // Build the Swift first-class/opaque classification map for per-segment
        // dispatch in `render_swift_with_first_class_map`. The map runs the binding's own
        // `FirstClassClassifier`, with the same exclusion set, so the renderer and the emitted
        // binding cannot disagree about which types are structs and which are aliases.
        let swift_exclude_types = values::backend_exclude_types(config, type_defs, enums, excluded_type_names);
        let swift_first_class_map = values::build_swift_first_class_map_with_exclusions(
            type_defs,
            enums,
            &swift_exclude_types,
            e2e_config,
            call,
        );

        let swift_first_class_map_ref = swift_first_class_map;
        let swift_first_class_map_ref =
            text_projection::apply(swift_first_class_map_ref, type_defs, &config.untagged_union_text_types);

        // Resolve client_factory override for swift (enables client-instance dispatch).
        let client_factory: Option<&str> = overrides.and_then(|o| o.client_factory.as_deref());

        // Emit a shared TestHelpers.swift that gives `RustString` a
        // `CustomStringConvertible` conformance. swift-bridge generates the
        // `RustString` opaque class but does NOT make it print readably — so
        // any error thrown from a bridge function (the `throw RustString(...)`
        // branches) surfaces in XCTest's failure output as the bare type name
        // `"RustBridge.RustString"`, with the actual Rust error message
        // hidden inside the unprinted instance. The retroactive extension
        // here pulls `.toString()` into `.description` so failures print
        // something diagnostic. Single file per test target; idempotent
        // across regens.
        files.push(GeneratedFile {
            path: tests_base
                .join("Tests")
                .join(format!("{module_name}E2ETests"))
                .join("TestHelpers.swift"),
            content: project::render_test_helpers_swift(),
            generated_header: true,
        });

        // One test file per fixture group.
        let mut clears_registry = false;
        for group in groups {
            let active: Vec<&Fixture> = group
                .fixtures
                .iter()
                .filter(|f| super::should_include_fixture(f, lang, e2e_config))
                .collect();

            if active.is_empty() {
                continue;
            }
            clears_registry |= active.iter().any(|fixture| {
                registry_isolation::clears_a_registry(fixture, e2e_config, config, Language::Swift, "swift")
            });

            let class_name = format!("{}Tests", sanitize_filename(&group.category).to_upper_camel_case());
            let filename = format!("{class_name}.swift");
            let content = test_file::render_test_file(
                &group.category,
                &active,
                e2e_config,
                module_name,
                &class_name,
                &function_name,
                result_var,
                &e2e_config.call.args,
                result_is_simple,
                client_factory,
                &swift_first_class_map_ref,
                config,
                type_defs,
                has_http_fixtures,
                enums,
                functions,
                errors,
            );
            files.push(GeneratedFile {
                path: tests_base
                    .join("Tests")
                    .join(format!("{module_name}E2ETests"))
                    .join(filename),
                content,
                generated_header: true,
            });
        }

        if clears_registry {
            files.push(GeneratedFile {
                path: tests_base
                    .join("Tests")
                    .join(format!("{module_name}E2ETests"))
                    .join("IsolatedTest.swift"),
                content: registry_isolation::swift_isolation_helper(),
                generated_header: true,
            });
        }

        Ok(files)
    }
}

impl E2eCodegen for SwiftE2eCodegen {
    fn generate(
        &self,
        groups: &[FixtureGroup],
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
        functions: &[crate::core::ir::FunctionDef],
        errors: &[crate::core::ir::ErrorDef],
    ) -> Result<Vec<GeneratedFile>> {
        self.generate_files(groups, e2e_config, config, type_defs, enums, functions, errors, &[])
    }

    fn generate_with_excluded_types(
        &self,
        groups: &[FixtureGroup],
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
        functions: &[crate::core::ir::FunctionDef],
        errors: &[crate::core::ir::ErrorDef],
        excluded_type_names: &[String],
    ) -> Result<Vec<GeneratedFile>> {
        self.generate_files(
            groups,
            e2e_config,
            config,
            type_defs,
            enums,
            functions,
            errors,
            excluded_type_names,
        )
    }

    fn render_snippet_body(
        &self,
        fixture: &Fixture,
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
    ) -> Result<String> {
        snippet::render(fixture, e2e_config, config, type_defs, enums)
    }

    forward_snippet_rendering!(snippet::render_in_session);

    fn renders_client_config(&self) -> bool {
        true
    }

    fn language_name(&self) -> &'static str {
        "swift"
    }
}

mod accessor_walk;
mod accessors;
mod args;
mod assertion_mock_capture;
mod assertions;
mod http;
mod json_bridged_navigation;
mod leaf_shape;
mod not_error_assertion;
mod project;
mod snippet;
mod stand_in;
mod structured_text;
mod stub_authored;
mod stubs;
mod test_file;
mod test_method;
mod text_projection;
mod values;
mod wildcard_assertion;

pub use stubs::emit_test_backend;

#[cfg(test)]
mod assertion_wildcard_element_tests;
#[cfg(test)]
mod cascading_self_reference_promotion_tests;
#[cfg(test)]
mod collection_field_classification_tests;
#[cfg(test)]
mod enum_field_classification_tests;
#[cfg(test)]
mod first_class_classifier_parity_tests;
#[cfg(test)]
mod first_class_render_gate_tests;
#[cfg(test)]
mod is_empty_optional_array_tests;
#[cfg(test)]
mod is_true_tests;
#[cfg(test)]
mod json_bridged_snippet_tests;
#[cfg(test)]
mod json_bridged_traversal_tests;
#[cfg(test)]
mod json_value_field_tests;
#[cfg(test)]
mod materialise_vec_optional_tests;
#[cfg(test)]
mod mixed_first_class_and_opaque_root_tests;
#[cfg(test)]
mod mock_capture_gate_tests;
#[cfg(test)]
mod non_void_not_error_only_tests;
#[cfg(test)]
mod omitted_field_navigation_tests;
#[cfg(test)]
mod optional_display_tests;
#[cfg(test)]
mod optional_parent_collection_tests;
#[cfg(test)]
mod promoted_result_type_root_tests;
#[cfg(test)]
mod reply_parts_accessor_tests;
#[cfg(test)]
mod runtime_compile_contract_tests;
#[cfg(test)]
mod self_referential_first_class_tests;
#[cfg(test)]
mod stream_usage_tests;
#[cfg(test)]
mod string_element_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod untagged_list_parts_tests;
#[cfg(test)]
mod void_not_error_call_tests;
