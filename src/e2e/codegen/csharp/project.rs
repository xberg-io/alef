//! C# e2e project and shared test setup rendering.

use crate::core::config::manifest_extras::ManifestExtras;
use crate::core::hash::{self, CommentStyle};
use crate::core::template_versions as tv;
use std::collections::BTreeMap;
use std::fmt::Write as FmtWrite;

/// ~keep Detect whether any fixture that will actually run in this assembly invokes a
/// trait-bridge registry mutation (`register_fn` / `unregister_fn` / `clear_fn` declared on any
/// `[[trait_bridges]]` entry — see `crate::core::config::trait_bridge::TraitBridgeConfig`). Those
/// functions mutate a process-global registry (OcrBackend, DocumentExtractor, PostProcessor,
/// Validator, EmbeddingBackend, Renderer, ... — whatever bridges the crate declares), and xUnit
/// parallelizes test classes within an assembly by default, so a class that clears/(un)registers
/// a backend can race a concurrently-scheduled class that reads the same registry through the
/// ordinary call path. No fixture metadata declares which OTHER fixtures read a given registry,
/// so there is no generically sound way to scope the fix to just the affected classes --
/// serializing the whole assembly whenever any such mutating fixture is present is the only
/// mitigation that does not depend on knowing that in advance. Keyed on the trait-bridge config
/// rather than any specific trait or fixture name, so every declared bridge is covered, not just
/// one.
pub(super) fn assembly_has_registry_mutating_fixture(
    groups: &[crate::e2e::fixture::FixtureGroup],
    lang: &str,
    e2e_config: &crate::e2e::config::E2eConfig,
    config: &crate::core::config::ResolvedCrateConfig,
    fixture_has_callable: fn(&crate::e2e::fixture::Fixture, &crate::e2e::config::E2eConfig) -> bool,
) -> bool {
    groups
        .iter()
        .flat_map(|g| g.fixtures.iter())
        .filter(|f| crate::e2e::codegen::should_include_fixture(f, lang, e2e_config))
        .filter(|f| fixture_has_callable(f, e2e_config))
        .any(|f| {
            std::iter::once(f.clone())
                .chain(f.sequence_fixtures())
                .any(|call| crate::e2e::codegen::recipe::trait_bridge_function_identity(config, &call).is_some())
        })
}

pub(super) fn render_csproj(
    nuget_package_id: &str,
    pkg_path: &str,
    pkg_version: &str,
    dep_mode: crate::e2e::config::DependencyMode,
    extras: Option<&ManifestExtras>,
    runtime_identifiers: &[&str],
) -> String {
    let pkg_ref = match dep_mode {
        crate::e2e::config::DependencyMode::Registry => {
            // Reference the published NuGet id (which can differ from the C# namespace /
            // local project name) so `dotnet restore` finds the package on nuget.org.
            format!("    <PackageReference Include=\"{nuget_package_id}\" Version=\"{pkg_version}\" />")
        }
        crate::e2e::config::DependencyMode::Local => {
            format!("    <ProjectReference Include=\"{pkg_path}\" />")
        }
    };

    // Build extras block: combine dependencies and dev_dependencies as PackageReference elements.
    // C# .csproj has no dev/runtime split — all are PackageReference. Both buckets render as
    // the same element type, though in practice harness_extras would only use dev_dependencies
    // (vitest, mock-server libs, etc.).
    let extras_block = match extras {
        Some(e) if !e.is_empty() => {
            let mut lines = Vec::new();
            // Combine both buckets (dependencies, dev_dependencies) into one sorted set.
            let mut all_deps = e.dependencies.clone();
            for (name, spec) in &e.dev_dependencies {
                all_deps.insert(name.clone(), spec.clone());
            }

            if !all_deps.is_empty() {
                for (name, spec) in &all_deps {
                    if let Some(version) = spec.version() {
                        lines.push(format!(
                            "    <PackageReference Include=\"{name}\" Version=\"{version}\" />"
                        ));
                    }
                }
            }
            lines.join("\n")
        }
        _ => String::new(),
    };

    // `alef test --e2e --coverage` collects with coverlet. A project that names the package itself
    // keeps its own version.
    let coverlet_version = (dep_mode == crate::e2e::config::DependencyMode::Local
        && !extras_block.contains("\"coverlet.collector\""))
    .then_some(tv::nuget::COVERLET_COLLECTOR);

    crate::e2e::template_env::render(
        "csharp/csproj.jinja",
        crate::alef_context! {
            pkg_ref => pkg_ref,
            extras_block => extras_block,
            coverlet_version => coverlet_version,
            runtime_identifiers => runtime_identifiers,
            native_dir => pkg_path.rsplit_once('/').map_or(".", |(directory, _)| directory),
            microsoft_net_test_sdk_version => tv::nuget::MICROSOFT_NET_TEST_SDK,
            xunit_version => tv::nuget::XUNIT,
            xunit_runner_version => tv::nuget::XUNIT_RUNNER_VISUALSTUDIO,
        },
    )
}

fn push_native_env_helper(out: &mut String) {
    out.push_str("    // libc setenv — Environment.SetEnvironmentVariable does not reliably propagate to the\n");
    out.push_str("    // native getenv the underlying library reads, so set it through the C runtime directly.\n");
    out.push_str("    [System.Runtime.InteropServices.DllImport(\"libc\", SetLastError = true)]\n");
    out.push_str("    private static extern int setenv(string name, string value, int overwrite);\n\n");
    out.push_str("    private static void SetNativeEnv(string name, string value)\n");
    out.push_str("    {\n");
    out.push_str("        Environment.SetEnvironmentVariable(name, value);\n");
    out.push_str("        if (!OperatingSystem.IsWindows())\n");
    out.push_str("        {\n");
    out.push_str("            try { setenv(name, value, 1); } catch { }\n");
    out.push_str("        }\n");
    out.push_str("    }\n\n");
}

fn push_repo_root_walk(out: &mut String, test_documents_dir: &str) {
    let _ = writeln!(
        out,
        "        // Walk up from the assembly directory until we find the repo root."
    );
    let _ = writeln!(
        out,
        "        // Prefer a sibling {test_documents_dir}/ directory (chdir into it so that"
    );
    out.push_str("        // fixture paths like \"docx/fake.docx\" resolve relative to it). If that\n");
    out.push_str("        // is absent (projects with no document fixtures), fall\n");
    out.push_str("        // back to a sibling alef.toml or fixtures/ marker as the repo root.\n");
    out.push_str("        var dir = new DirectoryInfo(AppContext.BaseDirectory);\n");
    out.push_str("        DirectoryInfo? repoRoot = null;\n");
    out.push_str("        while (dir != null)\n");
    out.push_str("        {\n");
    let _ = writeln!(
        out,
        "            var documentsCandidate = Path.Combine(dir.FullName, \"{test_documents_dir}\");"
    );
    out.push_str("            if (Directory.Exists(documentsCandidate))\n");
    out.push_str("            {\n");
    out.push_str("                repoRoot = dir;\n");
    out.push_str("                DocumentsDirectory = documentsCandidate;\n");
    out.push_str("                Directory.SetCurrentDirectory(documentsCandidate);\n");
    out.push_str("                break;\n");
    out.push_str("            }\n");
    out.push_str("            if (File.Exists(Path.Combine(dir.FullName, \"alef.toml\"))\n");
    out.push_str("                || Directory.Exists(Path.Combine(dir.FullName, \"fixtures\")))\n");
    out.push_str("            {\n");
    out.push_str("                repoRoot = dir;\n");
    out.push_str("                break;\n");
    out.push_str("            }\n");
    out.push_str("            dir = dir.Parent;\n");
    out.push_str("        }\n");
}

pub(super) fn render_test_setup(
    needs_mock_server: bool,
    disable_test_parallelization: bool,
    test_documents_dir: &str,
    namespace: &str,
    env: &BTreeMap<String, String>,
    alt_host: &str,
) -> String {
    let mut out = String::new();
    out.push_str(&hash::e2e_header(CommentStyle::DoubleSlash));
    out.push_str("using System;\n");
    out.push_str("using System.IO;\n");
    if needs_mock_server {
        out.push_str("using System.Diagnostics;\n");
    }
    out.push_str("using System.Runtime.CompilerServices;\n");
    out.push_str("using Xunit;\n\n");
    // xunit v3 moves the process into the assembly directory after module initializers have run, so
    // the fixture documents directory has to be entered again from inside the test run. ~keep
    let _ = writeln!(
        out,
        "[assembly: AssemblyFixture(typeof({namespace}.TestDocumentsDirectoryFixture))]"
    );
    if disable_test_parallelization {
        // ~keep A fixture in this assembly clears/(un)registers a process-global trait-bridge
        // registry (see `assembly_has_registry_mutating_fixture` above). xUnit parallelizes test
        // classes within an assembly by default, so without this a class that mutates a registry
        // can race a concurrently-scheduled class that reads it, producing intermittent failures
        // that never reproduce when run alone.
        out.push_str("[assembly: Xunit.v3.Parallelization(Mode = Xunit.Sdk.ParallelMode.None)]\n");
    }
    out.push('\n');
    let _ = writeln!(out, "namespace {namespace};\n");
    out.push_str(&crate::e2e::template_env::render(
        "csharp/test_documents_fixture.cs.jinja",
        crate::alef_context! {},
    ));
    out.push('\n');
    out.push_str("internal static class TestSetup\n");
    out.push_str("{\n");
    out.push_str("    internal static string? DocumentsDirectory { get; private set; }\n\n");
    if needs_mock_server {
        out.push_str("    private static Process? _mockServer;\n\n");
    }
    // When env vars are configured, emit a libc `setenv` P/Invoke plus a `SetNativeEnv`
    // helper. Managed `Environment.SetEnvironmentVariable` does not reliably propagate to
    // the native `getenv` the underlying FFI library reads (e.g. SSRF allow-listing for
    // loopback mock-server URLs), so push the value through the C runtime as well.
    if !env.is_empty() {
        push_native_env_helper(&mut out);
    }
    out.push_str("    [ModuleInitializer]\n");
    out.push_str("    internal static void Init()\n");
    out.push_str("    {\n");

    // Emit env vars if present. `env` is a `BTreeMap`, so this already iterates in key
    // order -- no separate sort needed to keep generation reproducible. ~keep
    if !env.is_empty() {
        for (key, value) in env {
            let _ = writeln!(
                out,
                "        if (Environment.GetEnvironmentVariable(\"{key}\") == null) {{"
            );
            let _ = writeln!(out, "            SetNativeEnv(\"{key}\", \"{value}\");");
            out.push_str("        }\n");
        }
        out.push('\n');
    }

    push_repo_root_walk(&mut out, test_documents_dir);
    if needs_mock_server {
        out.push('\n');
        let mock_server_code = crate::e2e::template_env::render(
            "csharp/test_setup_mock_server.cs.jinja",
            crate::alef_context! { alt_host => alt_host },
        );
        out.push_str(&mock_server_code);
    }
    out.push_str("    }\n");
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    const ALL_RIDS: &[&str] = &["win-x64", "win-arm64", "linux-x64", "linux-arm64", "osx-arm64"];

    use super::*;

    /// xunit v3 resets the working directory after module initializers, so the documents directory
    /// is entered again by an assembly fixture.
    #[test]
    fn test_setup_enters_the_documents_directory_from_an_assembly_fixture() {
        for parallelization_disabled in [false, true] {
            let output = render_test_setup(
                false,
                parallelization_disabled,
                "docs",
                "FixtureE2E",
                &BTreeMap::new(),
                "localhost",
            );

            assert!(
                output.contains("[assembly: AssemblyFixture(typeof(FixtureE2E.TestDocumentsDirectoryFixture))]"),
                "{output}"
            );
            assert!(
                output.contains("Directory.SetCurrentDirectory(TestSetup.DocumentsDirectory);"),
                "{output}"
            );
            assert!(output.contains("DocumentsDirectory = documentsCandidate;"), "{output}");
            assert_eq!(output.matches("using Xunit;").count(), 1, "{output}");
        }
    }

    #[test]
    fn test_render_test_setup_with_env_vars() {
        let mut env = BTreeMap::new();
        env.insert("ZEBRA_VAR".to_string(), "z_value".to_string());
        env.insert("ALPHA_VAR".to_string(), "a_value".to_string());
        env.insert("BETA_VAR".to_string(), "b_value".to_string());

        let output = render_test_setup(false, false, "fixtures", "FixtureE2E", &env, "localhost");

        assert!(output.contains("ALPHA_VAR"));
        assert!(output.contains("a_value"));
        assert!(output.contains("BETA_VAR"));
        assert!(output.contains("b_value"));
        assert!(output.contains("ZEBRA_VAR"));
        assert!(output.contains("z_value"));

        // Verify alphabetical order
        let alpha_pos = output.find("ALPHA_VAR").unwrap();
        let beta_pos = output.find("BETA_VAR").unwrap();
        let zebra_pos = output.find("ZEBRA_VAR").unwrap();
        assert!(alpha_pos < beta_pos && beta_pos < zebra_pos);

        // Verify SetEnvironmentVariable pattern
        assert!(output.contains("Environment.SetEnvironmentVariable("));
    }

    #[test]
    fn test_render_test_setup_empty_env() {
        let env = BTreeMap::new();
        let output = render_test_setup(false, false, "fixtures", "FixtureE2E", &env, "localhost");

        // Should not contain SetEnvironmentVariable calls for empty env
        assert!(!output.contains("Environment.SetEnvironmentVariable("));
        // The libc setenv P/Invoke is only emitted when env vars are configured.
        assert!(!output.contains("private static extern int setenv("));
        assert!(!output.contains("SetNativeEnv"));
    }

    #[test]
    fn test_render_test_setup_env_null_check() {
        let mut env = BTreeMap::new();
        env.insert("TEST_VAR".to_string(), "test_value".to_string());

        let output = render_test_setup(false, false, "fixtures", "FixtureE2E", &env, "localhost");

        // Verify null-check pattern: if null, set via the native-aware helper.
        assert!(output.contains("if (Environment.GetEnvironmentVariable(\"TEST_VAR\") == null)"));
        assert!(output.contains("SetNativeEnv(\"TEST_VAR\", \"test_value\");"));
        // The libc setenv P/Invoke and helper are emitted when env vars are present.
        assert!(output.contains("[System.Runtime.InteropServices.DllImport(\"libc\", SetLastError = true)]"));
        assert!(output.contains("private static extern int setenv(string name, string value, int overwrite);"));
        assert!(output.contains("private static void SetNativeEnv(string name, string value)"));
    }

    #[test]
    fn test_render_csproj_with_extras() {
        use crate::core::config::manifest_extras::{ExtraDepSpec, ManifestExtras};

        let mut extras = ManifestExtras::default();
        extras.dependencies.insert(
            "TreeSitter.DotNet".to_string(),
            ExtraDepSpec::Simple("1.3.0".to_string()),
        );

        let output = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            Some(&extras),
            ALL_RIDS,
        );

        // Verify the extras PackageReference is present
        assert!(
            output.contains("<PackageReference Include=\"TreeSitter.DotNet\" Version=\"1.3.0\" />"),
            "extras should inject PackageReference, got: {}",
            output
        );
        // Verify the main package reference is still there
        assert!(
            output.contains("<ProjectReference Include=\"../../packages/csharp/MyLib/MyLib.csproj\" />"),
            "Local mode should use ProjectReference"
        );
    }

    #[test]
    fn test_render_csproj_with_dev_dependencies() {
        use crate::core::config::manifest_extras::{ExtraDepSpec, ManifestExtras};

        let mut extras = ManifestExtras::default();
        extras
            .dev_dependencies
            .insert("Bogus".to_string(), ExtraDepSpec::Simple("^35.0.0".to_string()));

        let output = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            Some(&extras),
            ALL_RIDS,
        );

        // Dev dependencies should also render as PackageReference
        assert!(
            output.contains("<PackageReference Include=\"Bogus\" Version=\"^35.0.0\" />"),
            "dev_dependencies should inject as PackageReference, got: {}",
            output
        );
    }

    #[test]
    fn test_render_csproj_with_both_dependency_buckets() {
        use crate::core::config::manifest_extras::{ExtraDepSpec, ManifestExtras};

        let mut extras = ManifestExtras::default();
        extras.dependencies.insert(
            "TreeSitter.DotNet".to_string(),
            ExtraDepSpec::Simple("1.3.0".to_string()),
        );
        extras
            .dev_dependencies
            .insert("Bogus".to_string(), ExtraDepSpec::Simple("^35.0.0".to_string()));

        let output = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            Some(&extras),
            ALL_RIDS,
        );

        // Both buckets should be present
        assert!(output.contains("<PackageReference Include=\"TreeSitter.DotNet\""));
        assert!(output.contains("<PackageReference Include=\"Bogus\""));
    }

    #[test]
    fn test_render_csproj_without_extras() {
        let output = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            None,
            ALL_RIDS,
        );

        // Should not have extras block, only baseline dependencies
        assert!(output.contains("Microsoft.NET.Test.Sdk"));
        assert!(output.contains("<OutputType>Exe</OutputType>"));
        assert!(output.contains(&format!(
            "Include=\"xunit.v3.mtp-off\" Version=\"{}\"",
            tv::nuget::XUNIT
        )));
        assert!(!output.contains("Include=\"xunit\""));
        assert!(output.contains("<ProjectReference Include=\"../../packages/csharp/MyLib/MyLib.csproj\" />"));
    }

    #[test]
    #[ignore = "requires .NET SDK and NuGet restore"]
    fn generated_xunit_v3_project_runs_with_dotnet() {
        let dir = tempfile::tempdir().expect("temporary test workspace");
        let harness = write_generated_xunit_fixture(dir.path());
        let test_path = harness.join("Checks.cs");
        let test = "using Xunit; public class Checks { [Fact] public void Runs() { Assert.Equal(4, 2 + 2); } }";
        std::fs::write(&test_path, test.replace("Equal(4", "Equal(5")).expect("write failing control");
        let failed = run_generated_dotnet_test(&harness);
        let failed_stdout = String::from_utf8_lossy(&failed.stdout);
        assert!(!failed.status.success(), "failing control must fail: {failed_stdout}");
        assert!(
            failed_stdout.contains("Total tests: 1"),
            "control must run one test: {failed_stdout}"
        );
        std::fs::write(&test_path, test).expect("write passing test case");
        let output = run_generated_dotnet_test(&harness);
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            stdout.contains("Total tests: 1"),
            "dotnet must execute the generated test: {stdout}"
        );
    }

    fn write_generated_xunit_fixture(root: &std::path::Path) -> std::path::PathBuf {
        let library = root.join("library");
        let harness = root.join("harness");
        std::fs::create_dir_all(&library).expect("create library directory");
        std::fs::create_dir_all(&harness).expect("create harness directory");
        std::fs::write(
            library.join("Sample.csproj"),
            "<Project Sdk=\"Microsoft.NET.Sdk\"><PropertyGroup><TargetFramework>net10.0</TargetFramework></PropertyGroup></Project>",
        )
        .expect("write sample project");
        let project = render_csproj(
            "Sample",
            "../library/Sample.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            None,
            ALL_RIDS,
        );
        std::fs::write(harness.join("Harness.csproj"), project).expect("write generated harness");
        harness
    }

    fn run_generated_dotnet_test(harness: &std::path::Path) -> std::process::Output {
        std::process::Command::new("dotnet")
            .args(["test", "Harness.csproj", "--verbosity", "normal"])
            .current_dir(harness)
            .output()
            .expect("run dotnet test")
    }

    #[test]
    fn test_render_csproj_with_empty_extras() {
        use crate::core::config::manifest_extras::ManifestExtras;

        let extras = ManifestExtras::default(); // Empty: no dependencies or dev_dependencies

        let output = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            Some(&extras),
            ALL_RIDS,
        );

        // Empty extras should not affect output (idempotent)
        assert!(output.contains("Microsoft.NET.Test.Sdk"));
        assert!(output.contains("<ProjectReference Include=\"../../packages/csharp/MyLib/MyLib.csproj\" />"));
    }

    #[test]
    fn test_render_csproj_registry_mode_ignores_extras() {
        use crate::core::config::manifest_extras::{ExtraDepSpec, ManifestExtras};

        let mut extras = ManifestExtras::default();
        extras.dependencies.insert(
            "TreeSitter.DotNet".to_string(),
            ExtraDepSpec::Simple("1.3.0".to_string()),
        );

        let output = render_csproj(
            "Vendor.MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Registry,
            Some(&extras),
            ALL_RIDS,
        );

        // Registry mode references the published NuGet id (which can differ from the local
        // project/namespace name), not the on-disk project name. Extras are filtered at the
        // call site, so verify the baseline PackageReference uses the NuGet id.
        assert!(output.contains("<PackageReference Include=\"Vendor.MyLib\" Version=\"0.1.0\" />"));
        assert!(
            !output.contains("<PackageReference Include=\"MyLib\" Version=\"0.1.0\" />"),
            "registry mode must not reference the local project name, only the NuGet id"
        );
        assert!(output.contains("Microsoft.NET.Test.Sdk"));
    }

    #[test]
    fn test_render_csproj_registry_mode_uses_nuget_id_over_project_name() {
        // When the published NuGet id differs from the C# project/namespace name, the
        // registry-mode PackageReference must use the NuGet id so `dotnet restore` resolves
        // the package on nuget.org (regression: previously used the project name and hit
        // NU1101 "Unable to find package").
        let output = render_csproj(
            "MyOrg.MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "1.0.0-rc.26",
            crate::e2e::config::DependencyMode::Registry,
            None,
            ALL_RIDS,
        );

        assert!(
            output.contains("<PackageReference Include=\"MyOrg.MyLib\" Version=\"1.0.0-rc.26\" />"),
            "registry PackageReference must use the NuGet id, got: {output}"
        );
        assert!(
            !output.contains("Include=\"MyLib\" Version="),
            "registry mode must not reference the bare project name, got: {output}"
        );
    }

    #[test]
    fn test_render_csproj_extras_within_item_group() {
        use crate::core::config::manifest_extras::{ExtraDepSpec, ManifestExtras};

        let mut extras = ManifestExtras::default();
        extras.dependencies.insert(
            "TreeSitter.DotNet".to_string(),
            ExtraDepSpec::Simple("1.3.0".to_string()),
        );
        extras
            .dev_dependencies
            .insert("Moq".to_string(), ExtraDepSpec::Simple("4.16.0".to_string()));

        let output = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            Some(&extras),
            ALL_RIDS,
        );

        // Verify structure: extras should be within the first ItemGroup with test dependencies
        let first_item_group_start = output.find("<ItemGroup>").expect("should have ItemGroup");
        let first_item_group_end = output.find("</ItemGroup>").expect("should have /ItemGroup");
        let first_item_group = &output[first_item_group_start..=first_item_group_end];

        // Both extras and xunit should be in the same ItemGroup
        assert!(first_item_group.contains("xunit"), "xunit should be in first ItemGroup");
        assert!(
            first_item_group.contains("TreeSitter.DotNet"),
            "extras should be in first ItemGroup"
        );
        assert!(
            first_item_group.contains("Moq"),
            "dev_dependencies should also be in first ItemGroup"
        );

        // Verify the second ItemGroup has the pkg_ref
        let second_item_group_start = output[first_item_group_end..]
            .find("<ItemGroup>")
            .map(|i| i + first_item_group_end)
            .expect("should have second ItemGroup");
        let second_item_group_end = output[second_item_group_start..]
            .find("</ItemGroup>")
            .map(|i| i + second_item_group_start + 1)
            .unwrap_or(output.len());
        let second_item_group = &output[second_item_group_start..second_item_group_end];

        assert!(
            second_item_group.contains("ProjectReference"),
            "second ItemGroup should have ProjectReference"
        );
    }

    #[test]
    fn the_local_test_project_references_the_coverage_collector_once() {
        use crate::core::config::manifest_extras::{ExtraDepSpec, ManifestExtras};
        use crate::e2e::config::DependencyMode;

        let render = |mode, extras: Option<&ManifestExtras>| {
            let project = "../../packages/csharp/MyLib/MyLib.csproj";
            render_csproj("MyLib", project, "0.1.0", mode, extras, ALL_RIDS)
        };
        let references = |output: &str| output.matches("Include=\"coverlet.collector\"").count();
        let mut extras = ManifestExtras::default();
        extras.dependencies.insert(
            "coverlet.collector".to_string(),
            ExtraDepSpec::Simple("9.0.0".to_string()),
        );

        assert_eq!(references(&render(DependencyMode::Local, None)), 1);
        assert_eq!(references(&render(DependencyMode::Local, Some(&extras))), 1);
        assert_eq!(references(&render(DependencyMode::Registry, None)), 0);
    }

    #[test]
    fn test_render_csproj_idempotent_with_same_extras() {
        use crate::core::config::manifest_extras::{ExtraDepSpec, ManifestExtras};

        let mut extras = ManifestExtras::default();
        extras.dependencies.insert(
            "TreeSitter.DotNet".to_string(),
            ExtraDepSpec::Simple("1.3.0".to_string()),
        );

        let output1 = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            Some(&extras),
            ALL_RIDS,
        );

        let output2 = render_csproj(
            "MyLib",
            "../../packages/csharp/MyLib/MyLib.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            Some(&extras),
            ALL_RIDS,
        );

        assert_eq!(output1, output2, "rendering with identical extras should be idempotent");
    }

    /// #442: a non-default `[crates.e2e] alt_host` must be baked into the standalone
    /// mock-server spawn's environment, not silently dropped. A distinctive value
    /// (not the `"localhost"` default the other tests in this file use) proves the
    /// generator threads the configured value through rather than hard-coding it.
    #[test]
    fn test_setup_bakes_configured_alt_host_into_the_mock_server_spawn() {
        let env = BTreeMap::new();
        let output = render_test_setup(true, false, "fixtures", "FixtureE2E", &env, "alt-host-from-config.test");
        assert!(
            output.contains("psi.Environment[\"ALEF_MOCK_ALT_HOST\"] = \"alt-host-from-config.test\""),
            "TestSetup.cs must set ALEF_MOCK_ALT_HOST to the configured alt_host, got: {output}"
        );
    }

    #[test]
    fn native_libraries_are_copied_from_beside_the_referenced_project() {
        let output = render_csproj(
            "MyLib",
            "../../packages/csharp/Custom/Custom.csproj",
            "0.1.0",
            crate::e2e::config::DependencyMode::Local,
            None,
            ALL_RIDS,
        );
        assert!(
            output.contains("Include=\"../../packages/csharp/Custom/runtimes/osx-arm64/native/*\""),
            "{output}"
        );
        assert!(!output.contains("packages/csharp/MyLib/runtimes"), "{output}");
    }

    /// alef#1573: a package that ships no Windows ARM64 native must not get rules selecting it.
    #[test]
    fn runtime_rules_follow_the_configured_runtime_identifiers() {
        for rids in [&["win-x64"][..], &["win-x64", "win-arm64"][..]] {
            let output = render_csproj(
                "MyLib",
                "../../packages/csharp/MyLib/MyLib.csproj",
                "0.1.0",
                crate::e2e::config::DependencyMode::Local,
                None,
                rids,
            );
            let arm = usize::from(rids.contains(&"win-arm64"));
            assert_eq!(output.matches(">win-x64</RuntimeIdentifier>").count(), 1, "{output}");
            assert_eq!(output.matches("runtimes/win-x64/native/").count(), 1, "{output}");
            assert_eq!(
                output.matches(">win-arm64</RuntimeIdentifier>").count(),
                arm,
                "{output}"
            );
            assert_eq!(output.matches("runtimes/win-arm64/native/").count(), arm, "{output}");
            assert!(!output.contains("linux-x64"), "{output}");
        }
    }
}
