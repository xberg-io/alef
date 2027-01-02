//! GH#1350: a case that clears a plugin registry runs apart from the rest of its suite.

use crate::core::backend::GeneratedFile;
use crate::e2e::codegen::E2eCodegen;
use crate::e2e::codegen::test_support::generate_files_from_toml;

const CONFIG: &str = r#"
[workspace]
languages = ["go", "java", "python", "node", "ruby", "csharp", "php", "wasm", "elixir", "zig"]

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
    // The test body shares the method's scope with the guard. ~keep
    assert!(
        test.contains("var alefStart = ") && test.contains("using var alefChild = "),
        "{test}"
    );
    assert!(!test.contains("var output = "), "{test}");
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

#[test]
fn php_reruns_only_the_clearing_test_in_a_child_phpunit() {
    let files = generate(&crate::e2e::codegen::php::PhpCodegen);
    let test = content(&files, "SampleTest.php");
    assert_eq!(
        test.matches("getenv('ALEF_ISOLATED_TEST') !== __FUNCTION__").count(),
        1,
        "{test}"
    );
    assert!(
        test.contains("function test_clears_validators(): void\n    {\n        // Clears a process-global"),
        "{test}"
    );
    assert!(content(&files, "run_tests.php").contains("putenv('ALEF_PHP_CONFIG_ARGS='"));
}

#[test]
fn wasm_puts_the_clearing_case_in_its_own_test_file() {
    let files = generate(&crate::e2e::codegen::wasm::WasmCodegen);
    assert!(!content(&files, "sample.test.ts").contains("clearValidators"));
    assert!(content(&files, "sample_isolated.test.ts").contains("clearValidators"));
}

/// `program` without an inherited `GEM_HOME`: one that several Rubies share holds native
/// extensions built for only one of them. The other runners never read it.
fn command(program: &str, args: &[&str]) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    command.args(args).env_remove("GEM_HOME").env_remove("GEM_PATH");
    command
}

/// Run `program` in `directory` and return whether it succeeded, with its output.
fn run(program: &str, args: &[&str], directory: &std::path::Path, env: &[(&str, &str)]) -> (bool, String) {
    let output = command(program, args)
        .envs(env.iter().copied())
        .current_dir(directory)
        .output()
        .expect("runner starts");
    let text = [output.stdout, output.stderr].concat();
    (output.status.success(), String::from_utf8_lossy(&text).into_owned())
}

fn available(program: &str, args: &[&str]) -> bool {
    command(program, args)
        .output()
        .is_ok_and(|output| output.status.success())
}

fn write(root: &std::path::Path, path: &std::path::Path, content: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().expect("parent")).expect("create directory");
    std::fs::write(path, content).expect("write file");
}

/// The whole generated Ruby suite, against a stand-in gem. A file fixture makes `spec_helper`
/// change to the documents directory before the runner starts its child.
#[test]
fn the_ruby_runner_passes_fails_and_skips_with_its_cases() {
    if !available("rspec", &["--version"]) {
        return;
    }
    let config = format!(
        "{CONFIG}\n[crates.e2e.calls.read]\nfunction = \"read\"\nmodule = \"sample\"\n\
         args = [{{ name = \"path\", field = \"input.path\", type = \"file_path\" }}]\n"
    );
    let mut fixtures = fixtures().to_vec();
    fixtures.push(serde_json::json!({
        "id": "reads_a_file", "description": "Read", "category": "plugins", "call": "read",
        "input": {"path": "a.txt"}, "assertions": [{"type": "not_error"}]
    }));
    let files = generate_files_from_toml(&crate::e2e::codegen::ruby::RubyCodegen, &config, &fixtures, &[], &[]);
    assert!(content(&files, "spec_helper.rb").contains("Dir.chdir(_test_documents)"));

    let root = tempfile::tempdir().expect("temporary directory");
    for file in &files {
        write(root.path(), &file.path, &file.content);
    }
    write(root.path(), "test_documents/a.txt".as_ref(), "a");
    write(
        root.path(),
        "e2e/ruby/lib/sample.rb".as_ref(),
        "module Sample\n  def self.process(*) = ENV['ALEF_FAIL'] ? raise('boom') : true\n  \
         def self.read(*) = true\n  def self.clear_validators(*) = ENV['ALEF_FAIL'] ? raise('boom') : nil\nend\n",
    );
    let project = root.path().join("e2e/ruby");
    let args = ["spec/sample_spec.rb", "spec/sample_isolated_spec.rb"];
    // `rspec` puts `lib` on the load path, for the child as well.
    let (passed, output) = run("rspec", &args, &project, &[]);
    assert!(passed, "{output}");
    let (passed, output) = run("rspec", &args[1..], &project, &[("ALEF_FAIL", "1")]);
    assert!(!passed && output.contains("boom"), "{output}");

    write(
        root.path(),
        "e2e/ruby/spec/sample_isolated.rb".as_ref(),
        "RSpec.describe 'x' do\n  it 'is skipped' do\n    skip 'not here'\n  end\nend\n",
    );
    let (passed, output) = run("rspec", &args[1..], &project, &[]);
    assert!(
        passed && output.contains("1 example, 0 failures, 1 pending"),
        "{output}"
    );
}

#[test]
fn the_go_guard_passes_fails_and_skips_with_its_child() {
    if !available("go", &["version"]) {
        return;
    }
    let test = super::isolate_go_test(
        "func Test_Clears(t *testing.T) {\n\tif os.Getenv(\"ALEF_SKIP\") != \"\" {\n\t\tt.Skip(\"not here\")\n\t}\n\t\
         if os.Getenv(\"ALEF_FAIL\") != \"\" {\n\t\tt.Fatal(\"boom\")\n\t}\n}\n",
    );
    let root = tempfile::tempdir().expect("temporary directory");
    write(root.path(), "go.mod".as_ref(), "module x\n\ngo 1.22\n");
    write(
        root.path(),
        "x_test.go".as_ref(),
        &format!("package x\n\nimport (\n\t\"os\"\n\t\"os/exec\"\n\t\"strings\"\n\t\"testing\"\n)\n\n{test}"),
    );
    let args = ["test", "-v", "-count=1", "./..."];
    let (passed, output) = run("go", &args, root.path(), &[]);
    assert!(passed && output.contains("--- PASS: Test_Clears"), "{output}");
    let (passed, output) = run("go", &args, root.path(), &[("ALEF_FAIL", "1")]);
    assert!(!passed && output.contains("boom"), "{output}");
    let (passed, output) = run("go", &args, root.path(), &[("ALEF_SKIP", "1")]);
    assert!(passed && output.contains("--- SKIP: Test_Clears"), "{output}");
}

#[test]
fn the_python_runner_passes_fails_and_skips_with_its_cases() {
    if !available("python3", &["-c", "import pytest"]) {
        return;
    }
    let root = tempfile::tempdir().expect("temporary directory");
    write(
        root.path(),
        "tests/test_sample_isolated.py".as_ref(),
        &super::python_runner("sample", "sample_isolated.py"),
    );
    write(
        root.path(),
        "tests/sample_isolated.py".as_ref(),
        "import os\n\nimport pytest\n\n\ndef test_clears() -> None:\n    if os.environ.get('ALEF_SKIP'):\n        \
         pytest.skip('not here')\n    assert not os.environ.get('ALEF_FAIL')\n",
    );
    let args = ["-m", "pytest", "tests/test_sample_isolated.py"];
    let (passed, output) = run("python3", &args, root.path(), &[]);
    assert!(passed && output.contains("1 passed"), "{output}");
    let (passed, output) = run("python3", &args, root.path(), &[("ALEF_FAIL", "1")]);
    assert!(!passed, "{output}");
    let (passed, output) = run("python3", &args, root.path(), &[("ALEF_SKIP", "1")]);
    assert!(passed && output.contains("1 skipped"), "{output}");
}

#[test]
fn elixir_reruns_only_the_clearing_test_in_a_vm_of_its_own() {
    let files = generate(&crate::e2e::codegen::elixir::ElixirCodegen);
    let test = content(&files, "sample_test.exs");
    assert_eq!(test.matches("System.cmd(").count(), 1, "{test}");
    assert_eq!(
        test.matches("System.get_env(\"ALEF_ISOLATED_TEST\") != \"clears_validators\"")
            .count(),
        1,
        "{test}"
    );
    assert!(
        test.contains("IO.puts(\"ALEF_ISOLATED_OK clears_validators\")"),
        "{test}"
    );
}

#[test]
fn zig_gives_the_clearing_case_a_test_binary_of_its_own() {
    let files = generate(&crate::e2e::codegen::zig::ZigE2eCodegen);
    let shared = content(&files, "sample_test.zig");
    let isolated = content(&files, "sample_registry_clearing_test.zig");
    assert!(!shared.contains("clear_validators"), "{shared}");
    assert!(isolated.contains("clear_validators"), "{isolated}");
    assert!(!isolated.contains("sample.process("), "{isolated}");
    assert!(
        content(&files, "build.zig").contains("sample_registry_clearing_test.zig"),
        "build.zig"
    );
}
