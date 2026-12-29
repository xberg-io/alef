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
/// a bridge's `clear_fn`, or it registers a backend in a suite whose teardown clears the
/// registry (Dart and Go; the others unregister only what they added).
pub(crate) fn clears_a_registry(
    fixture: &Fixture,
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
    language: Language,
    lang: &str,
) -> bool {
    let teardown_clears = matches!(language, Language::Dart | Language::Go);
    std::iter::once(fixture.clone())
        .chain(fixture.follow_up_fixtures())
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
                let registers = bridge
                    .register_fn
                    .as_deref()
                    .is_some_and(|register| step.id.contains(register));
                clears || teardown_clears && registers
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

/// Make a Go test re-run itself alone in a child copy of the test binary.
pub(crate) fn isolate_go_test(rendered: &str) -> String {
    let guard = format!(
        "\t// Clears a process-global plugin registry, so it runs in a process of its own.\n\
         \tif os.Getenv(\"{ISOLATED_TEST_ENV}\") != t.Name() {{\n\
         \t\tself, err := os.Executable()\n\
         \t\tif err != nil {{\n\
         \t\t\tt.Fatalf(\"cannot find the test binary: %v\", err)\n\
         \t\t}}\n\
         \t\tchild := exec.Command(self, \"-test.run=^\"+t.Name()+\"$\")\n\
         \t\tchild.Env = append(os.Environ(), \"{ISOLATED_TEST_ENV}=\"+t.Name())\n\
         \t\tif output, err := child.CombinedOutput(); err != nil {{\n\
         \t\t\tt.Fatalf(\"isolated run failed: %v\\n%s\", err, output)\n\
         \t\t}}\n\
         \t\treturn\n\
         \t}}\n"
    );
    open_with(rendered, "func Test_", &guard)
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
         var start = new System.Diagnostics.ProcessStartInfo(\"dotnet\") {{ RedirectStandardOutput = true }};\n            \
         start.ArgumentList.Add(\"test\");\n            \
         start.ArgumentList.Add(GetType().Assembly.Location);\n            \
         start.ArgumentList.Add(\"--filter\");\n            \
         start.ArgumentList.Add($\"FullyQualifiedName={{GetType().FullName}}.{name}\");\n            \
         start.Environment[\"{ISOLATED_TEST_ENV}\"] = \"{name}\";\n            \
         start.Environment[\"DOTNET_CLI_UI_LANGUAGE\"] = \"en\";\n            \
         using var child = System.Diagnostics.Process.Start(start)!;\n            \
         var output = child.StandardOutput.ReadToEnd();\n            \
         child.WaitForExit();\n            \
         Assert.True(child.ExitCode == 0 && !output.Contains(\"No test matches\"), output);\n            \
         return;\n        \
         }}\n"
    );
    open_with(rendered, &format!(" {name}("), &guard)
}

/// The `test_*.py` file that runs `isolated_name` in a process of its own.
pub(crate) fn python_runner(category: &str, isolated_name: &str) -> String {
    let header = hash::e2e_header(CommentStyle::Hash);
    format!(
        "{header}\"\"\"Registry-clearing cases of category {category}, in their own process.\"\"\"\n\
         \n\
         import subprocess\n\
         import sys\n\
         from pathlib import Path\n\
         \n\
         \n\
         def test_{category}_registry_clearing_cases() -> None:\n    \
         cases = Path(__file__).with_name(\"{isolated_name}\")\n    \
         result = subprocess.run(\n        \
         [sys.executable, \"-m\", \"pytest\", str(cases)], capture_output=True, text=True, check=False\n    \
         )\n    \
         assert result.returncode == 0, result.stdout + result.stderr\n"
    )
}

/// The `*_spec.rb` file that runs `isolated_name` in a process of its own.
pub(crate) fn ruby_runner(category: &str, isolated_name: &str) -> String {
    let header = hash::e2e_header(CommentStyle::Hash);
    format!(
        "{header}# frozen_string_literal: true\n\
         \n\
         require 'rbconfig'\n\
         \n\
         RSpec.describe '{category}: registry-clearing cases' do\n  \
         it 'passes in a process of its own' do\n    \
         cases = File.join(__dir__, '{isolated_name}')\n    \
         expect(system(RbConfig.ruby, '-S', 'rspec', cases)).to be(true)\n  \
         end\n\
         end\n"
    )
}

#[cfg(test)]
mod tests;
