//! Instrumented e2e commands for the suites whose coverage option lives on the command line, so that
//! the environment cannot add it. They replace the configured e2e command.

use super::{BUILT_IN_REPORT, WASM_RESULTS, ZIG_RESULTS, coverage_dir};
use crate::core::config::shell::quote_word;
use crate::core::config::{Language, ResolvedCrateConfig};

/// A Mix script: cover-compile the binding's modules, then run the tests in the same VM. Modules that
/// load a NIF are left alone, because a NIF library cannot be loaded into a recompiled module.
const ELIXIR_SCRIPT: &str = r#"Mix.ensure_application!(:tools)
:cover.start()
modules =
  for beam <- Path.wildcard(Path.join([Mix.Project.build_path(), "lib", app, "ebin", "*.beam"])),
      {:ok, {_, [imports: imports]}} = :beam_lib.chunks(String.to_charlist(beam), [:imports]),
      {:erlang, :load_nif, 2} not in imports do
    {:ok, module} = :cover.compile_beam(String.to_charlist(beam))
    module
  end
Application.load(:ex_unit)
ExUnit.after_suite(fn _ ->
  records =
    for module <- modules do
      {:ok, lines} = :cover.analyse(module, :calls, :line)
      hits = for {{_, line}, calls} <- lines, line > 0, do: "DA:#{line},#{calls}\n"
      "TN:\nSF:#{module.module_info(:compile)[:source]}\n#{hits}end_of_record\n"
    end
  File.write!(report, records)
end)
Mix.Task.run("test")"#;

/// The directory of one e2e suite.
fn suite_dir(config: &ResolvedCrateConfig, name: &str) -> Option<String> {
    let output = config.e2e.as_ref()?.effective_output().trim_end_matches('/');
    Some(format!("{output}/{name}"))
}

/// `lang`'s report as seen from `dir`.
fn report_from(config: &ResolvedCrateConfig, dir: &str, lang: Language) -> String {
    let up = "../".repeat(dir.split('/').filter(|part| !part.is_empty() && *part != ".").count());
    format!("{up}{}/{lang}.{BUILT_IN_REPORT}", coverage_dir(config))
}

/// The command that creates the report directory and enters the suite.
fn enter(config: &ResolvedCrateConfig, dir: &str) -> String {
    format!(
        "mkdir -p {} && cd {}",
        quote_word(&coverage_dir(config)),
        quote_word(dir)
    )
}

/// The wasm-bindgen package the suite loads, relative to the workspace root.
pub(super) fn wasm_package(config: &ResolvedCrateConfig) -> String {
    config.wasm_crate_path().trim_start_matches("../").to_string()
}

/// Vitest's V8 coverage over the package's JavaScript, which is outside the suite's own root. The
/// WebAssembly itself cannot be instrumented: the target has no profiler runtime. The generated suite declares
/// `@vitest/coverage-v8`; `CI` keeps Vitest from offering to install it.
pub(super) fn wasm(config: &ResolvedCrateConfig) -> Option<Vec<String>> {
    let dir = suite_dir(config, "wasm")?;
    let pm = config.tools.node_pm();
    let vitest = match pm {
        "npm" => "npm exec -- vitest",
        "yarn" => "yarn vitest",
        _ => "pnpm exec vitest",
    };
    let up = "../".repeat(dir.split('/').filter(|part| !part.is_empty() && *part != ".").count());
    // Vitest empties this directory before it writes, so the report has one of its own.
    let reports = format!("{up}{}/{WASM_RESULTS}", coverage_dir(config));
    Some(vec![format!(
        "{} && {pm} install && CI=true {vitest} run --coverage.enabled --coverage.provider=v8 \
         --coverage.reporter=lcovonly --coverage.reportsDirectory={} --coverage.allowExternal \
         --coverage.include='**/pkg/**/*.js'",
        enter(config, &dir),
        quote_word(&reports),
    )])
}

/// `package:coverage`, which `dart test` drives, over the binding package only.
pub(super) fn dart(config: &ResolvedCrateConfig) -> Option<Vec<String>> {
    let dir = suite_dir(config, "dart")?;
    Some(vec![format!(
        "{} && dart pub get && dart test --concurrency=1 --coverage-path={} --coverage-package={}",
        enter(config, &dir),
        quote_word(&report_from(config, &dir, Language::Dart)),
        quote_word(&format!("^{}$", config.dart_pubspec_name())),
    )])
}

/// SwiftPM's instrumentation, then `llvm-cov` over the test bundle, which is a directory on macOS.
pub(super) fn swift(config: &ResolvedCrateConfig) -> Option<Vec<String>> {
    let dir = suite_dir(config, "swift_e2e")?;
    let enter = enter(config, &dir);
    let report = quote_word(&report_from(config, &dir, Language::Swift));
    Some(vec![
        format!("{enter} && swift test --enable-code-coverage"),
        format!(
            "{enter} && bin=\"$(swift build --show-bin-path)\" && \
             for bundle in \"$bin\"/*.xctest; do \
             if [ -d \"$bundle\" ]; then bundle=\"$bundle/Contents/MacOS/$(basename \"$bundle\" .xctest)\"; fi; done && \
             if command -v xcrun >/dev/null; then cov='xcrun llvm-cov'; else cov=llvm-cov; fi && \
             $cov export -format=lcov \"$bundle\" -instr-profile=\"$bin/codecov/default.profdata\" > {report}"
        ),
    ])
}

/// Erlang's `cover` around `mix test`: `mix test --cover` measures the e2e project, not its
/// dependency.
pub(super) fn elixir(config: &ResolvedCrateConfig) -> Option<Vec<String>> {
    let dir = suite_dir(config, "elixir")?;
    // The application name and the report path are Elixir string literals; JSON's are the same.
    let literal = |value: &str| serde_json::Value::from(value).to_string();
    let script = format!(
        "app = {}\nreport = Path.expand({})\n{ELIXIR_SCRIPT}",
        literal(&config.elixir_app_name()),
        literal(&report_from(config, &dir, Language::Elixir)),
    );
    Some(vec![format!(
        "{} && mix deps.get && MIX_ENV=test mix run --no-start -e {}",
        enter(config, &dir),
        quote_word(&script),
    )])
}

/// The generated `build.zig` instruments the test binaries with rustup's `llvm-tools`, which also
/// ship the profile runtime, then `llvm-cov gcov` reads each binary's data.
pub(super) fn zig(config: &ResolvedCrateConfig) -> Option<Vec<String>> {
    if config.e2e.as_ref()?.dep_mode != crate::e2e::config::DependencyMode::Local {
        return None;
    }
    let dir = suite_dir(config, "zig")?;
    let results = format!("{}/{ZIG_RESULTS}", coverage_dir(config));
    let toolchain = "lib=\"$(rustc --print sysroot)/lib/rustlib/$(rustc -vV | sed -n 's/^host: //p')\"";
    Some(vec![
        format!(
            "mkdir -p {results} && out=\"$PWD\"/{results} && {toolchain} && \
             profiler=\"$(ls \"$lib\"/lib/libprofiler_builtins-*.rlib)\" && cd {dir} && \
             zig build test -Dcoverage=\"$out\" -Dllvm-tools=\"$lib/bin\" -Dprofiler-runtime=\"$profiler\"",
            results = quote_word(&results),
            dir = quote_word(&dir),
        ),
        format!(
            "{toolchain} && for suite in {}/*/; do \
             (cd \"$suite\" && \"$lib/bin/llvm-cov\" gcov -p -x ./*.gcno >/dev/null) || exit 1; done",
            quote_word(&results),
        ),
    ])
}

#[cfg(test)]
mod tests;
