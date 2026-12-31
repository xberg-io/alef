//! A failed assertion, or a failure an expectation did not foresee, must not leave the registered
//! fixture backend behind for the next test (#1510): every suite unregisters it from a construct
//! that runs on failure too.
//!
//! C has no such construct, but a failed `assert` ends the process, and the registry with it.

use alef::core::config::NewAlefConfig;
use alef::core::ir::{MethodDef, PrimitiveType, TypeDef, TypeRef};

/// Each language with the text that opens its run-on-failure construct.
const GUARDS: [(&str, &str); 16] = [
    ("python", "finally:"),
    ("node", "finally {"),
    ("wasm", "finally {"),
    ("ruby", "ensure"),
    ("php", "finally {"),
    ("go", "t.Cleanup("),
    ("java", "finally {"),
    ("csharp", "finally"),
    ("kotlin", "finally {"),
    ("kotlin_android", "finally {"),
    ("swift", "defer {"),
    ("elixir", "on_exit("),
    ("r", "on.exit("),
    ("dart", "addTearDown("),
    ("rust", "impl Drop for"),
    ("zig", "defer "),
];

const ASSERTS_AFTER_REGISTERING: &str = r#"{"id":"register_backend","description":"the stub is driven",
  "call":"register_backend","input":{"backend":{"name":"test-backend"}},
  "follow_up":[{"call":"extract","input":{"path":"page.png"},
    "assertions":[{"type":"equals","value":"text"}]}]}"#;

const EXPECTS_REFUSAL: &str = r#"{"id":"register_backend","description":"registration is refused",
  "call":"register_backend","input":{"backend":{"name":"test-backend"}},
  "assertions":[{"type":"error"}]}"#;

fn generate(language: &str, fixture: &str) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("backend.json"), fixture).expect("fixture");
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.go]
module = "example.invalid/sample"

[[crates.trait_bridges]]
trait_name = "Backend"
super_trait = "Plugin"
register_fn = "register_backend"
unregister_fn = "unregister_backend"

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
    let backend = TypeDef {
        name: "Backend".to_string(),
        rust_path: "sample::Backend".to_string(),
        is_trait: true,
        methods: vec![MethodDef {
            name: "is_ready".to_string(),
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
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
        .into_iter()
        .filter(|file| {
            let name = file.path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
            name.to_lowercase().contains("contract")
        })
        .map(|file| file.content)
        .collect()
}

fn unguarded(fixture: &str) -> Vec<String> {
    let mut failures = Vec::new();
    for (language, guard) in GUARDS {
        let source = generate(language, fixture);
        let call = [
            "unregister_backend",
            "unregisterBackend",
            "UnregisterBackend",
            "BackendBridge.unregister",
        ]
        .iter()
        .filter_map(|name| source.rfind(&format!("{name}(")))
        .max();
        if !call.is_some_and(|call| source[..call].contains(guard)) {
            failures.push(format!("== {language}\n{source}"));
        }
    }
    failures
}

#[test]
fn a_failed_assertion_still_unregisters_the_backend() {
    let failures = unguarded(ASSERTS_AFTER_REGISTERING);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn an_expected_refusal_still_unregisters_the_backend() {
    let failures = unguarded(EXPECTS_REFUSAL);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
