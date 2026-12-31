//! A trait-bridge stub returns what its fixture authors in `input.backend`, so an assertion on
//! the value shows the registered backend was called (#1403). The generated tests run against
//! stand-ins for the binding; a missing toolchain skips the run unless `ALEF_REQUIRE_<TOOL>` is set.

use std::path::Path;
use std::process::{Command, Output};

use alef::core::config::NewAlefConfig;
use alef::core::ir::{EnumDef, EnumVariant, FieldDef, MethodDef, ParamDef, PrimitiveType, TypeDef, TypeRef};

const RECEIPT: &str = r#"{"id":"invokes_backend","description":"the registered backend is called",
  "call":"register_backend",
  "input":{"backend":{"name":"test-backend","supports_language":true,
                      "process_image":{"content":"receipt from the stub"}}},
  "follow_up":[{"call":"extract","input":{"path":"page.png"},
    "assertions":[{"type":"equals","value":"receipt from the stub"}]}]}"#;

fn generate(language: &str, test_file: &str) -> String {
    let parameter = |name: &str, ty: TypeRef| ParamDef {
        name: name.to_string(),
        ty,
        ..ParamDef::default()
    };
    let methods = vec![
        MethodDef {
            name: "supports_language".to_string(),
            params: vec![parameter("language", TypeRef::String)],
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
            has_default_impl: true,
            ..MethodDef::default()
        },
        MethodDef {
            name: "process_image".to_string(),
            params: vec![parameter("image", TypeRef::Bytes)],
            return_type: TypeRef::Named("Document".to_string()),
            ..MethodDef::default()
        },
    ];
    generate_for(language, test_file, RECEIPT, methods, &[])
}

fn generate_for(language: &str, test_file: &str, fixture: &str, methods: Vec<MethodDef>, enums: &[EnumDef]) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("receipt.json"), fixture).expect("fixture");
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
unregister_fn = "unregister_backend"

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

[crates.e2e.calls.register_backend]
function = "register_backend"
returns_void = true
[[crates.e2e.calls.register_backend.args]]
name = "backend"
field = "input.backend"
type = "test_backend"
trait = "Backend"

[crates.e2e.calls.extract]
function = "extract"
result_var = "result"
result_is_simple = true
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
    let backend = TypeDef {
        name: "Backend".to_string(),
        rust_path: "sample::Backend".to_string(),
        is_trait: true,
        methods,
        ..TypeDef::default()
    };
    let document = TypeDef {
        name: "Document".to_string(),
        rust_path: "sample::Document".to_string(),
        has_serde: true,
        fields: vec![
            field("content", TypeRef::String),
            field("page_count", TypeRef::Primitive(PrimitiveType::U32)),
            field(
                "extra",
                TypeRef::Map(
                    Box::new(TypeRef::String),
                    Box::new(TypeRef::Primitive(PrimitiveType::U32)),
                ),
            ),
        ],
        ..TypeDef::default()
    };
    let (files, error) = alef::e2e::generate_e2e(
        &resolved,
        &e2e,
        Some(&[language.to_string()]),
        &[backend, document],
        enums,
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

fn field(name: &str, ty: TypeRef) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        ..FieldDef::default()
    }
}

/// npm installs `tsc` as a batch file on Windows, which `Command` finds only by its full name, and CI
/// names the Windows Ruby that holds the gems in `ALEF_TEST_RUBY_EXECUTABLE`. ~keep
fn program(tool: &str) -> std::ffi::OsString {
    match tool {
        "tsc" if cfg!(windows) => "tsc.cmd".into(),
        "ruby" if cfg!(windows) => std::env::var_os("ALEF_TEST_RUBY_EXECUTABLE").unwrap_or_else(|| tool.into()),
        _ => tool.into(),
    }
}

fn available(tool: &str, probe: &[&str]) -> bool {
    let found = Command::new(program(tool))
        .args(probe)
        .output()
        .is_ok_and(|output| output.status.success());
    let required = format!("ALEF_REQUIRE_{}", tool.to_uppercase());
    assert!(
        found || std::env::var_os(&required).is_none(),
        "{required} is set but {tool} is unavailable"
    );
    found
}

fn write(root: &Path, path: &str, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
    std::fs::write(path, content).expect("source");
}

fn run(root: &Path, tool: &str, arguments: &[&str]) -> Output {
    Command::new(program(tool))
        .args(arguments)
        .current_dir(root)
        .output()
        .unwrap_or_else(|error| panic!("run {tool}: {error}"))
}

/// The generated suite with stand-ins for the binding and `vitest`.
fn write_node_project(root: &Path, source: &str, sample: &str, types: &str) {
    write(root, "package.json", r#"{"type":"module"}"#);
    let vitest = "import assert from 'node:assert/strict';\nexport const cases = [];\n\
                  export function describe(_name, body) { body(); }\n\
                  export function it(_name, body) { cases.push(body); }\n\
                  export function expect(actual) { return {\n\
                    toBe: (expected) => assert.equal(actual, expected),\n\
                    toEqual: (expected) => assert.deepEqual(actual, expected),\n\
                    toBeDefined: () => assert.notEqual(actual, undefined),\n\
                    not: { toThrow: () => actual() },\n\
                  }; }\n";
    let vitest_types = "export declare function describe(name: string, body: () => void): void;\n\
                        export declare function it(name: string, body: () => void | Promise<void>, timeout?: number): void;\n\
                        export declare function expect(actual: unknown): any;\n";
    for (package, code, types) in [("sample", sample, types), ("vitest", vitest, vitest_types)] {
        write(
            root,
            &format!("node_modules/{package}/package.json"),
            r#"{"type":"module","exports":{".":{"types":"./index.d.ts","default":"./index.js"}}}"#,
        );
        write(root, &format!("node_modules/{package}/index.js"), code);
        write(root, &format!("node_modules/{package}/index.d.ts"), types);
    }
    write(root, "contract.test.ts", source);
    // The Node surface the generated file's shared helpers name. ~keep
    write(
        root,
        "globals.d.ts",
        "declare const process: { env: Record<string, string | undefined> };\ndeclare module \"zlib\";\n",
    );
    write(
        root,
        "probe.mjs",
        "import { cases } from 'vitest';\nawait import('./contract.test.ts');\nfor (const run of cases) await run();\n",
    );
}

/// The run passes against a binding that calls the backend and fails against one that never does.
fn assert_receipt(tool: &str, source: &str, outcome: impl Fn(bool) -> Output) {
    for calls_backend in [true, false] {
        let output = outcome(calls_backend);
        let report = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(output.status.success(), calls_backend, "{tool}\n{report}\n{source}");
        if !calls_backend {
            assert!(report.contains("receipt from the stub"), "{tool}\n{report}");
        }
    }
}

#[test]
fn python_stub_returns_the_authored_receipt() {
    let source = generate("python", "test_contract.py");
    if !available("python3", &["--version"]) {
        return;
    }
    assert_receipt("python3", &source, |calls_backend| {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        let body = if calls_backend {
            "    assert backend.supports_language('xx')\n    return backend.process_image(b'')['content']\n"
        } else {
            "    return 'plain text'\n"
        };
        write(
            root,
            "sample.py",
            &format!(
                "registry = []\ndef register_backend(backend):\n    registry.append(backend)\n\
                 def unregister_backend(name):\n    registry.clear()\n\
                 def extract(path):\n    backend = registry[0]\n{body}"
            ),
        );
        write(root, "pytest.py", "");
        write(root, "test_contract.py", &source);
        write(
            root,
            "probe.py",
            "import test_contract\ntest_contract.test_invokes_backend()\n",
        );
        run(root, "python3", &["probe.py"])
    });
}

#[test]
fn ruby_stub_returns_the_authored_receipt() {
    let source = generate("ruby", "contract_spec.rb");
    if !available("ruby", &["-e", "require 'rspec/core'"]) {
        return;
    }
    assert_receipt("ruby", &source, |calls_backend| {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        // The stand-in reads the one field it needs, so the run needs no native `json` gem. ~keep
        let body = if calls_backend {
            "raise 'declined' unless @backend.supports_language('xx')\n\
             @backend.process_image('')[/\"content\":\"([^\"]*)\"/, 1]"
        } else {
            "'plain text'"
        };
        write(
            root,
            "sample.rb",
            &format!(
                "module Sample\n  def self.register_backend(backend, *)\n    @backend = backend\n  end\n\
                 def self.unregister_backend(_name)\n    @backend = nil\n  end\n\
                 def self.extract(_path)\n{body}\n  end\nend\n"
            ),
        );
        write(root, "json.rb", "");
        write(root, "contract_spec.rb", &source);
        let runner = "require 'rspec/core'; exit RSpec::Core::Runner.run(['contract_spec.rb'])";
        run(root, "ruby", &["-I", ".", "-e", runner])
    });
}

#[test]
fn node_stub_returns_the_authored_receipt() {
    let source = generate("node", "contract.test.ts");
    if !available("node", &["--version"]) {
        return;
    }
    assert_receipt("node", &source, |calls_backend| {
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        let body = if calls_backend {
            "if (!registry[0].supportsLanguage('xx')) throw new Error('declined');\n\
             return registry[0].processImage(null).content;"
        } else {
            "return 'plain text';"
        };
        let sample = format!(
            "const registry = [];\nexport const Document = null;\n\
             export function registerBackend(backend) {{ registry.push(backend); }}\n\
             export function unregisterBackend() {{ registry.length = 0; }}\n\
             export function extract() {{ {body} }}\n"
        );
        write_node_project(root, &source, &sample, "");
        run(
            root,
            "node",
            &["--experimental-strip-types", "--no-warnings", "probe.mjs"],
        )
    });
}

/// NAPI decodes JS values, naming struct fields in camel case. The WASM bridge takes a string,
/// bool or number as it is, a bare string for an enum, and JSON text for everything else.
#[test]
fn typescript_stubs_return_the_shape_each_bridge_decodes() {
    let method = |name: &str, return_type: TypeRef| MethodDef {
        name: name.to_string(),
        return_type,
        ..MethodDef::default()
    };
    let document = || TypeRef::Named("Document".to_string());
    let mode = || TypeRef::Named("Mode".to_string());
    let optional = |ty: TypeRef| TypeRef::Optional(Box::new(ty));
    let list = |ty: TypeRef| TypeRef::Vec(Box::new(ty));
    let number = TypeRef::Primitive(PrimitiveType::U32);
    let boolean = TypeRef::Primitive(PrimitiveType::Bool);
    let mode_def = EnumDef {
        name: "Mode".to_string(),
        variants: ["Slow", "Fast"]
            .map(|name| EnumVariant {
                name: name.to_string(),
                ..EnumVariant::default()
            })
            .to_vec(),
        ..EnumDef::default()
    };
    let fixture = serde_json::json!({
        "id": "returns_typed_values",
        "description": "each bridge gets the shape it decodes",
        "call": "register_backend",
        "input": {"backend": {
            "name": "test-backend",
            "pick_mode": "Fast",
            "find_document": {"content": "b", "page_count": 2, "extra": {"my_key": 1}},
            "list_documents": [{"content": "c", "page_count": 3, "extra": {}}],
            "tags": ["x"],
            "count": 3,
            "title": "t",
            "flag": true,
            "find_mode": "Fast"
        }},
        "follow_up": [{"call": "extract", "input": {"path": "page.png"}, "assertions": [{
            "type": "equals",
            "value": r#"["Fast",["b",2,{"my_key":1}],[["c",3,{}]],["x"],3,"t",true,"Fast",["",0,{}],"Slow",[],{"nanos":0,"secs":0},null,[],"a"]"#
        }]}]
    })
    .to_string();

    // How each bridge reads a value that is not a string, bool, number or enum, and a field name.
    let node = ("node", "", "(value) => value", "pageCount");
    let wasm = (
        "wasm",
        "Wasm",
        "(value) => { if (typeof value !== 'string') throw new Error(`not JSON text: ${value}`); \
         return JSON.parse(value); }",
        "page_count",
    );
    for (language, prefix, decode, pages) in [node, wasm] {
        let methods = vec![
            method("pick_mode", mode()),
            method("find_document", optional(document())),
            method("list_documents", list(document())),
            method("tags", list(TypeRef::String)),
            method("count", optional(number.clone())),
            method("title", optional(TypeRef::String)),
            method("flag", optional(boolean.clone())),
            method("find_mode", optional(mode())),
            method("default_document", document()),
            method("default_mode", mode()),
            method("default_list", list(TypeRef::String)),
            method("default_wait", TypeRef::Duration),
            method("maybe_wait", optional(TypeRef::Duration)),
            method("default_waits", list(TypeRef::Duration)),
            method("default_letter", TypeRef::Char),
        ];
        let source = generate_for(
            language,
            "contract.test.ts",
            &fixture,
            methods,
            std::slice::from_ref(&mode_def),
        );
        if !available("node", &["--version"]) {
            return;
        }
        let directory = tempfile::tempdir().expect("tempdir");
        let root = directory.path();
        let sample = format!(
            "const registry = [];\nexport const {prefix}Document = null;\nexport const {prefix}Mode = null;\n\
             export function registerBackend(backend) {{ registry.push(backend); }}\n\
             export function unregisterBackend() {{ registry.length = 0; }}\n\
             export function extract() {{ const decode = {decode}; const stub = registry[0];\n\
             const doc = (d) => [d.content, d.{pages}, d.extra];\n\
             return JSON.stringify([stub.pickMode(), doc(decode(stub.findDocument())),\n\
             decode(stub.listDocuments()).map(doc), decode(stub.tags()), decode(stub.count()),\n\
             decode(stub.title()), decode(stub.flag()), decode(stub.findMode()),\n\
             doc(decode(stub.defaultDocument())), stub.defaultMode(), decode(stub.defaultList()),\n\
             decode(stub.defaultWait()), decode(stub.maybeWait()), decode(stub.defaultWaits()),\n\
             decode(stub.defaultLetter())]); }}\n"
        );
        let types = format!(
            "export interface {prefix}Document {{ content: string; {pages}: number; extra: Record<string, number> }}\n\
             export declare const {prefix}Document: null;\n\
             export type {prefix}Mode = \"Slow\" | \"Fast\";\nexport declare const {prefix}Mode: null;\n\
             export declare function registerBackend(backend: unknown): void;\n\
             export declare function unregisterBackend(name: string): void;\n\
             export declare function extract(path: string): string;\n"
        );
        write_node_project(root, &source, &sample, &types);
        let output = run(
            root,
            "node",
            &["--experimental-strip-types", "--no-warnings", "probe.mjs"],
        );
        assert!(
            output.status.success(),
            "{language}\n{}\n{source}",
            String::from_utf8_lossy(&output.stderr)
        );
        if available("tsc", &["--version"]) {
            let output = run(
                root,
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
            );
            assert!(
                output.status.success(),
                "{language}\n{}\n{source}",
                String::from_utf8_lossy(&output.stdout)
            );
        }
    }
}

#[test]
fn should_return_the_authored_receipt_from_a_php_stub() {
    let test = generate("php", "ContractTest.php");

    assert!(
        test.contains("public function supports_language($language): bool { return true; }"),
        "{test}"
    );
    let receipt = test
        .lines()
        .find(|line| line.contains("public function process_image("))
        .unwrap_or_else(|| panic!("no process_image in {test}"));
    assert!(
        receipt.contains("::from_json(") && receipt.contains("receipt from the stub"),
        "{receipt}"
    );
}
