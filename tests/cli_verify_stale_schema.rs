//! `alef verify` failing only on a stale vendored `alef.toml` schema must say so, not blame
//! bindings, versions or snippet coverage. Asserted against the real binary's exit message.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

fn run_alef(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_alef"))
        .current_dir(root)
        .args(args)
        .output()
        .unwrap_or_else(|error| panic!("run alef {args:?}: {error}"))
}

const FIXTURE_ALEF_TOML: &str = r#"
[workspace]
languages = ["python"]

[workspace.package_metadata]
license = "MIT"

[[crates]]
name = "schema-fixture"
sources = ["src/lib.rs"]
version_from = "Cargo.toml"

[crates.python]
module_name = "schema_fixture"

[crates.python.stubs]
output = "packages/python/schema_fixture"
"#;

#[test]
fn verify_names_a_stale_vendored_schema_as_the_cause_of_its_failure() {
    let dir = tempfile::tempdir().expect("temporary workspace");
    let root = dir.path().canonicalize().unwrap_or_else(|_| dir.path().to_path_buf());
    fs::create_dir_all(root.join("src")).expect("create src");
    fs::write(
        root.join("src/lib.rs"),
        "pub fn greet(name: String) -> String {\n    name\n}\n",
    )
    .expect("source");
    fs::write(
        root.join("Cargo.toml"),
        "[package]\nname = \"schema-fixture\"\nversion = \"0.1.0\"\nedition = \"2024\"\nlicense = \"MIT\"\n",
    )
    .expect("manifest");
    fs::write(root.join("alef.toml"), FIXTURE_ALEF_TOML).expect("config");
    std::fs::write(root.join("LICENSE"), "license text\n").expect("write LICENSE");
    assert!(run_alef(&root, &["all", "--skip-frb"]).status.success(), "alef all");
    let clean = run_alef(&root, &["verify"]);
    assert!(clean.status.success(), "{}", String::from_utf8_lossy(&clean.stderr));

    fs::create_dir_all(root.join("schemas")).expect("create schemas");
    fs::write(root.join("schemas/alef.schema.json"), "{\"properties\": {}}\n").expect("stale schema");
    let output = run_alef(&root, &["verify"]);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(!output.status.success(), "a stale schema must still fail verify");
    assert!(
        stderr.contains("schemas/alef.schema.json") && stderr.contains("alef schema --output"),
        "the error must name the schema and its remedy:\n{stderr}"
    );
    assert!(
        !stderr.contains("snippet coverage"),
        "the error must not blame something else:\n{stderr}"
    );
}
