//! `repeat` (#1263) and `follow_up` (#1264) for the Elixir, R, Gleam and Brew targets. Each
//! generated test is compiled and run against stand-ins that log the calls they receive, so the
//! log proves the number, order and arguments of the calls. A missing toolchain skips the run
//! unless `ALEF_REQUIRE_<TOOL>` is set.

use alef::core::config::NewAlefConfig;
use std::path::Path;
use std::process::Command;

const REPEAT: &str = r#"{"id":"reuses_config","description":"config is reused","repeat":2,
  "input":{"path":"a.txt","config":{"output_format":"markdown"}},
  "assertions":[ASSERT_PLAIN]}"#;

/// The backend is registered by a follow-up step, so what only that step needs must still be
/// declared by the file.
const FOLLOW_UP: &str = r#"{"id":"drives_backend","description":"the registered backend is called",
  "input":{"path":"plain.txt"},
  "assertions":[ASSERT_PLAIN],
  "follow_up":[
    {"call":"register_backend","input":REGISTER},
    {"call":"extract","input":{"path":"image.png"},"assertions":[ASSERT_STUB]},
    {"call":"unregister_backend","input":{"name":"test-backend"}},
    {"call":"extract","input":{"path":"plain.txt"},"assertions":[ASSERT_PLAIN]}
  ]}"#;

const BACKEND: &str = r#"{"backend":{"name":"test-backend"}}"#;
const NAME: &str = r#"{"name":"test-backend"}"#;

fn fixture(template: &str, language: &str) -> String {
    // Brew reads fields out of the command's JSON output; the bindings return the text itself.
    let field = if language == "brew" {
        r#""field":"content","#
    } else {
        ""
    };
    let equals = |value: &str| format!(r#"{{"type":"equals",{field}"value":"{value}"}}"#);
    let register = if matches!(language, "elixir" | "r") {
        BACKEND
    } else {
        NAME
    };
    template
        .replace("REGISTER", register)
        .replace("ASSERT_PLAIN", &equals("plain text"))
        .replace("ASSERT_STUB", &equals("stub text"))
}

/// Generate the suite and return the test file of the `contract` category.
fn generate(language: &str, fixture_json: &str) -> Option<String> {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("fixture.json"), fixture_json).expect("fixture");

    let takes_config = fixture_json.contains("output_format");
    let config_arg = if takes_config {
        r#"
[[crates.e2e.call.args]]
name = "config"
field = "input.config"
type = "json_object"
"#
    } else {
        ""
    };
    let register_arg = if matches!(language, "elixir" | "r") {
        "name = \"backend\"\nfield = \"input.backend\"\ntype = \"test_backend\"\ntrait_name = \"Backend\""
    } else {
        "name = \"name\"\nfield = \"input.name\"\ntype = \"string\""
    };
    let brew = if language == "brew" {
        "[crates.e2e.call.overrides.brew]\ncli_flags = { \"input.path\" = \"--path\", \"input.name\" = \"--name\" }\n"
    } else {
        ""
    };
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = [{languages}]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.gleam]
json_object_wrapper = "sample.config_from_json({{json}})"

[[crates.trait_bridges]]
trait_name = "Backend"
super_trait = "Plugin"
register_fn = "register_backend"
unregister_fn = "unregister_backend"

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"
languages = ["{language}"]

[crates.e2e.call]
function = "extract"
module = "sample"
result_var = "result"
result_is_simple = {simple}

[[crates.e2e.call.args]]
name = "path"
field = "input.path"
type = "string"
{config_arg}
{brew}
[crates.e2e.calls.extract]
function = "extract"
module = "sample"
result_var = "result"
result_is_simple = {simple}

[[crates.e2e.calls.extract.args]]
name = "path"
field = "input.path"
type = "string"

[crates.e2e.calls.register_backend]
function = "register_backend"
module = "sample"
result_var = "result"
returns_void = true

[[crates.e2e.calls.register_backend.args]]
{register_arg}

[crates.e2e.calls.unregister_backend]
function = "unregister_backend"
module = "sample"
result_var = "result"
returns_void = true

[[crates.e2e.calls.unregister_backend.args]]
name = "name"
field = "input.name"
type = "string"
"#,
        simple = language != "brew",
        // Brew is an e2e target only, not a binding language.
        languages = if language == "brew" {
            "\"ffi\"".to_string()
        } else {
            format!("\"ffi\", \"{language}\"")
        },
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(&resolved, &e2e, Some(&[language.to_string()]), &[], &[], &[], &[])
        .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    files
        .into_iter()
        .find(|file| {
            let name = file.path.file_name().and_then(|name| name.to_str()).unwrap_or("");
            [
                "contract_test.exs",
                "test_contract.R",
                "contract_test.gleam",
                "test_contract.bats",
            ]
            .contains(&name)
        })
        .map(|file| file.content)
}

/// Elixir is a batch file on Windows, which `Command` finds only by its full name. ~keep
fn program(tool: &str) -> &str {
    if cfg!(windows) && tool == "elixir" {
        "elixir.bat"
    } else {
        tool
    }
}

fn available(tool: &str, version: &str) -> bool {
    let found = Command::new(program(tool))
        .arg(version)
        .output()
        .is_ok_and(|output| output.status.success());
    let required = format!("ALEF_REQUIRE_{}", tool.to_uppercase());
    assert!(
        found || std::env::var_os(&required).is_none(),
        "{required} is set but {tool} is unavailable"
    );
    found
}

fn write(directory: &Path, path: &str, content: &str) {
    let path = directory.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

/// Run `command` in `directory` and return the lines the stand-ins logged.
fn run(mut command: Command, directory: &Path, test: &str) -> Vec<String> {
    let log = directory.join("calls.log");
    let output = command
        .current_dir(directory)
        .env("CALL_LOG", &log)
        .output()
        .expect("run the generated test");
    assert!(
        output.status.success(),
        "{}\n{}\n{test}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    let calls = std::fs::read_to_string(log).unwrap_or_default();
    calls.lines().map(str::to_string).collect()
}

const ELIXIR_STAND_IN: &str = r#"
ExUnit.start(autorun: false)

defmodule Sample do
  defp log(line), do: File.write!(System.get_env("CALL_LOG"), line <> "\n", [:append])

  def extract(path, config \\ nil) do
    log("extract #{path}" <> if(config, do: " #{inspect(config)}", else: ""))
    registered = :persistent_term.get(:registered, false)
    if registered and path == "image.png", do: "stub text", else: "plain text"
  end

  def register_backend(pid, "test-backend") when is_pid(pid) do
    :persistent_term.put(:registered, true)
    log("register")
    :ok
  end

  def unregister_backend(name) do
    :persistent_term.put(:registered, false)
    log("unregister #{name}")
    :ok
  end
end

Code.require_file("contract_test.exs")
%{total: total, failures: 0} = ExUnit.run()
1 = total
"#;

fn run_elixir(test: &str) -> Option<Vec<String>> {
    if !available("elixir", "--version") {
        return None;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    write(directory.path(), "contract_test.exs", test);
    write(directory.path(), "probe.exs", ELIXIR_STAND_IN);
    let mut command = Command::new(program("elixir"));
    command.arg("probe.exs");
    Some(run(command, directory.path(), test))
}

const R_STAND_IN: &str = r#"
log_call <- function(line) cat(line, "\n", sep = "", file = Sys.getenv("CALL_LOG"), append = TRUE)
state <- new.env()
state$registered <- FALSE
state$tests <- 0
test_that <- function(name, code) {
  code
  state$tests <- state$tests + 1
}
expect_equal <- function(actual, expected) stopifnot(identical(actual, expected))
expect_true <- function(value) stopifnot(isTRUE(value))
extract <- function(path, config = NULL) {
  log_call(paste(c("extract", path, unlist(config)), collapse = " "))
  if (state$registered && path == "image.png") "stub text" else "plain text"
}
register_backend <- function(backend) {
  stopifnot(identical(backend$name, "test-backend"))
  state$registered <- TRUE
  log_call("register")
}
unregister_backend <- function(name) {
  state$registered <- FALSE
  log_call(paste("unregister", name))
}
source("test_contract.R")
stopifnot(state$tests == 1)
"#;

fn run_r(test: &str) -> Option<Vec<String>> {
    if !available("Rscript", "--version") {
        return None;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    write(directory.path(), "test_contract.R", test);
    write(directory.path(), "probe.R", R_STAND_IN);
    let mut command = Command::new("Rscript");
    command.arg("probe.R");
    Some(run(command, directory.path(), test))
}

const GLEAM_STAND_IN: &[(&str, &str)] = &[
    (
        "gleam.toml",
        "name = \"probe\"\nversion = \"1.0.0\"\ntarget = \"erlang\"\n",
    ),
    ("src/gleam/option.gleam", "pub type Option(a) {\n  Some(a)\n  None\n}\n"),
    ("src/gleeunit.gleam", "pub fn main() {\n  Nil\n}\n"),
    (
        "src/gleeunit/should.gleam",
        r#"pub fn equal(actual: a, expected: a) {
  let assert True = actual == expected
  Nil
}

pub fn be_ok(result: Result(a, e)) {
  let assert Ok(value) = result
  value
}
"#,
    ),
    ("src/e2e_gleam.gleam", "pub fn start_app() {\n  Nil\n}\n"),
    (
        "src/sample.gleam",
        r#"@external(erlang, "sample_ffi", "extract")
pub fn extract(path: String) -> Result(String, String)

@external(erlang, "sample_ffi", "extract_with")
pub fn extract_with(path: String, config: String) -> Result(String, String)

pub fn config_from_json(json: String) -> String {
  json
}

@external(erlang, "sample_ffi", "register_backend")
pub fn register_backend(name: String) -> Result(Nil, String)

@external(erlang, "sample_ffi", "unregister_backend")
pub fn unregister_backend(name: String) -> Result(Nil, String)
"#,
    ),
    (
        "src/sample_ffi.erl",
        r#"-module(sample_ffi).
-export([extract/1, extract_with/2, register_backend/1, unregister_backend/1]).

log(Line) -> ok = file:write_file(os:getenv("CALL_LOG"), [Line, $\n], [append]).

extract(Path) ->
    log(["extract ", Path]),
    case persistent_term:get(registered, false) andalso Path =:= <<"image.png">> of
        true -> {ok, <<"stub text">>};
        false -> {ok, <<"plain text">>}
    end.

extract_with(Path, Config) ->
    log(["extract ", Path, " ", Config]),
    {ok, <<"plain text">>}.

register_backend(_Name) ->
    persistent_term:put(registered, true),
    log("register"),
    {ok, nil}.

unregister_backend(Name) ->
    persistent_term:put(registered, false),
    log(["unregister ", Name]),
    {ok, nil}.
"#,
    ),
];

fn run_gleam(test: &str, function: &str) -> Option<Vec<String>> {
    if !available("gleam", "--version") {
        return None;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    for (path, content) in GLEAM_STAND_IN {
        write(directory.path(), path, content);
    }
    write(directory.path(), "test/contract_test.gleam", test);
    write(
        directory.path(),
        "test/probe_test.gleam",
        &format!("import contract_test\n\npub fn main() {{\n  contract_test.{function}()\n}}\n"),
    );
    let mut command = Command::new("gleam");
    command.arg("test");
    Some(run(command, directory.path(), test))
}

const CLI_STAND_IN: &str = r#"#!/bin/sh
echo "$*" >>"$CALL_LOG"
case "$1" in
register_backend) touch registered ;;
unregister_backend) rm registered ;;
extract)
  if [ -f registered ] && [ "$3" = image.png ]; then
    echo '{"content":"stub text"}'
  else
    echo '{"content":"plain text"}'
  fi
  ;;
*) exit 2 ;;
esac
"#;

fn run_bats(test: &str) -> Option<Vec<String>> {
    if !available("bats", "--version") || !available("jq", "--version") {
        return None;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    write(directory.path(), "test_contract.bats", test);
    write(
        directory.path(),
        "lib/xberg-bats/load.bash",
        include_str!("lib/xberg-bats/load.bash"),
    );
    write(directory.path(), "bin/sample", CLI_STAND_IN);
    let mut command = Command::new("sh");
    command.args([
        "-c",
        "chmod +x bin/sample && PATH=\"$PWD/bin:$PATH\" BATS_LIB_PATH=\"$PWD/lib\" bats test_contract.bats",
    ]);
    Some(run(command, directory.path(), test))
}

fn test_file(language: &str, template: &str) -> String {
    let test = generate(language, &fixture(template, language));
    test.unwrap_or_else(|| panic!("{language}: the fixture was left out"))
}

/// Two identical `extract` calls that both carry the config.
fn assert_repeated(language: &str, calls: &[String]) {
    assert_eq!(calls.len(), 2, "{language}: {calls:?}");
    assert_eq!(calls[0], calls[1], "{language}: {calls:?}");
    assert!(calls[0].contains("markdown"), "{language}: {calls:?}");
}

const SEQUENCE: &[&str] = &[
    "extract plain.txt",
    "register",
    "extract image.png",
    "unregister test-backend",
    "extract plain.txt",
];

#[test]
fn elixir_repeats_with_one_config_value() {
    let test = test_file("elixir", REPEAT);
    assert_eq!(test.matches("markdown").count(), 1, "{test}");
    if let Some(calls) = run_elixir(&test) {
        assert_repeated("elixir", &calls);
    }
}

#[test]
fn elixir_runs_the_follow_up_calls_before_the_teardown() {
    let test = test_file("elixir", FOLLOW_UP);
    if let Some(calls) = run_elixir(&test) {
        let teardown: &[&str] = &["unregister test-backend"];
        assert_eq!(calls, [SEQUENCE, teardown].concat(), "{test}");
    }
}

#[test]
fn r_repeats_with_one_config_object() {
    let test = test_file("r", REPEAT);
    assert_eq!(test.matches("markdown").count(), 1, "{test}");
    if let Some(calls) = run_r(&test) {
        assert_repeated("r", &calls);
    }
}

#[test]
fn r_runs_the_follow_up_calls_before_the_teardown() {
    let test = test_file("r", FOLLOW_UP);
    if let Some(calls) = run_r(&test) {
        let teardown: &[&str] = &["unregister test-backend"];
        assert_eq!(calls, [SEQUENCE, teardown].concat(), "{test}");
    }
}

#[test]
fn gleam_repeats_with_one_config_value() {
    let test = test_file("gleam", REPEAT).replace("sample.extract(", "sample.extract_with(");
    assert_eq!(test.matches("markdown").count(), 1, "{test}");
    if let Some(calls) = run_gleam(&test, "reuses_config_test") {
        assert_repeated("gleam", &calls);
    }
}

#[test]
fn gleam_runs_the_follow_up_calls_in_order() {
    let test = test_file("gleam", FOLLOW_UP);
    if let Some(calls) = run_gleam(&test, "drives_backend_test") {
        assert_eq!(calls, SEQUENCE, "{test}");
    }
}

#[test]
fn brew_repeats_the_identical_command() {
    let test = test_file("brew", REPEAT);
    if let Some(calls) = run_bats(&test) {
        assert_repeated("brew", &calls);
    }
}

#[test]
fn brew_runs_the_follow_up_commands_in_order() {
    let test = test_file("brew", FOLLOW_UP);
    if let Some(calls) = run_bats(&test) {
        let expected = [
            "extract --path plain.txt",
            "register_backend --name test-backend",
            "extract --path image.png",
            "unregister_backend --name test-backend",
            "extract --path plain.txt",
        ];
        assert_eq!(calls, expected, "{test}");
    }
}

/// An assertion only a follow-up step makes must still fail the test.
#[test]
fn a_wrong_expectation_in_a_step_fails() {
    let template = FOLLOW_UP.replace("ASSERT_STUB", r#"{"type":"equals",FIELD"value":"something else"}"#);
    for language in ["elixir", "r", "gleam", "brew"] {
        let field = if language == "brew" {
            r#""field":"content","#
        } else {
            ""
        };
        let test = test_file(language, &template.replace("FIELD", field));
        let outcome = std::panic::catch_unwind(|| match language {
            "elixir" => run_elixir(&test),
            "r" => run_r(&test),
            "gleam" => run_gleam(&test, "drives_backend_test"),
            _ => run_bats(&test),
        });
        match outcome {
            // The failure has to be the wrong expectation, not a broken stand-in.
            Err(panic) => {
                let message = panic.downcast_ref::<String>().map_or("", String::as_str);
                let report = message.split("# This file is auto-generated").next().unwrap_or("");
                let marker = match language {
                    "elixir" => "something else",
                    "r" => "identical(actual, expected)",
                    "gleam" => "something else",
                    _ => "not ok",
                };
                assert!(report.contains(marker), "{language}: {message}");
            }
            Ok(ran) => assert!(ran.is_none(), "{language}: the generated test passed:\n{test}"),
        }
    }
}

/// Each CLI command is its own process and Gleam has no backend stub emitter, so neither can
/// hold a backend for a later call.
#[test]
fn an_in_process_backend_stays_left_out_where_it_cannot_be_kept() {
    for language in ["brew", "gleam"] {
        let fixture_json = fixture(FOLLOW_UP, language).replace(NAME, BACKEND);
        let fixture: alef::e2e::fixture::Fixture = serde_json::from_str(&fixture_json).expect("fixture");
        let mut e2e: alef::e2e::config::E2eConfig = Default::default();
        e2e.call.function = "extract".into();
        e2e.calls = toml::from_str(
            r#"
[extract]
function = "extract"
[register_backend]
function = "register_backend"
args = [{ name = "backend", field = "input.backend", type = "test_backend", trait_name = "Backend" }]
[unregister_backend]
function = "unregister_backend"
"#,
        )
        .expect("calls");
        let decision = alef::e2e::codegen::fixture_inclusion(&fixture, language, &e2e);
        assert_eq!(
            decision,
            alef::e2e::codegen::InclusionDecision::Exclude(
                "an in-process test backend cannot be rendered for this language"
            ),
        );
    }
}
