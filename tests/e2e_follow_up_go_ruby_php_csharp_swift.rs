//! A fixture's `follow_up` calls (#1264) in the Go, Ruby, PHP, C# and Swift suites. The
//! generated tests are compiled and run against stand-ins for the binding and, where the real one
//! would need a download, the test framework. A missing toolchain skips the run unless the
//! `ALEF_REQUIRE_<LANGUAGE>` variable of that language is set.

use std::path::Path;
use std::process::Command;

use alef::core::backend::GeneratedFile;
use alef::core::config::NewAlefConfig;
use alef::core::ir::{MethodDef, TypeDef, TypeRef};

/// The registry call sequence of the issue: register, call through it, unregister, call again.
const DRIVE: &str = r#"{"id":"drives_backend","description":"the registered backend is called",
  "call":"register_backend","input":{"name":"test-backend"},
  "follow_up":[
    {"call":"extract","input":{"path":"image.png"},
     "assertions":[{"type":"equals","field":"result","value":"stub text"}]},
    {"call":"extract","input":{"path":"missing.txt"},"assertions":[{"type":"error"}]},
    {"call":"unregister_backend","input":{"name":"test-backend"},"assertions":[{"type":"not_error"}]},
    {"call":"extract_later","input":{"path":"plain.txt"},
     "assertions":[{"type":"equals","field":"result","value":"plain text"}]}
  ]}"#;

/// The same, with the generated stub as the backend and a second registration in a step.
const STUB: &str = r#"{"id":"drives_stub","description":"the stub stays registered between steps",
  "call":"register_stub","input":{"name":"test-backend","backend":"stub"},
  "follow_up":[
    {"call":"unregister_backend","input":{"name":"test-backend"}},
    {"call":"register_stub","input":{"name":"second-backend","backend":"stub"}},
    {"call":"extract","input":{"path":"image.png"},
     "assertions":[{"type":"equals","field":"result","value":"stub text"}]}
  ]}"#;

fn generate(language: &str, fixture: &str) -> Vec<GeneratedFile> {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("drive.json"), fixture).expect("fixture");
    let call = |name: &str, function: &str, argument: &str, argument_type: &str, extra: &str| {
        format!(
            r#"
[crates.e2e.calls.{name}]
function = "{function}"
result_var = "result"
{extra}
[[crates.e2e.calls.{name}.args]]
name = "{argument}"
field = "input.{argument}"
type = "{argument_type}"
{}"#,
            if argument_type == "test_backend" {
                "trait_name = \"Backend\""
            } else {
                ""
            }
        )
    };
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.go]
module = "example.com/sample"

[[crates.trait_bridges]]
trait_name = "Backend"
register_fn = "register_backend"
unregister_fn = "unregister_backend"

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.call]
function = "extract"
module = "sample"
{}{}{}{}{}"#,
        call(
            "register_backend",
            "register_backend",
            "name",
            "string",
            "returns_void = true"
        ),
        call(
            "register_stub",
            "register_backend",
            "backend",
            "test_backend",
            "returns_void = true"
        ),
        call(
            "unregister_backend",
            "unregister_backend",
            "name",
            "string",
            "returns_void = true"
        ),
        call(
            "extract",
            "extract",
            "path",
            "string",
            "result_is_simple = true\nreturns_result = true"
        ),
        call(
            "extract_later",
            "extract_later",
            "path",
            "string",
            "result_is_simple = true\nreturns_result = true\nasync = true"
        ),
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let backend = TypeDef {
        name: "Backend".to_string(),
        rust_path: "sample::Backend".to_string(),
        is_trait: true,
        methods: vec![MethodDef {
            name: "process".to_string(),
            return_type: TypeRef::String,
            ..MethodDef::default()
        }],
        ..TypeDef::default()
    };
    let (files, error) = alef::e2e::generate_e2e(
        &resolved,
        &e2e,
        Some(&[language.to_string()]),
        &[backend],
        &[],
        &[],
        &[],
    )
    .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    files
}

/// What each stand-in binding logs for [`DRIVE`] and [`STUB`], teardown included.
const DRIVE_CALLS: &str = "register test-backend;extract image.png;extract missing.txt;unregister test-backend;\
                           extract_later plain.txt;";
const STUB_CALLS: &str = "register stub;unregister test-backend;register stub;extract image.png;";
const STUB_TEARDOWN: &str = "unregister test-backend;unregister second-backend;";

fn test_file(language: &str, fixture: &str, name: &str) -> GeneratedFile {
    generate(language, fixture)
        .into_iter()
        .find(|file| file.path.ends_with(name))
        .unwrap_or_else(|| panic!("{language}: no {name}"))
}

/// Whether to run a toolchain test: `probe` says whether the tool is usable.
fn available(language: &str, program: &str, probe: &[&str]) -> bool {
    let found = Command::new(program)
        .args(probe)
        .output()
        .is_ok_and(|output| output.status.success());
    let required = format!("ALEF_REQUIRE_{language}");
    assert!(
        found || std::env::var_os(&required).is_none(),
        "{required} is set but {program} is unavailable"
    );
    found
}

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

fn run(root: &Path, program: &str, args: &[&str], source: &str) -> String {
    let output = Command::new(program)
        .args(args)
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("run {program}: {error}"));
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.status.success(), "{program} {args:?}\n{text}\n{source}");
    text
}

fn calls(root: &Path) -> String {
    std::fs::read_to_string(root.join("calls.log")).expect("the stand-in logged its calls")
}

const GO_BINDING: &str = r#"package sample

import (
	"errors"
	"fmt"
	"os"
)

var registered bool

func record(line string) {
	file, err := os.OpenFile("../calls.log", os.O_APPEND|os.O_CREATE|os.O_WRONLY, 0o600)
	if err != nil {
		panic(err)
	}
	defer file.Close()
	fmt.Fprintf(file, "%s;", line)
}

func RegisterBackend(backend any) error {
	registered = true
	if name, ok := backend.(string); ok {
		record("register " + name)
	} else {
		record("register stub")
	}
	return nil
}

func UnregisterBackend(name string) error {
	registered = false
	record("unregister " + name)
	return nil
}

func extract(call, path string) (string, error) {
	record(call + " " + path)
	if path == "missing.txt" {
		return "", errors.New("missing")
	}
	if registered {
		return "stub text", nil
	}
	return "plain text", nil
}

func Extract(path string) (string, error)      { return extract("extract", path) }
func ExtractLater(path string) (string, error) { return extract("extract_later", path) }
"#;

#[test]
fn go_runs_the_follow_up_calls_in_order() {
    // `t.Cleanup` runs last registered first.
    let stub_calls = format!("{STUB_CALLS}unregister second-backend;unregister test-backend;");
    for (fixture, expected) in [(DRIVE, DRIVE_CALLS), (STUB, stub_calls.as_str())] {
        let test = test_file("go", fixture, "contract_test.go");
        if !available("GO", "go", &["version"]) {
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        write(root, "go.mod", "module example.com/sample\n\ngo 1.23\n");
        write(root, "sample.go", GO_BINDING);
        write(root, "e2e/contract_test.go", &test.content);
        run(root, "go", &["test", "-count=1", "./e2e"], &test.content);
        assert_eq!(calls(root), expected, "{}", test.content);
    }
}

const RUBY_BINDING: &str = r##"module Sample
  @registered = false

  def self.record(line)
    File.write('calls.log', "#{line};", mode: 'a')
  end

  def self.register_backend(backend, name = nil)
    @registered = true
    record(name ? 'register stub' : "register #{backend}")
  end

  def self.unregister_backend(name)
    @registered = false
    record("unregister #{name}")
  end

  def self.extract(path, call = 'extract')
    record("#{call} #{path}")
    raise 'missing' if path == 'missing.txt'

    @registered ? 'stub text' : 'plain text'
  end

  def self.extract_later(path)
    extract(path, 'extract_later')
  end
end
"##;

#[test]
fn ruby_runs_the_follow_up_calls_before_teardown() {
    let stub_calls = format!("{STUB_CALLS}{STUB_TEARDOWN}");
    for (fixture, expected) in [(DRIVE, DRIVE_CALLS), (STUB, stub_calls.as_str())] {
        let test = test_file("ruby", fixture, "contract_spec.rb");
        // CI names the interpreter it installed the gems into; `PATH` may hold another one. ~keep
        let ruby = std::env::var("ALEF_TEST_RUBY_EXECUTABLE").unwrap_or_default();
        let ruby = if ruby.is_empty() { "ruby" } else { &ruby };
        if !available("RUBY", ruby, &["-e", "require 'rspec/core'"]) {
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        write(root, "sample.rb", RUBY_BINDING);
        // The spec only requires `json`; an empty one keeps the run off the host's native gem.
        write(root, "json.rb", "");
        write(root, "contract_spec.rb", &test.content);
        let runner = "require 'rspec/core'; exit RSpec::Core::Runner.run(['contract_spec.rb'])";
        let report = run(root, ruby, &["-I", ".", "-e", runner], &test.content);
        assert!(report.contains("1 example, 0 failures"), "{report}\n{}", test.content);
        assert!(!report.contains("pending"), "{report}\n{}", test.content);
        assert_eq!(calls(root), expected, "{}", test.content);
    }
}

const PHP_STAND_INS: &str = r#"<?php
namespace PHPUnit\Framework {
    class TestCase {
        private function check(bool $passed, string $message): void {
            if (!$passed) { throw new \Error($message); }
        }
        public function assertTrue($value, $message = ''): void { $this->check($value === true, $message); }
        public function assertEquals($expected, $actual, $message = ''): void {
            $this->check($expected === $actual, "$expected != $actual");
        }
        public function assertNotNull($value): void { $this->check($value !== null, 'null'); }
        public function assertInstanceOf($class, $value): void { $this->check($value instanceof $class, $class); }
    }
}
namespace Sample {
    interface Backend { public function process(): string; }
    class Sample {
        private static bool $registered = false;
        private static function record(string $line): void {
            file_put_contents('calls.log', "$line;", FILE_APPEND);
        }
        public static function registerBackend($backend): void {
            self::$registered = true;
            self::record(is_string($backend) ? "register $backend" : 'register stub');
        }
        public static function unregisterBackend(string $name): void {
            self::$registered = false;
            self::record("unregister $name");
        }
        public static function extract(string $path, string $call = 'extract'): string {
            self::record("$call $path");
            if ($path === 'missing.txt') { throw new \Exception('missing'); }
            return self::$registered ? 'stub text' : 'plain text';
        }
        public static function extractLater(string $path): string { return self::extract($path, 'extract_later'); }
    }
}
"#;

#[test]
fn php_runs_the_follow_up_calls_before_teardown() {
    let stub_calls = format!("{STUB_CALLS}{STUB_TEARDOWN}");
    for (fixture, method, expected) in [
        (DRIVE, "test_drives_backend", DRIVE_CALLS),
        (STUB, "test_drives_stub", stub_calls.as_str()),
    ] {
        let test = test_file("php", fixture, "ContractTest.php");
        if !available("PHP", "php", &["--version"]) {
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        write(root, "stand_ins.php", PHP_STAND_INS);
        write(root, "ContractTest.php", &test.content);
        let probe = format!(
            "<?php require 'stand_ins.php'; require 'ContractTest.php'; (new Sample\\E2e\\ContractTest())->{method}();"
        );
        write(root, "probe.php", &probe);
        run(root, "php", &["probe.php"], &test.content);
        assert_eq!(calls(root), expected, "{}", test.content);
    }
}

const CSHARP_PROJECT: &str = r#"<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <OutputType>Exe</OutputType>
    <TargetFramework>net$(BundledNETCoreAppTargetFrameworkVersion)</TargetFramework>
    <EnableDefaultCompileItems>true</EnableDefaultCompileItems>
    <ImplicitUsings>disable</ImplicitUsings>
  </PropertyGroup>
</Project>
"#;

const CSHARP_STAND_INS: &str = r#"using System;
using System.Threading.Tasks;

namespace Xunit
{
    public sealed class FactAttribute : Attribute { public string Skip { get; set; } }

    public static class Assert
    {
        public static void Equal(object expected, object actual)
        {
            if (!Equals(expected, actual)) throw new Exception($"{expected} != {actual}");
        }

        public static void Null(object value)
        {
            if (value != null) throw new Exception($"not null: {value}");
        }

        public static T ThrowsAny<T>(Action action) where T : Exception
        {
            try { action(); }
            catch (T error) { return error; }
            throw new Exception("did not throw");
        }
    }

    public static class Record
    {
        public static Exception Exception(Action action)
        {
            try { action(); return null; }
            catch (Exception error) { return error; }
        }
    }
}

namespace Sample
{
    public class SampleException : Exception { public SampleException(string message) : base(message) { } }

    public interface IBackend { string Process { get; } }

    public static class BackendBridge
    {
        public static void Register(IBackend backend) => SampleConverter.Add("stub");
    }

    public static class SampleConverter
    {
        private static bool registered;

        private static void Log(string line) => System.IO.File.AppendAllText("calls.log", line + ";");

        public static void Add(string name) { registered = true; Log($"register {name}"); }

        public static void RegisterBackend(string name) => Add(name);

        public static void UnregisterBackend(string name) { registered = false; Log($"unregister {name}"); }

        private static string Read(string call, string path)
        {
            Log($"{call} {path}");
            if (path == "missing.txt") throw new SampleException("missing");
            return registered ? "stub text" : "plain text";
        }

        public static string Extract(string path) => Read("extract", path);

        public static async Task<string> ExtractLaterAsync(string path)
        {
            await Task.Yield();
            return Read("extract_later", path);
        }
    }
}
"#;

#[test]
fn csharp_runs_the_follow_up_calls_before_teardown() {
    let stub_calls = format!("{STUB_CALLS}{STUB_TEARDOWN}");
    for (fixture, method, expected) in [
        (DRIVE, "Test_DrivesBackend", DRIVE_CALLS),
        (STUB, "Test_DrivesStub", stub_calls.as_str()),
    ] {
        let test = test_file("csharp", fixture, "ContractTests.cs");
        if !available("DOTNET", "dotnet", &["--version"]) {
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        write(root, "Probe.csproj", CSHARP_PROJECT);
        write(root, "StandIns.cs", CSHARP_STAND_INS);
        write(root, "ContractTests.cs", &test.content);
        let probe = format!(
            "var result = typeof(Sample.ContractTests).GetMethod(\"{method}\")\
             .Invoke(new Sample.ContractTests(), null);\n\
             if (result is System.Threading.Tasks.Task task) await task;\n"
        );
        write(root, "Program.cs", &probe);
        run(root, "dotnet", &["run"], &test.content);
        assert_eq!(calls(root), expected, "{}", test.content);
    }
}

const SWIFT_PACKAGE: &str = r#"// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "Probe",
    platforms: [.macOS(.v13)],
    targets: [
        .target(name: "XCTest"),
        .target(name: "RustBridge"),
        .target(name: "Sample"),
        .executableTarget(name: "Probe", dependencies: ["XCTest", "RustBridge", "Sample"]),
    ]
)
"#;

const SWIFT_XCTEST: &str = r#"import Foundation

open class XCTestCase {
    public init() {}
    open class func setUp() {}
}

public func XCTFail(_ message: String = "") { fatalError(message) }

public func XCTAssertEqual<T: Equatable>(_ actual: T, _ expected: T) {
    if actual != expected { fatalError("\(actual) != \(expected)") }
}

public func XCTAssertNoThrow<T>(_ expression: @autoclosure () throws -> T) {
    do { _ = try expression() } catch { fatalError("threw \(error)") }
}
"#;

const SWIFT_BINDING: &str = r#"import Foundation

public protocol SwiftBackendBridge {
    func process() -> String
}

nonisolated(unsafe) private var registered = false

private func record(_ line: String) {
    let log = URL(fileURLWithPath: "calls.log")
    let earlier = (try? String(contentsOf: log, encoding: .utf8)) ?? ""
    try! (earlier + line + ";").write(to: log, atomically: true, encoding: .utf8)
}

private func add(_ name: String) {
    registered = true
    record("register \(name)")
}

public func registerBackend(_ name: String) throws { add(name) }
public func registerBackend(_ backend: SwiftBackendBridge) throws { add("stub") }
public func unregisterBackend(name: String) throws {
    registered = false
    record("unregister \(name)")
}
public func unregisterBackend(_ name: String) throws { try unregisterBackend(name: name) }

public struct Missing: Error {}

private func read(_ call: String, _ path: String) throws -> String {
    record("\(call) \(path)")
    if path == "missing.txt" { throw Missing() }
    return registered ? "stub text" : "plain text"
}

public func extract(path: String) throws -> String { try read("extract", path) }
public func extractLater(path: String) async throws -> String { try read("extract_later", path) }
"#;

#[test]
fn swift_runs_the_follow_up_calls_before_teardown() {
    let stub_calls = format!("{STUB_CALLS}{STUB_TEARDOWN}");
    for (fixture, call, expected) in [
        (DRIVE, "try await ContractTests().testDrivesBackend()", DRIVE_CALLS),
        (STUB, "try ContractTests().testDrivesStub()", stub_calls.as_str()),
    ] {
        let test = test_file("swift", fixture, "ContractTests.swift");
        // Apple's `swift` matches the installed SDK; a toolchain manager's `swift` may not.
        let (program, prefix): (&str, &[&str]) = if cfg!(target_os = "macos") {
            ("xcrun", &["swift"])
        } else {
            ("swift", &[])
        };
        if !available("SWIFT", program, &[prefix, &["--version"]].concat()) {
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        write(root, "Package.swift", SWIFT_PACKAGE);
        write(root, "Sources/XCTest/XCTest.swift", SWIFT_XCTEST);
        write(
            root,
            "Sources/RustBridge/RustBridge.swift",
            "public enum RustBridgeStandIn {}\n",
        );
        write(root, "Sources/Sample/Sample.swift", SWIFT_BINDING);
        write(root, "Sources/Probe/ContractTests.swift", &test.content);
        write(root, "Sources/Probe/main.swift", &format!("{call}\n"));
        run(root, program, &[prefix, &["run", "Probe"]].concat(), &test.content);
        assert_eq!(calls(root), expected, "{}", test.content);
    }
}

/// A step whose call a language skips would leave half a chain, so the fixture is left out.
#[test]
fn a_fixture_with_a_step_the_language_skips_is_left_out() {
    let fixture: alef::e2e::fixture::Fixture =
        serde_json::from_str(r#"{"id":"chain","description":"d","call":"register","follow_up":[{"call":"skipped"}]}"#)
            .expect("fixture");
    let config: alef::e2e::config::E2eConfig = toml::from_str(
        r#"
fixtures = "fixtures"
output = "e2e"
[call]
function = "extract"
[calls.register]
function = "register"
[calls.skipped]
function = "skipped"
skip_languages = ["go"]
"#,
    )
    .expect("config");
    for (language, included) in [("go", false), ("ruby", true)] {
        let decision = alef::e2e::codegen::fixture_inclusion(&fixture, language, &config);
        assert_eq!(decision.is_included(), included, "{language}");
    }
}
