//! Which test cases must run in a process of their own because they clear a plugin registry.
//!
//! The registries are process-global Rust statics, so a `clear_*` call removes the built-ins
//! that every later case of the same process expects.

use crate::core::config::{Language, ResolvedCrateConfig};
use crate::core::hash::{self, CommentStyle};
use crate::e2e::config::E2eConfig;
use crate::e2e::fixture::Fixture;

/// The variable a test sets on the child process that runs one isolated case.
pub(crate) const ISOLATED_TEST_ENV: &str = "ALEF_ISOLATED_TEST";

/// Whether running `fixture`, or one of its follow-up steps, clears a plugin registry: it calls
/// a bridge's `clear_fn`, or (Dart and Go) it registers a backend that no `unregister_fn` can
/// remove, which would otherwise stay registered for the rest of the suite.
pub(crate) fn clears_a_registry(
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    language: Language,
    lang: &str,
) -> bool {
    let shares_registrations = matches!(language, Language::Dart | Language::Go);
    std::iter::once(fixture.clone())
        .chain(fixture.sequence_fixtures())
        .any(|step| {
            let call = e2e_config.resolve_call_for_fixture(
                step.call.as_deref(),
                &step.id,
                &step.resolved_category(),
                &step.tags,
                &step.input,
            );
            config.trait_bridges_for(language).any(|bridge| {
                let clears = bridge.clear_fn.as_deref().is_some_and(|clear| {
                    step.call.as_deref() == Some(clear) || call.core_lookup_name(lang).as_deref() == Some(clear)
                });
                let leaves_registered = bridge.unregister_fn.is_none()
                    && bridge
                        .register_fn
                        .as_deref()
                        .is_some_and(|register| step.id.contains(register));
                clears || shares_registrations && leaves_registered
            })
        })
}

/// Insert `guard` as the first statements of the first method in `rendered` whose signature holds
/// `signature`. Its opening brace may sit on the signature line or on the next one.
fn open_with(rendered: &str, signature: &str, guard: &str) -> String {
    let Some(body) = rendered
        .find(signature)
        .and_then(|start| rendered[start..].find("{\n").map(|brace| start + brace + 2))
    else {
        return rendered.to_string();
    };
    format!("{}{guard}{}", &rendered[..body], &rendered[body..])
}

/// Make a PHPUnit test re-run itself alone in a child PHPUnit process. PHPUnit's own process
/// isolation does not pass the `-d extension=` flag of the generated runner on to its child, so the
/// runner exports its flags in `ALEF_PHP_CONFIG_ARGS`.
pub(crate) fn isolate_php_test(rendered: &str) -> String {
    let guard = crate::e2e::template_env::render(
        "php/isolated_test_guard.php.jinja",
        crate::alef_context! { variable => ISOLATED_TEST_ENV },
    );
    open_with(rendered, "public function test_", &guard)
}

/// Make an ExUnit test re-run itself alone in a child `mix test`. The child's own marker line
/// proves that the case ran there: a filter that selects nothing also exits zero.
pub(crate) fn isolate_elixir_test(rendered: &str, fixture_id: &str) -> String {
    let Some((head, body)) = rendered
        .find("test \"")
        .and_then(|start| rendered[start..].find(" do\n").map(|at| start + at + 4))
        .map(|at| rendered.split_at(at))
    else {
        return rendered.to_string();
    };
    let Some((body, tail)) = body.rfind("\n  end").map(|at| body.split_at(at + 1)) else {
        return rendered.to_string();
    };
    let body: String = body
        .lines()
        .map(|line| {
            if line.is_empty() {
                "\n".to_string()
            } else {
                format!("  {line}\n")
            }
        })
        .collect();
    let guard = crate::e2e::template_env::render(
        "elixir/isolated_test_guard.exs.jinja",
        crate::alef_context! {
            variable => ISOLATED_TEST_ENV,
            id => crate::e2e::escape::escape_elixir(fixture_id),
            body => body,
        },
    );
    format!("  @tag timeout: 600_000\n{head}{guard}\n{tail}")
}

/// Make a Go test re-run itself alone in a child copy of the test binary.
pub(crate) fn isolate_go_test(rendered: &str) -> String {
    let guard = format!(
        "\t// Clears a process-global plugin registry, so it runs in a process of its own.\n\
         \tif os.Getenv(\"{ISOLATED_TEST_ENV}\") != t.Name() {{\n\
         \t\tself, err := os.Executable()\n\
         \t\tif err != nil {{\n\
         \t\t\tt.Fatalf(\"cannot find the test binary: %v\", err)\n\
         \t\t}}\n\
         \t\tchild := exec.Command(self, \"-test.run=^\"+t.Name()+\"$\", \"-test.v\")\n\
         \t\tchild.Env = append(os.Environ(), \"{ISOLATED_TEST_ENV}=\"+t.Name())\n\
         \t\toutput, err := child.CombinedOutput()\n\
         \t\tif err != nil {{\n\
         \t\t\tt.Fatalf(\"isolated run failed: %v\\n%s\", err, output)\n\
         \t\t}}\n\
         \t\tif strings.Contains(string(output), \"--- SKIP: \"+t.Name()) {{\n\
         \t\t\tt.Skip(string(output))\n\
         \t\t}}\n\
         \t\treturn\n\
         \t}}\n"
    );
    open_with(rendered, "func Test_", &guard)
}

/// Make an XCTest method re-run itself alone in a child XCTest process, through the helper of
/// [`swift_isolation_helper`].
pub(crate) fn isolate_swift_test(rendered: &str) -> String {
    let Some(name) = rendered
        .find("func test")
        .and_then(|start| rendered[start + "func ".len()..].split('(').next())
    else {
        return rendered.to_string();
    };
    let guard = format!(
        "        // Clears a process-global plugin registry, so it runs in a process of its own.\n        \
         if try alefRanInOwnProcess(self, \"{name}\") {{ return }}\n"
    );
    open_with(rendered, "func test", &guard)
}

/// The Swift file declaring the helper [`isolate_swift_test`] calls.
pub(crate) fn swift_isolation_helper() -> String {
    let body = crate::e2e::template_env::render(
        "swift/isolated_test.swift.jinja",
        crate::alef_context! { variable => ISOLATED_TEST_ENV },
    );
    format!("{}{body}", hash::e2e_header(CommentStyle::DoubleSlash))
}

/// Make an xUnit test re-run itself alone with `dotnet test` on the built test assembly. A filter
/// that selects nothing also exits zero, so the parent rejects that message.
pub(crate) fn isolate_csharp_test(rendered: &str) -> String {
    let Some(name) = rendered
        .find(" Test_")
        .and_then(|start| rendered[start + 1..].split('(').next())
    else {
        return rendered.to_string();
    };
    let guard = format!(
        "        // Clears a process-global plugin registry, so it runs in a process of its own.\n        \
         if (Environment.GetEnvironmentVariable(\"{ISOLATED_TEST_ENV}\") != \"{name}\")\n        \
         {{\n            \
         var alefStart = new System.Diagnostics.ProcessStartInfo(\"dotnet\") {{ RedirectStandardOutput = true }};\n            \
         alefStart.ArgumentList.Add(\"test\");\n            \
         alefStart.ArgumentList.Add(GetType().Assembly.Location);\n            \
         alefStart.ArgumentList.Add(\"--filter\");\n            \
         alefStart.ArgumentList.Add($\"FullyQualifiedName={{GetType().FullName}}.{name}\");\n            \
         alefStart.Environment[\"{ISOLATED_TEST_ENV}\"] = \"{name}\";\n            \
         alefStart.Environment[\"DOTNET_CLI_UI_LANGUAGE\"] = \"en\";\n            \
         using var alefChild = System.Diagnostics.Process.Start(alefStart)!;\n            \
         var alefOutput = alefChild.StandardOutput.ReadToEnd();\n            \
         alefChild.WaitForExit();\n            \
         Assert.True(alefChild.ExitCode == 0 && !alefOutput.Contains(\"No test matches\"), alefOutput);\n            \
         return;\n        \
         }}\n"
    );
    open_with(rendered, &format!(" {name}("), &guard)
}

/// The `test_*.py` file that runs `isolated_name` in a process of its own. A skip in the child
/// is reported as a skip, not as a pass.
pub(crate) fn python_runner(category: &str, isolated_name: &str) -> String {
    let header = hash::e2e_header(CommentStyle::Hash);
    format!(
        "{header}\"\"\"Registry-clearing cases of category {category}, in their own process.\"\"\"\n\
         \n\
         import re\n\
         import subprocess\n\
         import sys\n\
         from pathlib import Path\n\
         \n\
         import pytest\n\
         \n\
         \n\
         def test_{category}_registry_clearing_cases() -> None:\n    \
         cases = Path(__file__).resolve().with_name(\"{isolated_name}\")\n    \
         result = subprocess.run(\n        \
         [sys.executable, \"-m\", \"pytest\", \"-rs\", str(cases)],\n        \
         cwd=cases.parent.parent,\n        \
         capture_output=True,\n        \
         text=True,\n        \
         check=False,\n    \
         )\n    \
         assert result.returncode == 0, result.stdout + result.stderr\n    \
         if re.search(r\"\\b\\d+ skipped\\b\", result.stdout.strip().splitlines()[-1]):\n        \
         pytest.skip(result.stdout)\n"
    )
}

/// The `*_spec.rb` file that runs `isolated_name` in a process of its own, from the project
/// directory: `spec_helper` may have left this process in the fixture documents directory.
pub(crate) fn ruby_runner(category: &str, isolated_name: &str) -> String {
    let header = hash::e2e_header(CommentStyle::Hash);
    format!(
        "{header}# frozen_string_literal: true\n\
         \n\
         require 'open3'\n\
         require 'rbconfig'\n\
         \n\
         RSpec.describe '{category}: registry-clearing cases' do\n  \
         it 'passes in a process of its own' do\n    \
         cases = File.join(__dir__, '{isolated_name}')\n    \
         output, status = Open3.capture2e(RbConfig.ruby, '-S', 'rspec', cases, chdir: File.dirname(__dir__))\n    \
         expect(status.success?).to be(true), output\n    \
         skip(output) if output.match?(/[1-9]\\d* pending/)\n  \
         end\n\
         end\n"
    )
}

#[cfg(test)]
mod tests;
