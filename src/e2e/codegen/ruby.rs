//! Ruby e2e test generator using RSpec.
//!
//! Generates `e2e/ruby/Gemfile` and `spec/{category}_spec.rb` files from
//! JSON fixtures, driven entirely by `E2eConfig` and `CallConfig`.

use crate::core::backend::GeneratedFile;
use crate::core::config::{Language, ResolvedCrateConfig};
use crate::e2e::codegen::registry_isolation::{clears_a_registry, ruby_runner};
use crate::e2e::config::E2eConfig;
use crate::e2e::escape::sanitize_filename;
use crate::e2e::field_access::FieldResolver;
use crate::e2e::fixture::{Fixture, FixtureGroup};
use anyhow::Result;
use std::collections::HashMap;
use std::path::PathBuf;

use super::E2eCodegen;

/// Ruby e2e code generator.
pub struct RubyCodegen;

impl E2eCodegen for RubyCodegen {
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
        let _class_names = crate::backends::magnus::gen_bindings::reserve_ruby_class_names(config, type_defs, enums);
        let lang = self.language_name();
        let output_base = PathBuf::from(e2e_config.effective_output()).join(lang);

        let mut files = Vec::new();

        // Resolve call config with overrides.
        let call = &e2e_config.call;
        let overrides = call.overrides.get(lang);
        let module_path = overrides
            .and_then(|o| o.module.as_ref())
            .cloned()
            .unwrap_or_else(|| call.module.clone());
        let class_name = overrides.and_then(|o| o.class.as_ref()).cloned();
        let options_type = overrides.and_then(|o| o.options_type.clone());
        let empty_enum_fields = HashMap::new();
        let enum_fields = overrides.map(|o| &o.enum_fields).unwrap_or(&empty_enum_fields);
        let result_is_simple = call.result_is_simple || overrides.is_some_and(|o| o.result_is_simple);

        // Resolve package config.
        let ruby_pkg = e2e_config.resolve_package("ruby");
        let gem_name = ruby_pkg
            .as_ref()
            .and_then(|p| p.name.as_ref())
            .cloned()
            .unwrap_or_else(|| config.name.replace('-', "_"));
        let gem_path = ruby_pkg
            .as_ref()
            .and_then(|p| p.path.as_ref())
            .cloned()
            .unwrap_or_else(|| "../../packages/ruby".to_string());
        let gem_version = ruby_pkg
            .as_ref()
            .and_then(|p| p.version.as_ref())
            .cloned()
            .or_else(|| config.resolved_version())
            .unwrap_or_else(|| "0.1.0".to_string());

        // Generate Gemfile.
        files.push(GeneratedFile {
            path: output_base.join("Gemfile"),
            content: project::render_gemfile(&gem_name, &gem_path, &gem_version, e2e_config.dep_mode),
            generated_header: false,
        });

        // `.rubocop.yml` is the only spelling rbcop and RuboCop read.
        files.push(GeneratedFile {
            path: output_base.join(".rubocop.yml"),
            content: project::render_rubocop_yaml(),
            generated_header: false,
        });

        // Check if there are HTTP fixtures that need server-pattern harness.
        // When uses_harness is true, a consumer extension owns the server-pattern
        // files (app_harness.rb, spec_helper.rb server variant, and all *_spec.rb files).
        // alef only emits those files for the client/mock-server pattern (uses_harness == false).
        let has_http_fixtures = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
        let uses_harness = has_http_fixtures && !e2e_config.harness.imports.is_empty();

        // Check if any fixture is an HTTP test (needs mock server bootstrap).
        let has_mock_server_fixtures = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| {
            f.needs_mock_server()
                || f.follow_up_fixtures().any(|step| step.needs_mock_server())
                || super::fixture_takes_mock_url(f, e2e_config)
        });

        let every_call = super::follow_up::every_call(groups.iter().flat_map(|g| g.fixtures.iter()));
        let file_input_scan = super::file_inputs::FileInputScan::new(type_defs, enums);
        // Check if any fixture uses file_path or bytes args (needs chdir to test_documents).
        let has_file_fixtures = every_call.iter().any(|f| {
            let cc = e2e_config.resolve_call_for_fixture(
                f.call.as_deref(),
                &f.id,
                &f.resolved_category(),
                &f.tags,
                &f.input,
            );
            file_input_scan.fixture_uses_test_documents(f, cc)
        });

        // For client/mock-server pattern only: emit spec_helper.rb.
        // The server-pattern spec_helper.rb (uses_harness) is emitted by the extension.
        if !uses_harness && (has_file_fixtures || has_mock_server_fixtures) {
            files.push(GeneratedFile {
                path: output_base.join("spec").join("spec_helper.rb"),
                content: project::render_spec_helper(
                    has_file_fixtures,
                    has_mock_server_fixtures,
                    false,
                    &e2e_config.test_documents_relative_from(1),
                    &gem_name,
                    &module_path,
                    &e2e_config.harness.host,
                    e2e_config.harness.port,
                    &e2e_config.env,
                    &e2e_config.alt_host,
                ),
                generated_header: true,
            });
        }

        // Generate spec files per category.
        // When uses_harness is true, spec files are owned by a consumer extension.
        if !uses_harness {
            let spec_base = output_base.join("spec");

            for group in groups {
                let active: Vec<&Fixture> = group
                    .fixtures
                    .iter()
                    .filter(|f| super::should_include_fixture(f, lang, e2e_config))
                    .collect();

                if active.is_empty() {
                    continue;
                }

                // Skip the entire file if no fixture in this category produces output.
                let has_any_output = active.iter().any(|f| {
                    let cc = e2e_config.resolve_call_for_fixture(
                        f.call.as_deref(),
                        &f.id,
                        &f.resolved_category(),
                        &f.tags,
                        &f.input,
                    );
                    let fr = FieldResolver::new(
                        e2e_config.effective_fields(cc),
                        e2e_config.effective_fields_optional(cc),
                        e2e_config.effective_result_fields(cc),
                        e2e_config.effective_fields_array(cc),
                        &std::collections::HashSet::new(),
                    );
                    spec_file::renders_a_real_example(f, &fr, result_is_simple, cc.streaming_enabled())
                });
                if !has_any_output {
                    tracing::warn!(
                        category = %group.category,
                        excluded_count = active.len(),
                        "ruby e2e: no fixture in this category renders an executable example — emitting no spec file \
                         for it; nothing downstream reports an absent category, so this line is the only signal"
                    );
                    continue;
                }

                let category = sanitize_filename(&group.category);
                let (isolated, shared): (Vec<&Fixture>, Vec<&Fixture>) = active
                    .into_iter()
                    .partition(|f| clears_a_registry(f, e2e_config, config, Language::Ruby, "ruby"));
                let render = |fixtures: &[&Fixture]| {
                    spec_file::render_spec_file(
                        &group.category,
                        fixtures,
                        &module_path,
                        class_name.as_deref(),
                        &gem_name,
                        options_type.as_deref(),
                        enum_fields,
                        result_is_simple,
                        e2e_config,
                        has_file_fixtures || has_mock_server_fixtures,
                        false,
                        &config.adapters,
                        config,
                        type_defs,
                        errors,
                        enums,
                        functions,
                    )
                };
                let mut emit = |name: String, content: String| {
                    files.push(GeneratedFile {
                        path: spec_base.join(name),
                        content,
                        generated_header: true,
                    });
                };
                if !shared.is_empty() {
                    emit(format!("{category}_spec.rb"), render(&shared));
                }
                if !isolated.is_empty() {
                    // Not `*_spec.rb`: only the runner below may load it.
                    let isolated_name = format!("{category}_isolated.rb");
                    emit(
                        format!("{category}_isolated_spec.rb"),
                        ruby_runner(&category, &isolated_name),
                    );
                    emit(isolated_name, render(&isolated));
                }
            }
        }

        Ok(files)
    }

    fn renders_client_config(&self) -> bool {
        true
    }

    fn language_name(&self) -> &'static str {
        "ruby"
    }

    fn render_snippet_body(
        &self,
        fixture: &Fixture,
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        type_defs: &[crate::core::ir::TypeDef],
        enums: &[crate::core::ir::EnumDef],
    ) -> Result<String> {
        snippet::render_snippet_body(fixture, e2e_config, config, type_defs, enums)
    }

    forward_snippet_rendering!(snippet::render_in_session);
}

mod args;
mod assertion_mock_capture;
mod assertions;
#[cfg(test)]
mod element_accessor_wildcard_tests;
mod enum_collection_access;
mod enum_variant_access;
mod error_matcher;
mod examples;
mod http;
#[cfg(test)]
mod inert_void_example_tests;
mod project;
mod snippet;
mod spec_file;
mod streaming_assertion;
mod stubs;
mod values;
mod visitor;

pub use stubs::emit_test_backend;

#[cfg(test)]
mod enum_field_classification_tests;
#[cfg(test)]
mod is_true_tests;
#[cfg(test)]
mod mock_capture_gate_tests;
#[cfg(test)]
mod reply_text_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
#[path = "ruby/stream_error_tests.rs"]
mod stream_error_tests;

#[cfg(test)]
mod json_field_value_tests;
