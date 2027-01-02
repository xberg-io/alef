//! The Swift and Kotlin Android half of `e2e_ocr_stub_native` (#1403): the generated suite of a
//! fixture whose authored OCR stub an extraction call has to reach, compiled and run against
//! stand-ins for the binding and the test framework. It passes when the call asks the backend,
//! fails when it does not, and unregisters the stub either way. A missing toolchain skips the run
//! unless `ALEF_REQUIRE_SWIFT` or `ALEF_REQUIRE_KOTLINC` is set.

use std::path::Path;
use std::process::{Command, Output};

use alef::core::config::NewAlefConfig;
use alef::core::ir::{MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

const RECEIPT: &str = r#"{"id":"invokes_backend","description":"the registered backend is called",
  "call":"register_backend",
  "input":{"backend":{"name":"test-backend","supports_language":true,
                      "process_image":{"content":"receipt from the stub","page_count":1}}},
  "follow_up":[{"call":"extract","input":{"path":"page.png"},
    "assertions":[{"type":"equals","value":"receipt from the stub"}]}]}"#;

fn generate(language: &str, test_file: &str) -> String {
    generate_with(language, test_file, "")
}

fn generate_with(language: &str, test_file: &str, host_config: &str) -> String {
    // Not `unregister_backend`: a host that derives the name from the trait must not match by luck.
    generate_bridge(language, test_file, "unregister_fn = \"remove_backend\"", host_config)
}

fn generate_bridge(language: &str, test_file: &str, unregister: &str, host_config: &str) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("receipt.json"), RECEIPT).expect("fixture");
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "Backend"
super_trait = "Plugin"
register_fn = "register_backend"
{unregister}

{host_config}
[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.call]
function = "extract"
module = "sample"

[crates.e2e.calls.register_backend]
function = "register_backend"
returns_void = true
[[crates.e2e.calls.register_backend.args]]
name = "backend"
field = "input.backend"
type = "test_backend"
trait = "Backend"
[crates.e2e.calls.register_backend.overrides.kotlin_android]
class = "BackendBridge"
function = "register"

[crates.e2e.calls.extract]
function = "extract"
result_var = "result"
result_is_simple = true
returns_result = true
[[crates.e2e.calls.extract.args]]
name = "path"
field = "input.path"
type = "string"
"#,
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let parameter = |name: &str, ty: TypeRef, optional: bool| ParamDef {
        name: name.to_string(),
        ty,
        optional,
        ..ParamDef::default()
    };
    let method = |name: &str, params: Vec<ParamDef>, return_type: TypeRef| MethodDef {
        name: name.to_string(),
        params,
        return_type,
        error_type: None,
        ..MethodDef::default()
    };
    let backend = TypeDef {
        name: "Backend".to_string(),
        rust_path: "sample::Backend".to_string(),
        is_trait: true,
        methods: vec![
            method(
                "supports_language",
                vec![parameter("input", TypeRef::String, false)],
                TypeRef::Primitive(PrimitiveType::Bool),
            ),
            method(
                "process_image",
                vec![
                    parameter("input", TypeRef::String, false),
                    parameter("options", TypeRef::Named("Document".to_string()), false),
                    parameter("hint", TypeRef::String, true),
                ],
                TypeRef::Named("Document".to_string()),
            ),
        ],
        ..TypeDef::default()
    };
    let document = TypeDef {
        name: "Document".to_string(),
        rust_path: "sample::Document".to_string(),
        has_serde: true,
        ..TypeDef::default()
    };
    let (files, error) = alef::e2e::generate_e2e(
        &resolved,
        &e2e,
        Some(&[language.to_string()]),
        &[backend, document],
        &[],
        &[],
        &[],
    )
    .expect("generation succeeds");
    assert!(error.is_none(), "{language}: {error:?}");
    files
        .into_iter()
        .find(|file| file.path.ends_with(test_file))
        .unwrap_or_else(|| panic!("{language}: no {test_file}"))
        .content
}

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

fn run(root: &Path, program: &str, arguments: &[&str]) -> Output {
    Command::new(program)
        .args(arguments)
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("run {program}: {error}"))
}

fn report(output: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}

/// The run passes against a binding that asks the backend and fails against one that never does;
/// both unregister the stub.
fn assert_receipt(source: &str, root: &Path, passes: bool, output: &Output) {
    let report = report(output);
    assert_eq!(output.status.success(), passes, "{report}\n{source}");
    if !passes {
        assert!(report.contains("plain text"), "{report}\n{source}");
    }
    let calls = std::fs::read_to_string(root.join("calls.log")).expect("the stand-in logged its calls");
    assert_eq!(
        calls, "register test-backend;unregister test-backend;",
        "{report}\n{source}"
    );
}

const SWIFT_PACKAGE: &str = r#"// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "Probe",
    platforms: [.macOS(.v13)],
    targets: [
        .target(name: "XCTest"),
        .target(name: "RustBridge"),
        .target(name: "Sample", dependencies: ["RustBridge"]),
        .executableTarget(name: "Probe", dependencies: ["XCTest", "RustBridge", "Sample"]),
    ]
)
"#;

/// Like XCTest, a failed assertion is recorded and the test goes on.
const SWIFT_XCTEST: &str = r#"import Foundation

nonisolated(unsafe) public var failures = 0

open class XCTestCase {
    public init() {}
    open class func setUp() {}
}

public func XCTFail(_ message: String = "") {
    failures += 1
    print(message)
}

public func XCTAssertEqual<T: Equatable>(_ actual: T, _ expected: T) {
    if actual != expected { XCTFail("\(actual) != \(expected)") }
}

public func XCTAssertNoThrow<T>(_ expression: @autoclosure () throws -> T) {
    do { _ = try expression() } catch { XCTFail("threw \(error)") }
}
"#;

const SWIFT_PROTOCOL: &str = r#"public protocol SwiftPluginBridge {
    var name: String { get }
    func version() -> String
    func initialize() throws
    func shutdown() throws
}

public protocol SwiftBackendBridge: SwiftPluginBridge {
    func supportsLanguage(input: String) -> Bool
    func processImage(input: String, options: String, hint: String?) -> String
}
"#;

fn swift_binding(asks_backend: bool) -> String {
    let body = if asks_backend {
        "    guard let backend = registered, backend.supportsLanguage(input: \"xx\") else { return \"declined\" }\n\
         \x20   let document = backend.processImage(input: path, options: \"{}\", hint: nil)\n\
         \x20   let fields = try JSONSerialization.jsonObject(with: Data(document.utf8)) as! [String: Any]\n\
         \x20   return fields[\"content\"] as! String\n"
    } else {
        "    return \"plain text\"\n"
    };
    format!(
        r#"import Foundation
import RustBridge

nonisolated(unsafe) private var registered: (any SwiftBackendBridge)?

private func record(_ line: String) {{
    let log = URL(fileURLWithPath: "calls.log")
    let earlier = (try? String(contentsOf: log, encoding: .utf8)) ?? ""
    try! (earlier + line + ";").write(to: log, atomically: true, encoding: .utf8)
}}

public func registerBackend(_ backend: any SwiftBackendBridge) throws {{
    registered = backend
    record("register \(backend.name)")
}}

public func removeBackend(_ name: String) throws {{
    registered = nil
    record("unregister \(name)")
}}

public func extract(path: String) throws -> String {{
{body}}}
"#
    )
}

#[test]
fn swift_suite_reaches_the_authored_stub() {
    let source = generate("swift", "ContractTests.swift");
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
    write(root, "Sources/RustBridge/RustBridge.swift", SWIFT_PROTOCOL);
    write(root, "Sources/Probe/ContractTests.swift", &source);
    write(
        root,
        "Sources/Probe/main.swift",
        "import Foundation\nimport XCTest\ntry ContractTests().testInvokesBackend()\nexit(failures == 0 ? 0 : 1)\n",
    );
    for asks_backend in [true, false] {
        let _ = std::fs::remove_file(root.join("calls.log"));
        write(root, "Sources/Sample/Sample.swift", &swift_binding(asks_backend));
        let output = run(root, program, &[prefix, &["run", "Probe"]].concat());
        assert_receipt(&source, root, asks_backend, &output);
    }
}

/// Jackson reduced to what the authored document needs, so the run downloads nothing.
const KOTLIN_STAND_INS: &[(&str, &str)] = &[
    ("Junit.kt", "package org.junit.jupiter.api\n\nannotation class Test\n"),
    (
        "Assertions.kt",
        "package kotlin.test\n\n\
         fun assertEquals(expected: Any?, actual: Any?, message: String = \"\") {\n\
         \x20   if (expected != actual) throw AssertionError(\"expected $expected, got $actual\")\n}\n",
    ),
    (
        "Coroutines.kt",
        "package kotlinx.coroutines\n\nfun <T> runBlocking(block: () -> T): T = block()\n",
    ),
    (
        "TypeReference.kt",
        "package com.fasterxml.jackson.core.type\n\nabstract class TypeReference<T>\n",
    ),
    (
        "Databind.kt",
        "package com.fasterxml.jackson.databind\n\n\
         object PropertyNamingStrategies { val SNAKE_CASE = Any() }\n\
         class ObjectMapper {\n\
         \x20   fun registerModule(module: Any) = this\n\
         \x20   fun setPropertyNamingStrategy(strategy: Any) = this\n\
         \x20   @Suppress(\"UNCHECKED_CAST\")\n\
         \x20   fun <T> readValue(json: String, type: com.fasterxml.jackson.core.type.TypeReference<T>): T =\n\
         \x20       unconfigured.alef.Document(Regex(\"\\\"content\\\":\\\"([^\\\"]*)\\\"\").find(json)!!.groupValues[1]) as T\n}\n",
    ),
    (
        "Jdk8Module.kt",
        "package com.fasterxml.jackson.datatype.jdk8\n\nclass Jdk8Module\n",
    ),
    (
        "KotlinModule.kt",
        "package com.fasterxml.jackson.module.kotlin\n\n\
         fun jacksonObjectMapper() = com.fasterxml.jackson.databind.ObjectMapper()\n",
    ),
];

fn kotlin_binding(package: &str, asks_backend: bool) -> String {
    let body = if asks_backend {
        "val backend = registered\n\
         \x20       return if (backend != null && backend.supportsLanguage(\"xx\")) backend.processImage(path, Document(\"\"), null).content else \"declined\""
    } else {
        "return \"plain text\""
    };
    format!(
        r#"package {package}

interface IBackend {{
    fun name(): String
    // Declared by the binding for every plugin trait, whether or not the IR holds the super-trait.
    fun version(): String
    fun supportsLanguage(input: String): Boolean
    fun processImage(input: String, options: Document, hint: String?): Document
}}

private fun record(line: String) = java.io.File("calls.log").appendText("$line;")

private var registered: IBackend? = null

object BackendBridge {{
    fun register(backend: IBackend) {{
        registered = backend
        record("register ${{backend.name()}}")
    }}

    fun unregister(name: String) {{
        registered = null
        record("unregister $name")
    }}
}}

object Sample {{
    fun extract(path: String): String {{
        {body}
    }}
}}
"#
    )
}

#[test]
fn kotlin_android_suite_reaches_the_authored_stub() {
    let source = generate("kotlin_android", "ContractTest.kt");
    // The JNI stand-in needs `cc`, and `kotlinc` is a batch script on Windows.
    if cfg!(windows) || !available("KOTLINC", "kotlinc", &["-version"]) {
        return;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    let package = source
        .lines()
        .find_map(|line| line.strip_prefix("package "))
        .expect("package clause")
        .to_string();
    // The test imports the binding's classes from the package the configuration names.
    let binding_package = source
        .lines()
        .find_map(|line| line.strip_prefix("import ")?.strip_suffix(".BackendBridge"))
        .unwrap_or(&package)
        .to_string();
    for (name, content) in KOTLIN_STAND_INS {
        write(root, name, content);
    }
    write(
        root,
        "Document.kt",
        "package unconfigured.alef\n\ndata class Document(val content: String)\n",
    );
    write(root, "ContractTest.kt", &source);
    // The test class loads the JNI library before its first test; an empty one satisfies it.
    write(root, "jni.c", "void alef_stand_in(void) {}\n");
    let library = format!(
        "{}sample_jni{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    let linked = run(root, "cc", &["-shared", "-fPIC", "-o", &library, "jni.c"]);
    assert!(linked.status.success(), "{}", report(&linked));
    write(
        root,
        "Probe.kt",
        &format!("fun main() {{\n    {package}.ContractTest().testInvokesBackend()\n}}\n"),
    );
    for asks_backend in [true, false] {
        let _ = std::fs::remove_file(root.join("calls.log"));
        write(root, "Binding.kt", &kotlin_binding(&binding_package, asks_backend));
        let files: Vec<&str> = KOTLIN_STAND_INS
            .iter()
            .map(|(name, _)| *name)
            .chain(["Document.kt", "Binding.kt", "ContractTest.kt", "Probe.kt"])
            .collect();
        let compiled = run(
            root,
            "kotlinc",
            &[
                &files[..],
                &["-Xallow-kotlin-package", "-include-runtime", "-d", "probe.jar"],
            ]
            .concat(),
        );
        assert!(compiled.status.success(), "{}\n{source}", report(&compiled));
        let output = run(root, "java", &["-Djava.library.path=.", "-jar", "probe.jar"]);
        assert_receipt(&source, root, asks_backend, &output);
    }
}

#[test]
fn kotlin_jvm_without_the_java_binding_disables_the_test_and_says_why() {
    let source = generate_with("kotlin", "ContractTest.kt", "[crates.kotlin]\nffi_style = \"jni\"");
    assert!(
        source.contains("@org.junit.jupiter.api.Disabled(\"") && source.contains("only the `jvm` Panama mode wraps"),
        "{source}"
    );
    assert!(!source.contains("TestStub"), "{source}");
}

#[test]
fn kotlin_jvm_registers_a_java_stub_through_the_java_facade() {
    let source = generate("kotlin", "ContractTest.kt");
    assert!(
        source.contains(".registerBackend(TestStubInvokesBackend())"),
        "{source}"
    );
}

#[test]
fn teardown_calls_the_forwarder_named_by_unregister_fn() {
    for (language, file) in [("swift", "ContractTests.swift"), ("node", "contract.test.ts")] {
        let source = generate(language, file);
        assert!(source.contains("removeBackend("), "{language}\n{source}");
        assert!(!source.contains("unregisterBackend"), "{language}\n{source}");
    }
}

/// No binding exports an unregister function when `unregister_fn` is unset.
#[test]
fn teardown_is_left_out_without_unregister_fn() {
    for (language, file) in [
        ("swift", "ContractTests.swift"),
        ("node", "contract.test.ts"),
        ("csharp", "ContractTests.cs"),
    ] {
        let source = generate_bridge(language, file, "", "");
        assert!(!source.contains("nregisterBackend"), "{language}\n{source}");
        assert!(!source.contains("removeBackend"), "{language}\n{source}");
    }
}
