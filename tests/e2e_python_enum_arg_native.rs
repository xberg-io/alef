//! Compile the PyO3 binding generated for a crate whose functions take scalar enums, then run the
//! Python e2e tests generated for it against that binding and its public package.

use alef::backends::pyo3::Pyo3Backend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use alef::e2e::codegen::{E2eCodegen, python::PythonE2eCodegen};
use alef::e2e::config::E2eConfig;
use alef::e2e::fixture::{Fixture, FixtureGroup};
use std::path::{Path, PathBuf};
use std::process::Command;

const CORE: &str = r#"
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbedRole {
    Query,
    #[default]
    Document,
    #[serde(rename = "as-is")]
    Raw,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmbedConfig {
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Pooling {
    #[default]
    Mean,
    Window { size: u32 },
}

pub fn pool(pooling: Pooling) -> String {
    match pooling {
        Pooling::Mean => "mean".to_string(),
        Pooling::Window { size } => format!("window:{size}"),
    }
}

fn wire(role: EmbedRole) -> &'static str {
    match role {
        EmbedRole::Query => "query",
        EmbedRole::Document => "document",
        EmbedRole::Raw => "as-is",
    }
}

pub fn embed(config: EmbedConfig, role: EmbedRole) -> String {
    format!("{}:{}", wire(role), config.name)
}

pub fn embed_all(roles: Vec<EmbedRole>) -> String {
    roles.into_iter().map(wire).collect::<Vec<_>>().join(",")
}
"#;

const E2E: &str = r#"
[call]
function = "embed"
module = "sample_core"
result_var = "result"
result_is_simple = true
args = [
  { name = "config", field = "input.config", type = "json_object" },
  { name = "role", field = "input.role", type = "json_object", element_type = "EmbedRole" },
]

[call.overrides.python]
options_type = "EmbedConfig"
options_via = "from_json"
from_json_module = "sample_core._sample_core"

[calls.embed_all]
function = "embed_all"
module = "sample_core"
result_var = "result"
result_is_simple = true
args = [{ name = "roles", field = "input.roles", type = "json_object", element_type = "EmbedRole" }]

[calls.pool]
function = "pool"
module = "sample_core"
result_var = "result"
result_is_simple = true
args = [{ name = "pooling", field = "input.pooling", type = "json_object", element_type = "Pooling" }]
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn fixtures() -> Vec<Fixture> {
    let fixture = |id: &str, call: Option<&str>, input: serde_json::Value, expected: &str| {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "description": id,
            "category": "enums",
            "call": call,
            "input": input,
            "assertions": [{ "type": "equals", "value": expected }],
        }))
        .expect("fixture")
    };
    vec![
        fixture(
            "scalar_wire_value",
            None,
            serde_json::json!({ "config": { "name": "fast" }, "role": "document" }),
            "document:fast",
        ),
        fixture(
            "renamed_wire_value",
            None,
            serde_json::json!({ "config": { "name": "fast" }, "role": "as-is" }),
            "as-is:fast",
        ),
        fixture(
            "list_of_wire_values",
            Some("embed_all"),
            serde_json::json!({ "roles": ["query", "as-is"] }),
            "query,as-is",
        ),
        fixture(
            "data_enum_unit_wire_value",
            Some("pool"),
            serde_json::json!({ "pooling": "mean" }),
            "mean",
        ),
    ]
}

#[test]
#[ignore = "requires Cargo PyO3 dependencies and Python"]
fn should_run_the_generated_python_tests_when_arguments_are_enum_wire_values() {
    let root = tempfile::tempdir().expect("tempdir");
    let source = root.path().join("crates/sample-core/src/lib.rs");
    write(&source, CORE);
    write(
        &root.path().join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"python\"]\n\
         [[crates]]\nname = \"sample-core\"\nsources = [\"crates/sample-core/src/lib.rs\"]\n\
         [crates.package_metadata]\nauthors = [\"Sample Author\"]\nlicense = \"MIT\"\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.path().to_path_buf());
    // Serde support is read from the binding crate's manifest, so the scaffold is written first.
    config
        .output_paths
        .insert("python".into(), root.path().join("crates/sample-core-py/src"));

    let mut manifest = None;
    let mut package = None;
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Python]).expect("scaffolds");
    for file in &scaffold {
        write(&root.path().join(&file.path), &file.content);
    }
    let bindings = Pyo3Backend.generate_bindings(&api, &config).expect("generates");
    let public_api = Pyo3Backend.generate_public_api(&api, &config).expect("public api");
    for file in scaffold.into_iter().chain(bindings).chain(public_api) {
        let path = root.path().join(&file.path);
        write(&path, &file.content);
        if path.ends_with("Cargo.toml") && file.content.contains("[lib]") {
            write(&path, &format!("{}\n[workspace]\n", file.content));
            manifest = Some(path);
        } else if path.ends_with("__init__.py") {
            package = path.parent().map(Path::to_path_buf);
        }
    }
    let manifest = manifest.expect("binding manifest");
    let package = package.expect("public package");

    let target = std::env::var_os("ALEF_ENUM_ARG_TARGET_DIR").map_or_else(|| root.path().join("target"), PathBuf::from);
    let build = Command::new("cargo")
        .args(["build", "--quiet", "--manifest-path"])
        .arg(&manifest)
        .env("CARGO_TARGET_DIR", &target)
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", "")
        .env("PYO3_BUILD_EXTENSION_MODULE", "1")
        // An extension module leaves the interpreter's symbols to be resolved at load time.
        .env(
            "RUSTFLAGS",
            if cfg!(target_os = "macos") {
                "-Clink-arg=-undefined -Clink-arg=dynamic_lookup"
            } else {
                ""
            },
        )
        .output()
        .expect("spawns cargo");
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let library = std::fs::read_dir(target.join("debug"))
        .expect("build output")
        .map(|entry| entry.expect("entry").path())
        .find(|path| {
            path.extension()
                .is_some_and(|ext| ext == std::env::consts::DLL_EXTENSION)
        })
        .expect("the extension library");
    std::fs::copy(library, package.join("_sample_core.so")).expect("extension");

    let e2e_config: E2eConfig = toml::from_str(E2E).expect("e2e configuration");
    let groups = [FixtureGroup {
        category: "enums".to_string(),
        fixtures: fixtures(),
    }];
    let generated = PythonE2eCodegen
        .generate(
            &groups,
            &e2e_config,
            &config,
            &api.types,
            &api.enums,
            &api.functions,
            &api.errors,
        )
        .expect("e2e tests");
    let test_file = generated
        .iter()
        .find(|file| file.path.ends_with("test_enums.py"))
        .expect("generated test file");
    write(&root.path().join("test_enums.py"), &test_file.content);

    let run = Command::new("python3")
        .args([
            "-c",
            "import runpy\n\
             scope = runpy.run_path('test_enums.py')\n\
             tests = [value for name, value in scope.items() if name.startswith('test_')]\n\
             for test in tests:\n    test()\n\
             print(len(tests))\n",
        ])
        .env("PYTHONPATH", package.parent().expect("package root"))
        .current_dir(root.path())
        .output()
        .expect("spawns python");
    assert_eq!(
        String::from_utf8_lossy(&run.stdout),
        "4\n",
        "{}\n{}",
        String::from_utf8_lossy(&run.stderr),
        test_file.content
    );
}
