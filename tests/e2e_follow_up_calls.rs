//! A fixture's `follow_up` calls run after the main call, each with its own input and assertions
//! (#1264), so a suite can register a backend, call through it and unregister it again. The
//! generated Java is compiled and run against stand-ins for JUnit and the binding.

use alef::core::config::NewAlefConfig;

const FIXTURE: &str = r#"{"id":"drives_backend","description":"the registered backend is called",
  "call":"register_backend","input":{"name":"test-backend"},
  "follow_up":[
    {"call":"extract","input":{"path":"image.png"},
     "assertions":[{"type":"equals","field":"result","value":"stub text"}]},
    {"call":"unregister_backend","input":{"name":"test-backend"}},
    {"call":"extract","input":{"path":"plain.txt"},
     "assertions":[{"type":"equals","field":"result","value":"plain text"}]}
  ]}"#;

fn generate(language: &str) -> Vec<alef::core::backend::GeneratedFile> {
    let (files, error) = generate_fixture(language, FIXTURE);
    assert!(error.is_none(), "{language}: {error:?}");
    files
}

fn generate_fixture(language: &str, fixture: &str) -> (Vec<alef::core::backend::GeneratedFile>, Option<anyhow::Error>) {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(fixtures.join("drive.json"), fixture).expect("fixture");
    let call = |name: &str, function: &str, argument: &str, extra: &str| {
        format!(
            r#"
[crates.e2e.calls.{name}]
function = "{function}"
result_var = "result"
{extra}
[[crates.e2e.calls.{name}.args]]
name = "{argument}"
field = "input.{argument}"
type = "string"
"#
        )
    };
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi", "{language}"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.java]
package = "dev.sample"
group_id = "dev.sample"

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.call]
function = "extract"
{}{}{}"#,
        call("register_backend", "register_backend", "name", "returns_void = true"),
        call(
            "unregister_backend",
            "unregister_backend",
            "name",
            "returns_void = true"
        ),
        call("extract", "extract", "path", "result_is_simple = true"),
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(&resolved, &e2e, Some(&[language.to_string()]), &[], &[], &[], &[])
        .expect("generation succeeds");
    (files, error)
}

const STUBS: &[(&str, &str)] = &[
    (
        "org/junit/jupiter/api/Test.java",
        "package org.junit.jupiter.api; public @interface Test {}",
    ),
    (
        "org/junit/jupiter/api/Assertions.java",
        r#"package org.junit.jupiter.api;
public class Assertions {
    public static void assertEquals(Object expected, Object actual) {
        if (!expected.equals(actual)) throw new AssertionError(expected + " != " + actual);
    }
}"#,
    ),
    (
        "dev/sample/Sample.java",
        r#"package dev.sample;
public class Sample {
    public static final StringBuilder calls = new StringBuilder();
    private static boolean registered;
    public static void registerBackend(String name) { registered = true; calls.append("register "); }
    public static void unregisterBackend(String name) { registered = false; calls.append("unregister "); }
    public static String extract(String path) {
        calls.append("extract ");
        return registered ? "stub text" : "plain text";
    }
}"#,
    ),
];

#[test]
fn java_runs_the_follow_up_calls_in_order() {
    let files = generate("java");
    let test = files
        .iter()
        .find(|file| file.path.ends_with("ContractTest.java"))
        .expect("Java test class");
    if !std::process::Command::new("javac")
        .arg("-version")
        .output()
        .is_ok_and(|output| output.status.success())
    {
        assert!(
            std::env::var_os("ALEF_REQUIRE_JAVA").is_none(),
            "ALEF_REQUIRE_JAVA is set but javac is unavailable"
        );
        return;
    }
    let directory = tempfile::tempdir().expect("tempdir");
    let package = test
        .content
        .lines()
        .find_map(|line| line.strip_prefix("package ")?.strip_suffix(';'))
        .expect("package clause");
    let probe = format!(
        r#"package {package};
public class Probe {{
    public static void main(String[] args) throws Exception {{
        var method = ContractTest.class.getDeclaredMethod("testDrivesBackend");
        method.setAccessible(true);
        method.invoke(new ContractTest());
        var calls = dev.sample.Sample.calls.toString().trim();
        if (!calls.equals("register extract unregister extract")) throw new AssertionError(calls);
    }}
}}"#
    );
    let mut sources = vec![("ContractTest.java", test.content.as_str()), ("Probe.java", &probe)];
    sources.extend(STUBS);
    for (path, content) in &sources {
        let path = directory.path().join(path);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("directory");
        std::fs::write(path, content).expect("source");
    }
    let compiled = std::process::Command::new("javac")
        .args(["-d", "out"])
        .args(sources.iter().map(|(path, _)| path))
        .current_dir(directory.path())
        .output()
        .expect("run javac");
    assert!(
        compiled.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&compiled.stderr),
        test.content
    );
    let ran = std::process::Command::new("java")
        .args(["-cp", "out", &format!("{package}.Probe")])
        .current_dir(directory.path())
        .output()
        .expect("run java");
    assert!(
        ran.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&ran.stderr),
        test.content
    );
}

/// These targets have no in-process backend stub, so a sequence that registers one is left out
/// rather than rendered without it.
#[test]
fn a_target_without_a_backend_stub_leaves_a_registering_sequence_out() {
    let fixture: alef::e2e::fixture::Fixture = serde_json::from_str(
        r#"{"id":"drives","description":"d","args":[{"name":"backend","field":"input","type":"test_backend"}],
            "follow_up":[{"call":"extract"}]}"#,
    )
    .expect("fixture");
    let config: alef::e2e::config::E2eConfig = toml::from_str(
        r#"
[call]
function = "register_backend"
[calls.extract]
function = "extract"
"#,
    )
    .expect("config");
    for language in ["brew", "gleam", "kotlin"] {
        let decision = alef::e2e::codegen::fixture_inclusion(&fixture, language, &config);
        assert!(!decision.is_included(), "{language}");
    }
    for language in ["c", "java"] {
        assert!(
            alef::e2e::codegen::fixture_inclusion(&fixture, language, &config).is_included(),
            "{language}"
        );
    }
}

#[test]
fn a_follow_up_naming_an_unknown_call_is_refused() {
    let fixture: alef::e2e::fixture::Fixture =
        serde_json::from_str(r#"{"id":"bad","description":"d","follow_up":[{"call":"nope"}]}"#).expect("fixture");
    let errors = alef::e2e::validate::validate_fixtures_semantic(&[fixture], &Default::default(), &[]);
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("references unknown call 'nope'")),
        "{errors:?}"
    );
}

/// A follow-up call's assertions pass the same gate as the main call's: generation reports an
/// unsupported type instead of leaving it to a renderer.
#[test]
fn an_unsupported_assertion_type_in_a_follow_up_is_reported() {
    let (_, error) = generate_fixture(
        "go",
        &FIXTURE.replacen(r#""type":"equals""#, r#""type":"no_such_type""#, 1),
    );
    let error = error.expect("generation reports the assertion type");
    assert!(format!("{error:#}").contains("no_such_type"), "{error:#}");
}
