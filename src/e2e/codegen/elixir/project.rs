use crate::core::template_versions as tv;
use crate::e2e::config::E2eConfig;
use std::fmt::Write as FmtWrite;

// render_app_harness has been moved to a consumer extension
// (the e2e extension). Do not add it back here.

/// Emit an Elixir snippet that stops the suite when an `[e2e.env]` variable is missing from the
/// OS environment. `System.put_env` only updates the BEAM's own copy, which a NIF's libc
/// `getenv` never sees, so the values must be exported before `mix test` starts.
/// Returns empty when no env vars are configured.
///
/// `env` is a `BTreeMap`, so this already iterates in key order -- no separate sort needed. ~keep
fn render_env_setup_block(e2e_config: &E2eConfig) -> String {
    if e2e_config.env.is_empty() {
        return String::new();
    }
    let pairs: Vec<String> = e2e_config
        .env
        .iter()
        .map(|(k, v)| format!("{{\"{k}\", \"{v}\"}}"))
        .collect();
    let mut out = String::new();
    out.push_str("# Native code reads the OS environment, which System.put_env cannot change.\n");
    out.push_str(&format!(
        "missing = for {{k, v}} <- [{}], System.get_env(k) == nil, do: \"#{{k}}=#{{v}}\"\n\n",
        pairs.join(", ")
    ));
    out.push_str("if missing != [] do\n");
    out.push_str(
        "  Mix.raise(\"Set these environment variables before running mix test: \" <> Enum.join(missing, \" \"))\n",
    );
    out.push_str("end\n\n");
    out
}

/// Emit the test-documents environment setup.
///
/// The chdir runs from `test_documents_dir` so relative file URIs resolve,
/// mirroring the Python/Go suites. Returns an empty string when no `[e2e.env]`
/// entries are configured — the native propagation and the chdir are only needed
/// by suites that opt into env-driven setup (and the empty case keeps the
/// generated `test_helper.exs` free of any `System.get_env` references).
fn render_test_documents_env(e2e_config: &E2eConfig) -> String {
    if e2e_config.env.is_empty() {
        return String::new();
    }

    let mut out = String::new();

    let rel = e2e_config.test_documents_relative_from(1);
    out.push_str("# Tests construct absolute paths via test_documents_path, so no chdir needed.\n");
    out.push_str("# Set ALEF_TEST_DOCUMENTS_DIR for any custom code that may reference it.\n");
    out.push_str("unless System.get_env(\"ALEF_TEST_DOCUMENTS_DIR\") do\n");
    out.push_str("  test_documents_dir = Path.expand(\"");
    out.push_str(&rel);
    out.push_str("\", __DIR__)\n");
    out.push_str("  System.put_env(\"ALEF_TEST_DOCUMENTS_DIR\", test_documents_dir)\n");
    out.push_str("end\n\n");

    out
}

/// Render the non-server-pattern `test/test_helper.exs`.
///
/// Covers the mock-server case (`has_http_tests` = true) and the NIF-only case.
/// The server-pattern (`uses_harness`) branch is owned by a consumer extension
/// via `Extension::emit_e2e`.
pub(super) fn render_test_helper(has_http_tests: bool, e2e_config: &E2eConfig) -> String {
    // Environment variables (including E2E_ALLOW_PRIVATE_NETWORK) must be set BEFORE
    // the Rustler NIF loads (at first module init). render_env_setup_block fails fast when
    // an [e2e.env] var is absent from the OS environment.
    let env_setup = render_env_setup_block(e2e_config);
    let test_documents_env = render_test_documents_env(e2e_config);

    if has_http_tests {
        let finch_setup = r#"# Start a named Finch pool before ExUnit configured to use HTTP/1 only.
# Tests pass `finch: AlefE2EFinch` on every Req call; the pool's protocol
# selection (via `pools.default.protocols: [:http1]`) is the canonical place
# to pin the wire protocol since Req rejects per-call `:connect_options` when
# `:finch` is set.
{:ok, _} = Finch.start_link(name: AlefE2EFinch, pools: %{:default => [protocols: [:http1]]})

ExUnit.start()

"#;
        let mock_server = crate::e2e::template_env::render(
            "elixir/test_helper_mock_server.exs.jinja",
            crate::alef_context! { alt_host => e2e_config.alt_host },
        );
        format!("{}{}{}{}", env_setup, test_documents_env, finch_setup, mock_server)
    } else {
        format!("{}{}ExUnit.start()\n", env_setup, test_documents_env)
    }
}

/// Which kinds of e2e tests this generated suite contains, used to decide which optional mix
/// deps (`:rustler` + its NIF loader, or `:finch` + `:req` + `:jason`) the manifest must declare.
/// Bundled so `render_mix_exs` stays at 4 parameters. ~keep
pub(super) struct MixTestSurface {
    pub(super) has_json_clients: bool,
    pub(super) has_http_tests: bool,
    pub(super) has_mock_server_tests: bool,
    pub(super) has_nif_tests: bool,
    pub(super) uses_harness: bool,
}

pub(super) fn render_mix_exs(
    pkg_name: &str,
    pkg_path: &str,
    dep_mode: crate::e2e::config::DependencyMode,
    test_surface: MixTestSurface,
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{}", crate::core::hash::SELF_MARKING_HEADER_LINE_HASH);
    let _ = writeln!(out);
    let _ = writeln!(out, "defmodule E2eElixir.MixProject do");
    let _ = writeln!(out, "  use Mix.Project");
    let _ = writeln!(out);
    let _ = writeln!(out, "  def project do");
    let _ = writeln!(out, "    [");
    let _ = writeln!(out, "      app: :e2e_elixir,");
    let _ = writeln!(out, "      version: \"0.1.0\",");
    let _ = writeln!(out, "      elixir: \"{}\",", tv::toolchain::ELIXIR_REQUIREMENT);
    let _ = writeln!(out, "      deps: deps()");
    let _ = writeln!(out, "    ]");
    let _ = writeln!(out, "  end");
    let _ = writeln!(out);
    let _ = writeln!(out, "  defp deps do");
    let _ = writeln!(out, "    [");

    // Build the list of deps, then join with commas to avoid double-commas.
    let mut deps: Vec<String> = Vec::new();

    // Add the binding NIF dependency when there are non-HTTP tests.
    if test_surface.has_nif_tests && !pkg_path.is_empty() {
        let pkg_atom = pkg_name;
        let nif_dep = match dep_mode {
            crate::e2e::config::DependencyMode::Local => {
                format!("      {{:{pkg_atom}, path: \"{pkg_path}\"}}")
            }
            crate::e2e::config::DependencyMode::Registry => {
                // Registry mode: pkg_path is repurposed as the version string.
                format!("      {{:{pkg_atom}, \"{pkg_path}\"}}")
            }
        };
        deps.push(nif_dep);
        // rustler_precompiled provides the precompiled NIF loader.
        deps.push(format!(
            "      {{:rustler_precompiled, \"{rp}\"}}",
            rp = tv::hex::RUSTLER_PRECOMPILED
        ));
        // rustler must be a direct, non-optional dep in the consumer project for
        // `force_build: Mix.env() in [:test, :dev]` to actually fetch the rustler hex
        // package. With `optional: true` mix omits it when no other dep declares it as
        // required, breaking the build-from-source path used by the e2e suite.
        deps.push(format!(
            "      {{:rustler, \"{rustler}\", runtime: false}}",
            rustler = tv::hex::RUSTLER
        ));
    }

    // Add Req + Jason + Finch for HTTP testing, mock-server testing, or
    // server-pattern harness. The test_helper.exs is emitted whenever any of
    // `has_http_tests`, `has_mock_server_tests`, or `uses_harness` is true
    // (see render_test_helper invocation) and always calls
    // Finch.start_link(name: AlefE2EFinch), so all three flags must trigger
    // dep inclusion. Without `has_mock_server_tests` here, projects that use
    // mock-server fixtures via `mock_response` / `client_factory` but no raw
    // http fixtures (and no harness) generate a test_helper.exs that calls
    // Finch without the corresponding mix dep, producing
    // `(UndefinedFunctionError) function Finch.start_link/1 is undefined`
    // at `mix test`.
    append_runtime_dependencies(&mut deps, &test_surface);

    let _ = writeln!(out, "{}", deps.join(",\n"));
    let _ = writeln!(out, "    ]");
    let _ = writeln!(out, "  end");
    let _ = writeln!(out, "end");
    out
}

fn append_runtime_dependencies(deps: &mut Vec<String>, test_surface: &MixTestSurface) {
    if test_surface.has_http_tests || test_surface.has_mock_server_tests || test_surface.uses_harness {
        deps.push(format!("      {{:finch, \"{finch}\"}}", finch = tv::hex::FINCH));
        deps.push(format!("      {{:req, \"{req}\"}}", req = tv::hex::REQ));
        deps.push(format!("      {{:jason, \"{jason}\"}}", jason = tv::hex::JASON));
    }

    if test_surface.has_json_clients
        && !(test_surface.has_http_tests || test_surface.has_mock_server_tests || test_surface.uses_harness)
    {
        deps.push(format!("      {{:jason, \"{jason}\"}}", jason = tv::hex::JASON));
    }
}
