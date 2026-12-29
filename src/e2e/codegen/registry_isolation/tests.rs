//! GH#1350: a case that clears a plugin registry runs apart from the rest of its suite.

use crate::core::backend::GeneratedFile;
use crate::e2e::codegen::E2eCodegen;
use crate::e2e::codegen::test_support::generate_files_from_toml;

const CONFIG: &str = r#"
[workspace]
languages = ["go", "java", "python", "node", "ruby", "csharp"]

[[crates]]
name = "sample"
sources = ["src/lib.rs"]

[[crates.trait_bridges]]
trait_name = "Validator"
register_fn = "register_validator"
clear_fn = "clear_validators"

[crates.e2e]
fixtures = "fixtures"
output = "e2e"

[crates.e2e.call]
function = "process"
module = "sample"

[crates.e2e.calls.clear_validators]
function = "clear_validators"
module = "sample"
returns_void = true
"#;

fn fixtures() -> [serde_json::Value; 2] {
    [
        serde_json::json!({
            "id": "plain_case", "description": "Plain", "category": "plugins", "input": {},
            "assertions": [{"type": "not_error"}]
        }),
        serde_json::json!({
            "id": "clears_validators", "description": "Clear", "category": "plugins",
            "call": "clear_validators", "input": {}, "assertions": [{"type": "not_error"}]
        }),
    ]
}

fn generate(codegen: &dyn E2eCodegen) -> Vec<GeneratedFile> {
    generate_files_from_toml(codegen, CONFIG, &fixtures(), &[], &[])
}

fn content<'a>(files: &'a [GeneratedFile], name: &str) -> &'a str {
    let paths: Vec<_> = files.iter().map(|file| file.path.display().to_string()).collect();
    &files
        .iter()
        .find(|file| file.path.file_name().is_some_and(|file_name| file_name == name))
        .unwrap_or_else(|| panic!("no {name} in {paths:?}"))
        .content
}

#[test]
fn go_reruns_only_the_clearing_test_in_a_child_process() {
    let files = generate(&crate::e2e::codegen::go::GoCodegen);
    let test = content(&files, "sample_test.go");
    assert!(test.contains("\t\"os/exec\"\n"), "{test}");
    assert_eq!(
        test.matches("os.Getenv(\"ALEF_ISOLATED_TEST\") != t.Name()").count(),
        1,
        "{test}"
    );
    assert!(
        test.contains("func Test_ClearsValidators(t *testing.T) {\n\t// Clears a process-global plugin registry"),
        "{test}"
    );
}

#[test]
fn csharp_reruns_only_the_clearing_test_in_a_child_process() {
    let files = generate(&crate::e2e::codegen::csharp::CSharpCodegen);
    let test = content(&files, "SampleTests.cs");
    assert_eq!(test.matches("ProcessStartInfo(\"dotnet\")").count(), 1, "{test}");
    assert!(
        test.contains("FullyQualifiedName={GetType().FullName}.Test_ClearsValidators\");"),
        "{test}"
    );
}

#[test]
fn java_moves_the_clearing_case_to_its_own_class_and_forks_per_class() {
    let files = generate(&crate::e2e::codegen::java::JavaCodegen);
    let shared = content(&files, "SampleTest.java");
    let isolated = content(&files, "SampleIsolatedTest.java");
    assert!(!shared.contains("clearValidators"), "{shared}");
    assert!(isolated.contains("class SampleIsolatedTest"), "{isolated}");
    assert!(isolated.contains("clearValidators"), "{isolated}");
    assert!(content(&files, "pom.xml").contains("<reuseForks>false</reuseForks>"));
}

#[test]
fn python_runs_the_clearing_case_in_a_child_pytest() {
    let files = generate(&crate::e2e::codegen::python::PythonE2eCodegen);
    assert!(!content(&files, "test_sample.py").contains("clear_validators"));
    assert!(content(&files, "sample_isolated.py").contains("clear_validators"));
    assert!(content(&files, "test_sample_isolated.py").contains("with_name(\"sample_isolated.py\")"));
}

#[test]
fn ruby_runs_the_clearing_case_in_a_child_rspec() {
    let files = generate(&crate::e2e::codegen::ruby::RubyCodegen);
    assert!(!content(&files, "sample_spec.rb").contains("clear_validators"));
    assert!(content(&files, "sample_isolated.rb").contains("clear_validators"));
    assert!(content(&files, "sample_isolated_spec.rb").contains("'sample_isolated.rb'"));
}

#[test]
fn node_puts_the_clearing_case_in_its_own_test_file() {
    let files = generate(&crate::e2e::codegen::typescript::TypeScriptCodegen);
    assert!(!content(&files, "sample.test.ts").contains("clearValidators"));
    assert!(content(&files, "sample_isolated.test.ts").contains("clearValidators"));
}
