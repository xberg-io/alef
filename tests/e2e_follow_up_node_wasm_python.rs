//! Node, WASM and Python render a fixture's `follow_up` calls (#1264): after the main call and its
//! assertions, each step runs in a scope of its own, before the main call's stub is torn down. The
//! generated tests are run by `python3` and `node`, and type-checked by `tsc`, against stand-ins for
//! the binding, `pytest` and `vitest`.

use std::path::Path;
use std::process::Command;

use alef::core::backend::GeneratedFile;
use alef::core::config::NewAlefConfig;

const TARGETS: [&str; 3] = ["python", "node", "wasm"];

/// Only the steps assert anything: the main call returns nothing.
const REGISTRY: &str = r#"{"id":"drives_backend","description":"the registered backend is called",
  "call":"register_backend","input":{"name":"test-backend"},
  "follow_up":[
    {"call":"extract","input":{"path":"image.png"},
     "assertions":[{"type":"equals","value":"stub text"}]},
    {"call":"unregister_backend","input":{"name":"test-backend"},
     "assertions":[{"type":"not_error"}]},
    {"call":"extract","input":{"path":"plain.txt"},
     "assertions":[{"type":"equals","value":"plain text"}]}
  ]}"#;

/// A synchronous main call with its own assertion, followed by an asynchronous call with other
/// arguments.
const MIXED: &str = r#"{"id":"mixes_calls","description":"a later call is asynchronous",
  "call":"extract","input":{"path":"first.txt"},
  "assertions":[{"type":"equals","value":"plain text"}],
  "follow_up":[
    {"call":"describe_file","input":{"path":"second.txt","detail":"long"},
     "assertions":[{"type":"equals","value":"second.txt long"}]},
    {"call":"extract","input":{"path":"third.txt"},
     "assertions":[{"type":"equals","value":"plain text"}]}
  ]}"#;

/// The main call registers a test stub, which the generated test unregisters at the end.
const STUBBED: &str = r#"{"id":"register_ocr_backend","description":"the stub is driven",
  "call":"register_ocr_backend","input":{"backend":{"type":"test-backend"}},
  "follow_up":[
    {"call":"extract","input":{"path":"image.png"},
     "assertions":[{"type":"equals","value":"stub text"}]}
  ]}"#;

/// A later call is expected to fail; the call after it still runs.
const FAILING_STEP: &str = r#"{"id":"rejects_later","description":"a later call fails",
  "call":"extract","input":{"path":"first.txt"},
  "follow_up":[
    {"call":"extract","input":{"path":"missing"},"assertions":[{"type":"error"}]},
    {"call":"extract","input":{"path":"third.txt"},
     "assertions":[{"type":"equals","value":"plain text"}]}
  ]}"#;

fn generate(language: &str, fixture: &str, extra_config: &str) -> Vec<GeneratedFile> {
    let (files, error) = try_generate(&[language], fixture, extra_config);
    assert!(error.is_none(), "{language}: {error:?}");
    files
}

/// Generate `languages`, keeping the error of any backend that refused.
fn try_generate(languages: &[&str], fixture: &str, extra_config: &str) -> (Vec<GeneratedFile>, Option<String>) {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("drive.json"), fixture).expect("fixture");
    let call = |name: &str, args: &[&str], extra: &str| {
        let mut table =
            format!("\n[crates.e2e.calls.{name}]\nfunction = \"{name}\"\nresult_var = \"result\"\n{extra}\n");
        for argument in args {
            table.push_str(&format!(
                "[[crates.e2e.calls.{name}.args]]\nname = \"{argument}\"\nfield = \"input.{argument}\"\ntype = \"string\"\n"
            ));
        }
        table
    };
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "OcrBackend"
super_trait = "Plugin"
register_fn = "register_ocr_backend"
unregister_fn = "unregister_ocr_backend"

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.packages.node]
name = "sample"
[crates.e2e.packages.wasm]
name = "sample"

[crates.e2e.call]
function = "extract"
module = "sample"
{}{}{}{}
[crates.e2e.calls.register_ocr_backend]
function = "register_ocr_backend"
returns_void = true
[[crates.e2e.calls.register_ocr_backend.args]]
name = "backend"
field = "input.backend"
type = "test_backend"
trait = "OcrBackend"
{extra_config}"#,
        languages.join("\", \""),
        call("register_backend", &["name"], "returns_void = true"),
        call("unregister_backend", &["name"], "returns_void = true"),
        call("extract", &["path"], "result_is_simple = true"),
        call(
            "describe_file",
            &["path", "detail"],
            "result_is_simple = true\nasync = true"
        ),
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let languages: Vec<String> = languages.iter().map(ToString::to_string).collect();
    let (files, error) =
        alef::e2e::generate_e2e(&resolved, &e2e, Some(&languages), &[], &[], &[], &[]).expect("generation succeeds");
    (files, error.map(|error| format!("{error:#}")))
}

fn test_source<'a>(files: &'a [GeneratedFile], language: &str) -> &'a str {
    let name = if language == "python" {
        "test_contract.py"
    } else {
        "contract.test.ts"
    };
    &files
        .iter()
        .find(|file| file.path.ends_with(name))
        .unwrap_or_else(|| panic!("{language}: no {name}"))
        .content
}

/// npm installs `tsc` as a batch file on Windows, which `Command` finds only by its full name. ~keep
fn program(tool: &str) -> &str {
    if cfg!(windows) && tool == "tsc" {
        "tsc.cmd"
    } else {
        tool
    }
}

/// Whether `tool` runs; a missing tool fails the test only when `required` is set.
fn available(tool: &str, required: &str) -> bool {
    let found = Command::new(program(tool))
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success());
    assert!(
        found || std::env::var_os(required).is_none(),
        "{required} is set but {tool} is unavailable"
    );
    found
}

fn write(directory: &Path, path: &str, content: &str) {
    let path = directory.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

fn run(directory: &Path, tool: &str, arguments: &[&str], source: &str) -> String {
    let output = Command::new(program(tool))
        .args(arguments)
        .current_dir(directory)
        .output()
        .unwrap_or_else(|error| panic!("run {tool}: {error}"));
    assert!(
        output.status.success(),
        "{}{}\n{source}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

const PYTHON_BINDING: &str = r#"calls = []
registered = set()

def register_backend(name):
    calls.append("register")
    registered.add(name)

def unregister_backend(name):
    calls.append("unregister")
    registered.discard(name)

def register_ocr_backend(backend):
    calls.append("register")
    registered.add(backend.name())

def unregister_ocr_backend(name):
    calls.append("teardown")
    registered.discard(name)

def extract(path):
    calls.append("extract")
    if path == "missing":
        raise ValueError(path)
    return "stub text" if registered else "plain text"

async def describe_file(path, detail):
    calls.append("describe")
    return f"{path} {detail}"
"#;

const PYTHON_PYTEST: &str = r#"class mark:
    @staticmethod
    def asyncio(function):
        return function

class raises:
    def __init__(self, expected):
        self.expected = expected

    def __enter__(self):
        return self

    def __exit__(self, kind, value, traceback):
        assert kind is not None, "nothing was raised"
        self.value = value
        return issubclass(kind, self.expected)
"#;

/// The calls the generated Python test `name` makes, in order.
fn run_python(source: &str, name: &str) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    write(directory.path(), "sample.py", PYTHON_BINDING);
    write(directory.path(), "pytest.py", PYTHON_PYTEST);
    write(directory.path(), "test_contract.py", source);
    let probe = format!(
        "import asyncio, inspect, sample, test_contract\n\
         outcome = test_contract.{name}()\n\
         if inspect.iscoroutine(outcome):\n    asyncio.run(outcome)\n\
         print(' '.join(sample.calls))\n"
    );
    write(directory.path(), "probe.py", &probe);
    run(directory.path(), "python3", &["probe.py"], source)
}

const JS_BINDING: &str = r#"export const calls = [];
const registered = new Set();
export function registerBackend(name) { calls.push("register"); registered.add(name); }
export function unregisterBackend(name) { calls.push("unregister"); registered.delete(name); }
export function registerOcrBackend(backend) { calls.push("register"); registered.add(backend.name()); }
export function unregisterOcrBackend(name) { calls.push("teardown"); registered.delete(name); }
export function extract(path) { calls.push("extract"); if (path === "missing") throw new Error(path); return registered.size ? "stub text" : "plain text"; }
export async function describeFile(path, detail) { calls.push("describe"); return `${path} ${detail}`; }
"#;

const JS_BINDING_TYPES: &str = r#"export declare const calls: string[];
export declare function registerBackend(name: string): void;
export declare function unregisterBackend(name: string): void;
export declare function registerOcrBackend(backend: { name(): string }): void;
export declare function unregisterOcrBackend(name: string): void;
export declare function extract(path: string): string;
export declare function describeFile(path: string, detail: string): Promise<string>;
"#;

const VITEST: &str = r#"import assert from "node:assert/strict";
export const cases = [];
export function describe(_name, body) { body(); }
export function it(_name, body) { cases.push(body); }
it.skip = () => {};
export function expect(actual) {
  return {
    toBe: (expected) => assert.equal(actual, expected),
    toEqual: (expected) => assert.deepEqual(actual, expected),
    toBeDefined: () => assert.notEqual(actual, undefined),
    not: { toThrow: () => actual() },
    resolves: { not: { toThrow: async () => { await actual; } } },
    rejects: { toThrow: () => assert.rejects(actual) },
  };
}
"#;

const VITEST_TYPES: &str = r#"export declare function describe(name: string, body: () => void): void;
export declare function it(name: string, body: () => void | Promise<void>, timeout?: number): void;
export declare function expect(actual: unknown): any;
"#;

/// A directory holding the generated suite and stand-ins for the binding and `vitest`.
fn javascript_project(source: &str) -> tempfile::TempDir {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    write(root, "package.json", r#"{"type":"module"}"#);
    for (package, code, types) in [
        ("sample", JS_BINDING, JS_BINDING_TYPES),
        ("vitest", VITEST, VITEST_TYPES),
    ] {
        write(
            root,
            &format!("node_modules/{package}/package.json"),
            r#"{"type":"module","exports":{".":{"types":"./index.d.ts","default":"./index.js"}}}"#,
        );
        write(root, &format!("node_modules/{package}/index.js"), code);
        write(root, &format!("node_modules/{package}/index.d.ts"), types);
    }
    write(root, "contract.test.ts", source);
    directory
}

/// The calls the generated JavaScript suite makes, in order.
fn run_javascript(source: &str) -> String {
    let directory = javascript_project(source);
    write(
        directory.path(),
        "probe.mjs",
        r#"import { cases } from "vitest";
import { calls } from "sample";
await import("./contract.test.ts");
for (const run of cases) await run();
console.log(calls.join(" "));
"#,
    );
    run(
        directory.path(),
        "node",
        &["--experimental-strip-types", "--no-warnings", "probe.mjs"],
        source,
    )
}

fn type_check(source: &str) {
    if !available("tsc", "ALEF_REQUIRE_TSC") {
        return;
    }
    let directory = javascript_project(source);
    // The Node surface the generated file's shared helpers name.
    write(
        directory.path(),
        "globals.d.ts",
        "declare const process: { env: Record<string, string | undefined> };\ndeclare module \"zlib\";\n",
    );
    run(
        directory.path(),
        "tsc",
        &[
            "--noEmit",
            "--strict",
            "--target",
            "es2022",
            "--module",
            "nodenext",
            "--skipLibCheck",
            "contract.test.ts",
            "globals.d.ts",
        ],
        source,
    );
}

fn assert_runs(fixture: &str, python_test: &str, expected: &str) {
    for language in TARGETS {
        let files = generate(language, fixture, "");
        let source = test_source(&files, language);
        if language == "python" {
            if available("python3", "ALEF_REQUIRE_PYTHON") {
                assert_eq!(run_python(source, python_test), expected, "{language}\n{source}");
            }
            continue;
        }
        type_check(source);
        if available("node", "ALEF_REQUIRE_NODE") {
            assert_eq!(run_javascript(source), expected, "{language}\n{source}");
        }
    }
}

#[test]
fn follow_up_calls_run_in_order_when_only_they_assert() {
    assert_runs(REGISTRY, "test_drives_backend", "register extract unregister extract");
}

#[test]
fn an_asynchronous_follow_up_of_a_synchronous_call_is_awaited() {
    assert_runs(MIXED, "test_mixes_calls", "extract describe extract");
}

#[test]
fn follow_up_calls_run_before_the_stub_is_torn_down() {
    assert_runs(STUBBED, "test_register_ocr_backend", "register extract teardown");
}

#[test]
fn a_follow_up_call_can_expect_an_error() {
    assert_runs(FAILING_STEP, "test_rejects_later", "extract extract extract");
}

#[test]
fn follow_up_calls_of_a_mock_server_fixture_stay_on_the_mock_server() {
    let fixture = MIXED.replace(
        r#""call":"extract","input":{"path":"first.txt"},"#,
        r#""call":"extract","input":{"path":"first.txt"},"mock_response":{"status":200,"body":{}},"#,
    );
    let client = "[crates.e2e.call.overrides.python]\nclient_factory = \"create_client\"\n\
                  [crates.e2e.call.overrides.node]\nclient_factory = \"createClient\"\n\
                  [crates.e2e.call.overrides.wasm]\nclient_factory = \"createClient\"\n";
    for language in TARGETS {
        let files = generate(language, &fixture, client);
        let source = test_source(&files, language);
        // One client for the main call and one for each of its two steps.
        assert_eq!(source.matches("client = ").count(), 3, "{language}\n{source}");
        assert_eq!(
            source.matches("fixtures/mixes_calls").count(),
            3,
            "{language}\n{source}"
        );
    }
}

#[test]
fn a_failing_follow_up_assertion_fails_the_generated_test() {
    let fixture = REGISTRY.replace("plain text", "something else");
    if available("python3", "ALEF_REQUIRE_PYTHON") {
        let files = generate("python", &fixture, "");
        let source = test_source(&files, "python");
        assert!(std::panic::catch_unwind(|| run_python(source, "test_drives_backend")).is_err());
    }
    if available("node", "ALEF_REQUIRE_NODE") {
        for language in ["node", "wasm"] {
            let files = generate(language, &fixture, "");
            let source = test_source(&files, language);
            assert!(
                std::panic::catch_unwind(|| run_javascript(source)).is_err(),
                "{language}"
            );
        }
    }
}

#[test]
fn a_follow_up_call_that_skips_a_language_leaves_the_fixture_out() {
    let extra = "[crates.e2e.calls.absent]\nfunction = \"absent\"\nskip_languages = [\"python\", \"node\", \"wasm\"]\n";
    let fixture = REGISTRY.replace(r#""call":"unregister_backend""#, r#""call":"absent""#);
    for language in TARGETS {
        let rendered = generate(language, &fixture, extra)
            .iter()
            .any(|file| file.content.contains("extract("));
        assert!(!rendered, "{language}");
    }
}

/// A backend a step registers stays registered for the later steps: its teardown runs at the end of
/// the test, not when the step's own function returns.
#[test]
fn a_step_does_not_unregister_the_backend_it_registered() {
    let fixture = r#"{"id":"drives_backend","description":"registers in a step","call":"extract",
      "input":{"path":"a.txt"},
      "follow_up":[
        {"call":"register_ocr_backend","input":{"backend":{}}},
        {"call":"extract","input":{"path":"b.txt"},"assertions":[{"type":"equals","value":"stub text"}]}]}"#;
    for (language, second_step, teardown) in [
        ("java", "testDrivesBackendThen2();", "unregisterOcrBackend("),
        ("python", "follow_up_2()", "unregister_ocr_backend("),
    ] {
        let files = generate(language, fixture, "");
        let test = files
            .iter()
            .find(|file| file.content.to_lowercase().replace('_', "").contains("drivesbackend"))
            .unwrap_or_else(|| panic!("{language}: {:?}", files.iter().map(|f| &f.path).collect::<Vec<_>>()));
        let at = |needle: &str| {
            test.content
                .rfind(needle)
                .unwrap_or_else(|| panic!("{needle}: {}", test.content))
        };
        assert!(at(teardown) > at(second_step), "{language}: {}", test.content);
    }
}

/// The main call registers a test stub and is expected to fail.
const FAILING_REGISTRATION: &str = r#"{"id":"register_ocr_backend","description":"registration is refused",
  "call":"register_ocr_backend","input":{"backend":{"type":"test-backend"}},
  "assertions":[{"type":"error"}]}"#;

#[test]
fn an_expected_failure_still_unregisters_the_stub_in_finally() {
    for language in ["node", "wasm"] {
        let files = generate(language, FAILING_REGISTRATION, "");
        let source = test_source(&files, language);
        let finally = source
            .find("} finally {")
            .unwrap_or_else(|| panic!("{language}\n{source}"));
        assert!(
            source[finally..].contains("unregisterOcrBackend("),
            "{language}\n{source}"
        );
        assert!(source[..finally].contains("rejects"), "{language}\n{source}");
    }
}

/// The WASM package does not export an excluded function, so its cleanup cannot be emitted.
/// Only the WASM backend fails: the others still generate.
#[test]
fn an_excluded_unregister_function_fails_only_the_wasm_backend() {
    let exclude = "[crates.wasm]\nexclude_functions = [\"unregister_ocr_backend\"]";
    let (files, error) = try_generate(&["node", "wasm"], STUBBED, exclude);
    let error = error.expect("wasm refuses the fixture");
    assert!(
        error.contains("`unregister_ocr_backend` is listed in `[crates.wasm] exclude_functions`"),
        "{error}"
    );
    assert!(error.contains("fixture `register_ocr_backend`"), "{error}");
    let node = files
        .iter()
        .find(|file| file.path.starts_with("e2e/node") && file.path.ends_with("contract.test.ts"))
        .expect("node suite");
    assert!(node.content.contains("unregisterOcrBackend("), "{}", node.content);
}
