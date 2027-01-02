use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::hash::{self, CommentStyle};
use crate::e2e::codegen::registry_isolation::{clears_a_registry, isolate_elixir_test};
use crate::e2e::config::E2eConfig;
use crate::e2e::field_access::FieldResolver;
use crate::e2e::fixture::Fixture;
use std::collections::HashMap;
use std::fmt::Write as FmtWrite;

use super::stubs::{emit_typed_test_backend, name_step_stubs};
use super::values::elixir_module_name;
use super::{http, test_case};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_test_file(
    category: &str,
    fixtures: &[&Fixture],
    e2e_config: &E2eConfig,
    module_path: &str,
    function_name: &str,
    result_var: &str,
    args: &[crate::e2e::config::ArgMapping],
    options_type: Option<&str>,
    options_default_fn: Option<&str>,
    enum_fields: &HashMap<String, String>,
    handle_struct_type: Option<&str>,
    handle_atom_list_fields: &std::collections::HashSet<String>,
    adapters: &[crate::core::config::extras::AdapterConfig],
    enums: &[crate::core::ir::EnumDef],
    config: &ResolvedCrateConfig,
    type_defs: &[crate::core::ir::TypeDef],
    errors: &[crate::core::ir::ErrorDef],
    functions: &[crate::core::ir::FunctionDef],
) -> String {
    let mut out = String::new();
    out.push_str(&hash::e2e_header(CommentStyle::Hash));
    let _ = writeln!(out, "# E2e tests for category: {category}");

    // What the file declares must also cover the calls each fixture makes after its main one.
    let follow_ups: Vec<Fixture> = fixtures.iter().flat_map(|f| f.follow_up_fixtures()).collect();
    let calls: Vec<&Fixture> = fixtures.iter().copied().chain(&follow_ups).collect();
    // The position of each call in its fixture, in the order of `calls`: 0 is the main call.
    let steps: Vec<usize> = std::iter::repeat_n(0, fixtures.len())
        .chain(fixtures.iter().flat_map(|f| 1..=f.follow_up.len()))
        .collect();

    // First pass: collect all trait-bridge module definitions from fixtures.
    // These must be emitted at the file level (before the test module defmodule),
    // not nested inside it, so modules can be defined at the correct scope.
    let mut trait_bridge_module_defs = Vec::new();
    let mut seen_module_defs = std::collections::HashSet::new();
    for (fixture, &step) in calls.iter().zip(&steps) {
        let call_config = e2e_config.resolve_call_for_fixture(
            fixture.call.as_deref(),
            &fixture.id,
            &fixture.resolved_category(),
            &fixture.tags,
            &fixture.input,
        );
        let resolved_args = fixture.resolved_args(call_config);
        for arg in resolved_args.iter() {
            if arg.arg_type == "test_backend"
                && let Some(trait_name) = &arg.trait_name
                && let Some(trait_bridge) = config
                    .trait_bridges_for(crate::core::config::Language::Elixir)
                    .find(|tb| tb.trait_name == *trait_name)
            {
                let mut methods: Vec<&crate::core::ir::MethodDef> = type_defs
                    .iter()
                    .find(|t| t.name == *trait_name)
                    .map(|t| t.methods.iter().collect())
                    .unwrap_or_default();
                if let Some(super_trait) = &trait_bridge.super_trait
                    && let Some(super_type) = type_defs.iter().find(|t| &t.name == super_trait)
                {
                    for method in &super_type.methods {
                        if !methods.iter().any(|m| m.name == method.name) {
                            methods.push(method);
                        }
                    }
                }
                let elixir_nif_module = format!("{module_path}.Native");
                // This pass only harvests module-level defs (module_defs_str below) for
                // file-level emission; teardown_block is consumed separately in
                // args.rs/test_case.rs where the per-test setup is rendered, so the
                // facade_module argument here is inert (pass "" to skip building it twice).
                let emission = emit_typed_test_backend(
                    trait_bridge,
                    &methods,
                    fixture,
                    (&elixir_nif_module, ""),
                    type_defs,
                    enums,
                );

                // Extract module defs from the combined setup_block
                if let Some(pos) = emission.setup_block.find("__TRAIT_BRIDGE_MODULE_DEFS_END__") {
                    let marker_start = emission.setup_block[..pos].rfind('\n').unwrap_or(0);
                    let mut module_defs_str = emission.setup_block[..marker_start].trim_end().to_string();
                    if step > 0 {
                        module_defs_str = name_step_stubs(&module_defs_str, fixture, step);
                    }
                    if seen_module_defs.insert(module_defs_str.clone()) {
                        for line in module_defs_str.lines() {
                            if !line.is_empty() {
                                trait_bridge_module_defs.push(line.to_string());
                            }
                        }
                    }
                }
            }
        }
    }

    // Emit trait-bridge module definitions at file level (before test module defmodule).
    // Strip leading whitespace since emit_test_backend includes indentation.
    for module_def_line in &trait_bridge_module_defs {
        let _ = writeln!(out, "{}", module_def_line.trim_start());
    }

    let _ = writeln!(out, "defmodule E2e.{}Test do", elixir_module_name(category));

    // Add client helper when there are HTTP fixtures in this group.
    let has_http = fixtures.iter().any(|f| f.is_http_test());

    // Use async: false for NIF tests — concurrent Tokio runtimes created by DirtyCpu NIFs
    // on ARM64 macOS cause SIGBUS when tests run in parallel. HTTP-only tests can stay async.
    let async_flag = if has_http { "true" } else { "false" };
    let _ = writeln!(out, "  use ExUnit.Case, async: {async_flag}");

    if has_http {
        let _ = writeln!(out);
        let _ = writeln!(out, "  defp mock_server_url do");
        let _ = writeln!(out, "    System.fetch_env!(\"MOCK_SERVER_URL\")");
        let _ = writeln!(out, "  end");
    }

    // Emit a shared helper for array field contains assertions — extracts string
    // representations from each item's attributes so String.contains? works on struct lists.
    let has_array_contains = calls.iter().any(|fixture| {
        let cc = e2e_config.resolve_call_for_fixture(
            fixture.call.as_deref(),
            &fixture.id,
            &fixture.resolved_category(),
            &fixture.tags,
            &fixture.input,
        );
        let fr = FieldResolver::new(
            e2e_config.effective_fields(cc),
            e2e_config.effective_fields_optional(cc),
            e2e_config.effective_result_fields(cc),
            e2e_config.effective_fields_array(cc),
            &std::collections::HashSet::new(),
        );
        fixture.assertions.iter().any(|a| {
            matches!(a.assertion_type.as_str(), "contains" | "contains_all" | "not_contains")
                && a.field
                    .as_deref()
                    .is_some_and(|f| !f.is_empty() && fr.is_array(fr.resolve(f)))
        })
    });
    if has_array_contains {
        let _ = writeln!(out);
        let _ = writeln!(out, "  defp alef_e2e_item_texts(item) when is_binary(item), do: [item]");
        let _ = writeln!(out, "  defp alef_e2e_item_texts(item) do");
        let _ = writeln!(out, "    [:kind, :name, :signature, :path, :alias, :text, :source]");
        let _ = writeln!(out, "    |> Enum.filter(&Map.has_key?(item, &1))");
        let _ = writeln!(out, "    |> Enum.flat_map(fn attr ->");
        let _ = writeln!(out, "      case Map.get(item, attr) do");
        let _ = writeln!(out, "        nil -> []");
        let _ = writeln!(
            out,
            "        atom when is_atom(atom) -> [atom |> to_string() |> String.capitalize()]"
        );
        let _ = writeln!(out, "        str -> [inspect(str)]");
        let _ = writeln!(out, "      end");
        let _ = writeln!(out, "    end)");
        let _ = writeln!(out, "  end");
    }

    // Emit a helper to convert FormatMetadata struct to a string representation
    // (pattern-match on the image field and extract the format string).
    let has_format_metadata = calls.iter().any(|fixture| {
        fixture.assertions.iter().any(|a| {
            a.field
                .as_deref()
                .is_some_and(|f| f.contains("format") && f.contains("metadata"))
        })
    });
    if has_format_metadata {
        let _ = writeln!(out);
        let _ = writeln!(
            out,
            "  defp alef_e2e_format_to_string(value) when is_binary(value), do: value"
        );
        let _ = writeln!(out, "  defp alef_e2e_format_to_string(metadata) do");
        let _ = writeln!(out, "    case metadata.image do");
        let _ = writeln!(out, "      %{{format: fmt}} when is_binary(fmt) -> fmt");
        let _ = writeln!(out, "      _ ->");
        let _ = writeln!(out, "        case metadata.pdf do");
        let _ = writeln!(out, "          %{{}} -> \"PDF\"");
        let _ = writeln!(out, "          _ ->");
        let _ = writeln!(out, "            case metadata.html do");
        let _ = writeln!(out, "              %{{}} -> \"HTML\"");
        let _ = writeln!(out, "              _ -> inspect(metadata)");
        let _ = writeln!(out, "            end");
        let _ = writeln!(out, "        end");
        let _ = writeln!(out, "    end");
        let _ = writeln!(out, "  end");
    }

    let _ = writeln!(out);

    for (i, fixture) in fixtures.iter().enumerate() {
        if let Some(http) = &fixture.http {
            http::render_http_test_case(&mut out, fixture, http);
        } else {
            let mut case = String::new();
            test_case::render_test_case(
                &mut case,
                fixture,
                e2e_config,
                module_path,
                function_name,
                result_var,
                args,
                options_type,
                options_default_fn,
                enum_fields,
                handle_struct_type,
                handle_atom_list_fields,
                adapters,
                enums,
                config,
                type_defs,
                errors,
                functions,
            );
            if clears_a_registry(fixture, e2e_config, config, Language::Elixir, "elixir") {
                case = isolate_elixir_test(&case, &fixture.id);
            }
            out.push_str(&case);
            // ~keep Elixir's error path asserts `{:error, _}` and returns, so every other
            // assertion on an error fixture — most often an `equals` against `error.status_code`
            // — leaves no trace in the generated file. The marker sits after the emitted `test`
            // block, at `defmodule` body level, rather than inside it: the body is built in
            // `test_case.rs`, which another change owns.
            crate::e2e::codegen::error_path_assertions::emit_completed_runtime(
                &mut out,
                fixture,
                "  # ",
                "elixir",
                &crate::e2e::codegen::error_field_checks::reachable_errors(
                    errors,
                    crate::e2e::codegen::error_field_checks::STATUS_CODE,
                ),
                "\n  end",
            );
        }
        if i + 1 < fixtures.len() {
            let _ = writeln!(out);
        }
    }

    append_mock_capture_helper(&mut out);

    let _ = writeln!(out, "end");
    out
}

/// Emit the `mock.*` once-per-suite request-count helper (alef issue #443) iff `out`'s rendered
/// test methods actually call it. Mirrors `java::test_file` / `kotlin::test_file`'s identical
/// gate: a private function (`defp`) appended directly to the module body, ahead of the closing
/// `end`, not gated behind `has_http` (a `mock.*` assertion can appear on a fixture that triggers
/// neither `has_http` nor `has_mock_server_tests`). Split out of `render_test_file` to keep that
/// function's cyclomatic complexity under the repo's limit.
fn append_mock_capture_helper(out: &mut String) {
    let Ok(capture) = crate::e2e::codegen::mock_assertions::mock_capture("elixir") else {
        return;
    };
    if !out.contains(capture.helper_name) {
        return;
    }
    let Some(rendered) = crate::e2e::codegen::mock_assertions::render_helper("elixir") else {
        return;
    };
    out.push('\n');
    out.push_str(&rendered);
}

#[cfg(test)]
mod error_path_marker_tests {
    use super::render_test_file;
    use crate::core::config::ResolvedCrateConfig;
    use crate::e2e::config::E2eConfig;
    use crate::e2e::fixture::{Assertion, Fixture};
    use std::collections::{HashMap, HashSet};

    fn render_with_errors(
        extra: Vec<Assertion>,
        declared_value: Option<&str>,
        errors: &[crate::core::ir::ErrorDef],
    ) -> String {
        render_call_with_errors(extra, declared_value, errors, false)
    }

    fn render_call_with_errors(
        extra: Vec<Assertion>,
        declared_value: Option<&str>,
        errors: &[crate::core::ir::ErrorDef],
        streaming: bool,
    ) -> String {
        let mut assertions = vec![Assertion {
            assertion_type: "error".into(),
            value: declared_value.map(|v| serde_json::Value::String(v.to_string())),
            ..Assertion::default()
        }];
        assertions.extend(extra);
        let fixture = Fixture {
            id: "rate_limited".into(),
            description: "Rejects the request".into(),
            assertions,
            ..Fixture::default()
        };
        let mut e2e_config = E2eConfig::default();
        e2e_config.call.function = "parse".into();
        if streaming {
            e2e_config.call.streaming = Some(crate::core::config::e2e::StreamingConfig::Enabled(true));
        }
        render_fixture(&fixture, &e2e_config, errors)
    }

    fn render_fixture(fixture: &Fixture, e2e_config: &E2eConfig, errors: &[crate::core::ir::ErrorDef]) -> String {
        let enum_fields: HashMap<String, String> = HashMap::new();
        let handle_atom_list_fields: HashSet<String> = HashSet::new();
        let _ = crate::e2e::codegen::take_skip_records();
        render_test_file(
            "error",
            &[fixture],
            e2e_config,
            "Sample",
            "parse",
            "result",
            &[],
            None,
            None,
            &enum_fields,
            None,
            &handle_atom_list_fields,
            &[],
            &[],
            &ResolvedCrateConfig::default(),
            &[],
            errors,
            &[],
        )
    }

    fn render(extra: Vec<Assertion>) -> String {
        render_with_errors(extra, None, &[])
    }

    /// Elixir's error path asserts `{:error, _}` and returns, so every other assertion on the
    /// fixture used to leave no trace in the generated file at all.
    #[test]
    fn elixir_equals_on_an_error_field_is_named_instead_of_dropped() {
        let out = render(vec![Assertion {
            assertion_type: "equals".into(),
            field: Some("error.status_code".into()),
            ..Assertion::default()
        }]);

        // Positive first: the error block really rendered.
        assert!(
            out.contains("assert {:error, _} ="),
            "the error block must render:\n{out}"
        );
        assert!(
            out.contains(
                "# skipped: assertion type 'equals' has no accessor for error field error.status_code in this backend"
            ),
            "got:\n{out}"
        );

        let records = crate::e2e::codegen::take_skip_records();
        assert_eq!(records.len(), 1, "got: {records:?}");
        assert_eq!(records[0].language, "elixir");
        assert_eq!(records[0].field, "equals");
    }

    /// A validation fixture may fail while the handle is created; that branch checks the variant
    /// the same way as the call.
    #[test]
    fn elixir_compares_the_kind_when_creating_the_handle_fails() {
        let fixture = Fixture {
            id: "bad_config".into(),
            category: Some("validation".into()),
            description: "Rejects the config".into(),
            assertions: vec![Assertion {
                assertion_type: "error".into(),
                value: Some(serde_json::json!("Authentication")),
                ..Assertion::default()
            }],
            ..Fixture::default()
        };
        let mut e2e_config = E2eConfig::default();
        e2e_config.call.function = "parse".into();
        e2e_config.call.args = vec![crate::e2e::config::ArgMapping {
            name: "engine".into(),
            field: "input.config".into(),
            arg_type: "handle".into(),
            optional: false,
            owned: false,
            element_type: None,
            go_type: None,
            vec_inner_is_ref: false,
            trait_name: None,
        }];
        let errors = crate::e2e::codegen::error_field_checks::test_fixtures::status_code_errors();

        let out = render_fixture(&fixture, &e2e_config, &errors);

        assert_eq!(
            out.matches("assert __reason.kind == :authentication").count(),
            2,
            "got:\n{out}"
        );
        assert!(!out.contains("String.contains?"), "got:\n{out}");
    }

    /// The typed error reaches Elixir as an exception struct with a `status` field, so the
    /// `error.status_code` assertion matches it instead of being named as skipped.
    #[test]
    fn elixir_error_status_code_matches_the_status_of_the_reason() {
        let out = render_with_errors(
            vec![Assertion {
                assertion_type: "equals".into(),
                field: Some("error.status_code".into()),
                value: Some(serde_json::json!(401)),
                ..Assertion::default()
            }],
            None,
            &crate::e2e::codegen::error_field_checks::test_fixtures::status_code_errors(),
        );

        assert!(out.contains("assert {:error, __reason} ="), "got:\n{out}");
        assert!(out.contains("assert %{status: 401} = __reason"), "got:\n{out}");
        assert!(!out.contains("has no accessor for error field"), "got:\n{out}");
        assert!(crate::e2e::codegen::take_skip_records().is_empty());
    }

    /// A streaming call reports its failure while the stream is read, so the status check
    /// matches the reason taken from the stream rather than being named as skipped.
    #[test]
    fn elixir_stream_error_status_code_matches_the_status_of_the_reason() {
        let out = render_call_with_errors(
            vec![Assertion {
                assertion_type: "equals".into(),
                field: Some("error.status_code".into()),
                value: Some(serde_json::json!(401)),
                ..Assertion::default()
            }],
            None,
            &crate::e2e::codegen::error_field_checks::test_fixtures::status_code_errors(),
            true,
        );

        assert!(
            out.contains("Enum.to_list(__stream)"),
            "the stream path must render, got:\n{out}"
        );
        assert!(out.contains("assert %{status: 401} = __reason"), "got:\n{out}");
        assert!(!out.contains("has no accessor for error field"), "got:\n{out}");
        assert!(crate::e2e::codegen::take_skip_records().is_empty());
    }

    /// Negative control: a lone `error` assertion must leave the generated file marker-free.
    #[test]
    fn elixir_a_lone_error_assertion_renders_no_marker() {
        let out = render(Vec::new());

        assert!(
            out.contains("assert {:error, _} ="),
            "the error block must render:\n{out}"
        );
        assert!(!out.contains("has no accessor for error field"), "got:\n{out}");
    }

    /// The defect this fix closes, driven through the real per-fixture-file rendering entry
    /// point: a declared value naming a real `ErrorVariant` — the NIF boundary collapses every
    /// reason to a String via `.map_err(|e| e.to_string())`, so `inspect/1` never sees an atom
    /// or struct to report a variant's identity through — must render the registered skip, not
    /// a `String.contains?` check that can never pass.
    #[test]
    fn elixir_compares_the_kind_of_a_known_variant() {
        use crate::core::ir::{ErrorDef, ErrorVariant};

        let errors = vec![ErrorDef {
            exception_base: None,
            name: "ApiError".to_string(),
            rust_path: "lib::ApiError".to_string(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                name: "Authentication".to_string(),
                error_code: Some(100),
                is_unit: true,
                ..ErrorVariant::default()
            }],
            doc: String::new(),
            methods: vec![],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }];
        let out = render_with_errors(Vec::new(), Some("Authentication"), &errors);

        assert!(
            out.contains("assert {:error, __reason} ="),
            "the call must still be proven to fail, got:\n{out}"
        );
        assert!(out.contains("assert __reason.kind == :authentication"), "got:\n{out}");
    }
}
