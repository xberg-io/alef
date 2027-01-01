//! A Rust e2e test runs a fixture's `setup` calls, and their `cleanup` calls also after a failed
//! assertion (#1554). The generated test is compiled with `rustc` against a stand-in crate.

use std::path::Path;
use std::process::Command;

use alef::core::config::NewAlefConfig;

const BINDING: &str = r#"
static NAMES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

fn record(line: String) {
    use std::io::Write;
    let path = std::env::var("CALL_LOG").unwrap();
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(path).unwrap();
    writeln!(log, "{line}").unwrap();
}

pub fn add_name(name: impl AsRef<str>) {
    record(format!("add {}", name.as_ref()));
    NAMES.lock().unwrap().push(name.as_ref().to_string());
}

pub fn remove_name(name: impl AsRef<str>) {
    record(format!("remove {}", name.as_ref()));
    NAMES.lock().unwrap().retain(|other| other != name.as_ref());
}

pub fn list_names() -> String {
    NAMES.lock().unwrap().join(",")
}
"#;

fn generate(expected: &str) -> String {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    let fixture = format!(
        r#"{{"id":"lists_names","description":"the added name is listed","call":"list_names",
  "setup":[
    {{"call":"add_name","input":{{"name":"other"}}}},
    {{"call":"add_name","input":{{"name":"test-backend"}},
      "cleanup":{{"call":"remove_name","input":{{"name":"test-backend"}}}}}}],
  "assertions":[{{"type":"equals","value":"{expected}"}}]}}"#
    );
    std::fs::write(fixtures.join("listing.json"), fixture).expect("fixture");
    let named = |call: &str| {
        format!(
            "[crates.e2e.calls.{call}]\nfunction = \"{call}\"\nreturns_void = true\n\
             [[crates.e2e.calls.{call}.args]]\nname = \"name\"\nfield = \"input.name\"\ntype = \"string\"\n"
        )
    };
    let config: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["ffi"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[crates.e2e]
fixtures = '{}'
output = "e2e"

[crates.e2e.call]
function = "list_names"
module = "sample"

[crates.e2e.calls.list_names]
function = "list_names"
module = "sample"
result_var = "result"
result_is_simple = true
{}{}"#,
        directory.path().join("fixtures").display(),
        named("add_name"),
        named("remove_name"),
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(&resolved, &e2e, Some(&["rust".to_string()]), &[], &[], &[], &[])
        .expect("generation succeeds");
    assert!(error.is_none(), "{error:?}");
    files
        .into_iter()
        .find(|file| file.path.file_name().is_some_and(|name| name == "contract_test.rs"))
        .expect("the Rust test file")
        .content
}

fn rustc(directory: &Path, arguments: &[&str], source: &str) {
    let output = Command::new("rustc")
        .args(["--edition", "2024"])
        .args(arguments)
        .current_dir(directory)
        .output()
        .expect("rustc");
    assert!(
        output.status.success(),
        "{}\n{source}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn rust_runs_setup_and_cleanup_around_a_passing_and_a_failing_assertion() {
    for (expected, passes) in [("other,test-backend", true), ("other,test-backend-2", false)] {
        let generated = generate(expected);
        let directory = tempfile::tempdir().expect("tempdir");
        std::fs::write(directory.path().join("sample.rs"), BINDING).expect("binding");
        std::fs::write(directory.path().join("generated.rs"), &generated).expect("generated");
        rustc(
            directory.path(),
            &["--crate-type", "lib", "--crate-name", "sample", "sample.rs"],
            &generated,
        );
        let probe = format!("probe{}", std::env::consts::EXE_SUFFIX);
        rustc(
            directory.path(),
            &[
                "--test",
                "--extern",
                "sample=libsample.rlib",
                "-o",
                &probe,
                "generated.rs",
            ],
            &generated,
        );
        let log = directory.path().join("calls.log");
        let status = Command::new(directory.path().join(&probe))
            .env("CALL_LOG", &log)
            .output()
            .expect("run probe")
            .status;
        assert_eq!(status.success(), passes, "{expected}\n{generated}");
        assert_eq!(
            std::fs::read_to_string(&log).expect("call log"),
            "add other\nadd test-backend\nremove test-backend\n",
            "{generated}"
        );
    }
}
