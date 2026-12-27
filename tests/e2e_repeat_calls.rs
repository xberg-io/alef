//! A fixture's `repeat` calls the function again with the same objects (#1263), so a suite can
//! catch a binding that consumes a handle on the first call.

use alef::core::config::NewAlefConfig;

const SUPPORTED: &[&str] = &[
    "node",
    "wasm",
    "swift",
    "python",
    "java",
    "csharp",
    "go",
    "ruby",
    "php",
    "kotlin",
    "kotlin_android",
    "r",
    "elixir",
    "dart",
];

fn generate(language: &str, repeat: &str) -> (String, Option<anyhow::Error>) {
    let directory = tempfile::tempdir().expect("tempdir");
    let fixtures = directory.path().join("fixtures/contract");
    std::fs::create_dir_all(&fixtures).expect("fixtures directory");
    std::fs::write(
        fixtures.join("twice.json"),
        format!(
            r#"{{"id":"reuses_config","description":"config is reused",{repeat}
              "input":{{"path":"a.txt","config":{{"output_format":"markdown"}}}},
              "assertions":[{{"type":"not_empty","field":"content"}}]}}"#
        ),
    )
    .expect("fixture");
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
fixtures = "{fixtures}"
output = "e2e"

[crates.e2e.call]
function = "extract"
result_var = "result"
async = true

[[crates.e2e.call.args]]
name = "path"
field = "input.path"
type = "string"

[[crates.e2e.call.args]]
name = "config"
field = "input.config"
type = "json_object"

[crates.e2e.call.overrides.{language}]
options_type = "ExtractionConfig"
"#,
        fixtures = directory.path().join("fixtures").display()
    ))
    .expect("config parses");
    let resolved = config.clone().resolve().expect("config resolves").remove(0);
    let e2e = config.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(&resolved, &e2e, Some(&[language.to_string()]), &[], &[], &[], &[])
        .expect("generation succeeds");
    let tests = files
        .iter()
        .filter(|file| {
            let lower = file.content.to_lowercase();
            lower.replace('_', "").contains("reusesconfig") || lower.contains("config is reused")
        })
        .map(|file| file.content.as_str())
        .collect();
    (tests, error)
}

/// Lines that call `extract`, in any of the naming styles the targets use.
fn calls(source: &str) -> Vec<&str> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.starts_with("import") && !line.starts_with("from "))
        .filter(|line| {
            let lower = line.to_lowercase();
            ["extract(", "extractasync("].iter().any(|call| lower.contains(call))
        })
        .collect()
}

#[test]
fn every_supporting_target_calls_twice_with_the_same_arguments() {
    for language in SUPPORTED {
        let (once, error) = generate(language, "");
        assert!(error.is_none(), "{language}: {error:?}");
        let (twice, error) = generate(language, r#""repeat": 2,"#);
        assert!(error.is_none(), "{language}: {error:?}");
        assert_eq!(calls(&once).len(), 1, "{language}:\n{once}");
        let calls = calls(&twice);
        assert_eq!(calls.len(), 2, "{language}:\n{twice}");
        let arguments = |line: &str| {
            let lower = line.to_lowercase();
            let call_start = ["extract(", "extractasync("]
                .iter()
                .filter_map(|needle| lower.find(needle))
                .min()
                .expect("call");
            let after_call = &line[call_start..];
            let open = after_call.find('(').expect("call");
            let mut depth = 0_i32;
            for (idx, ch) in after_call[open..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            return after_call[open..=open + idx].to_string();
                        }
                    }
                    _ => {}
                }
            }
            after_call[open..].trim_end_matches(';').to_string()
        };
        assert_eq!(arguments(calls[0]), arguments(calls[1]), "{language}:\n{twice}");
        // The object is built once and both calls name it.
        let constructions = twice
            .lines()
            .filter(|line| line.contains("markdown") || line.contains("Markdown"))
            .count();
        assert_eq!(constructions, 1, "{language}:\n{twice}");
        // The object is built once and both calls name it.
        let constructions = twice
            .lines()
            .filter(|line| line.to_lowercase().contains("markdown"))
            .count();
        assert_eq!(constructions, 1, "{language}:\n{twice}");
    }
}

#[test]
fn a_target_without_support_leaves_the_fixture_out() {
    let language = "rust";
    let (tests, _) = generate(language, r#""repeat": 2,"#);
    assert_eq!(calls(&tests), Vec::<&str>::new(), "{language}:\n{tests}");
}

#[test]
fn repeat_is_refused_with_an_error_assertion() {
    let fixture: alef::e2e::fixture::Fixture =
        serde_json::from_str(r#"{"id":"bad","description":"d","repeat":2,"assertions":[{"type":"error"}]}"#)
            .expect("fixture");
    let errors = alef::e2e::validate::validate_fixtures_semantic(&[fixture], &Default::default(), &[]);
    assert!(
        errors
            .iter()
            .any(|error| error.message.contains("`repeat` cannot be combined")),
        "{errors:?}"
    );
}
