//! The arguments a generated Node e2e test passes for `Vec<f32>` fields, run against the built
//! addon (#1405): in a DTO, and in a list of DTOs. A map field with float vector values compiles and
//! keeps them as plain arrays (#1411).

#[path = "support/mise_task.rs"]
mod mise_task;

use alef::backends::napi::NapiBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use std::path::Path;
use std::process::Output;

const CORE: &str = include_str!("fixtures/napi_float32/core.rs.txt");

const FIXTURE: &str = r#"{"id":"ranks_documents","description":"ranks documents",
  "input":{"request":{"query":{"data":[1,0],"dim":2},
    "documents":[{"data":[0,1],"dim":2},{"data":[1,0],"dim":2}]}},
  "assertions":[{"type":"not_error"}]}"#;

fn write(root: &Path, relative: &Path, content: &str) {
    let path = root.join(relative);
    std::fs::create_dir_all(path.parent().expect("fixture parent")).expect("fixture directory");
    std::fs::write(path, content).expect("fixture file");
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn prepare(root: &Path) -> (ResolvedCrateConfig, ApiSurface, NewAlefConfig) {
    write(root, Path::new("crates/sample-core/src/lib.rs"), CORE);
    write(
        root,
        Path::new("crates/sample-core/Cargo.toml"),
        "[package]\nname='sample-core'\nversion='0.1.0'\nedition='2024'\n\
         [dependencies]\nserde={version='1',features=['derive']}\n",
    );
    write(root, Path::new("fixtures/contract/rank.json"), FIXTURE);
    let raw: NewAlefConfig = toml::from_str(&format!(
        r#"
[workspace]
languages = ["node"]

[[crates]]
name = "sample-core"
sources = ["crates/sample-core/src/lib.rs"]

[crates.e2e]
fixtures = '{fixtures}'
output = "e2e"

[crates.e2e.packages.node]
name = "sample"

[crates.e2e.call]
function = "rank"
module = "sample"
result_var = "result"

[[crates.e2e.call.args]]
name = "request"
field = "input.request"
type = "json_object"
"#,
        fixtures = root.join("fixtures").display()
    ))
    .expect("configuration");
    let mut config = raw.clone().resolve().expect("resolved configuration").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    config
        .output_paths
        .insert("node".into(), root.join("crates/sample-core-node/src"));
    let source = root.join("crates/sample-core/src/lib.rs");
    let mut api =
        alef::extract::extractor::extract(&[&source], "sample_core", "0.1.0", None).expect("public extraction");
    let scaler = api
        .types
        .iter_mut()
        .find(|typ| typ.name == "Scaler")
        .expect("the wrapper type");
    // Service extraction sets this; it is what makes the backend emit a JavaScript constructor.
    scaler.is_variant_wrapper = true;
    // Only a `&` borrow the binding cannot lend is routed through serde on a method, and the pipeline
    // omits those spellings, so the IR is marked to reach that route's `f32` narrowing.
    let batch = api
        .types
        .iter_mut()
        .filter(|typ| typ.name == "Store")
        .flat_map(|typ| &mut typ.methods)
        .find(|method| method.name == "retained")
        .and_then(|method| method.params.first_mut())
        .expect("the borrowed batch");
    batch.original_type = Some("&'static Weights".to_string());
    // The scaffold adds `napi-build` when the crate has a build script.
    write(
        root,
        Path::new("crates/sample-core-node/build.rs"),
        "fn main() { napi_build::setup(); }\n",
    );
    for file in alef::scaffold::scaffold(&api, &config, &[Language::Node]).expect("canonical scaffold") {
        if file.path.starts_with("crates/sample-core-node")
            || file.path.starts_with(root.join("crates/sample-core-node"))
        {
            write(root, &file.path, &file.content);
        }
    }
    for file in NapiBackend.generate_bindings(&api, &config).expect("complete bindings") {
        write(root, &file.path, &file.content);
    }
    let tasks = mise_task::fixture_config_with_tools(
        "[tasks.build]\nrun='cargo build --jobs 2'\n[tasks.probe]\nrun='node probe.cjs'\n",
        &["node"],
    );
    write(root, Path::new("crates/sample-core-node/mise.toml"), &tasks);
    (config, api, raw)
}

/// The object literal the generated Node test passes to `rank`.
fn generated_argument(config: &ResolvedCrateConfig, api: &ApiSurface, raw: &NewAlefConfig) -> String {
    let e2e = raw.crates[0].e2e.clone().expect("e2e config");
    let (files, error) = alef::e2e::generate_e2e(
        config,
        &e2e,
        Some(&["node".to_string()]),
        &api.types,
        &api.enums,
        &api.functions,
        &api.errors,
    )
    .expect("generation succeeds");
    assert!(error.is_none(), "{error:?}");
    let test = files
        .iter()
        .find(|file| file.path.ends_with("contract.test.ts"))
        .expect("the generated Node test");
    let start = test.content.find("{ documents:").expect("the request literal");
    let mut depth = 0;
    let end = test.content[start..]
        .char_indices()
        .find(|(_, character)| {
            depth += match character {
                '{' => 1,
                '}' => -1,
                _ => 0,
            };
            depth == 0
        })
        .expect("the end of the literal")
        .0;
    test.content[start..=start + end].to_string()
}

#[test]
#[ignore = "requires cached Cargo NAPI dependencies, Node and mise"]
fn generated_float32_arguments_are_accepted_by_the_addon() {
    let directory = tempfile::tempdir().expect("native fixture");
    let (config, api, raw) = prepare(directory.path());
    let argument = generated_argument(&config, &api, &raw);
    assert_eq!(argument.matches("Float32Array.from(").count(), 3, "{argument}");

    let binding = directory.path().join("crates/sample-core-node");
    let built = mise_task::mise_run_without_lock(&binding, "build")
        .env_remove("CARGO_TARGET_DIR")
        .env("RUSTC_WRAPPER", "")
        .output()
        .expect("native build");
    assert_success(&built);
    let library = format!(
        "target/debug/{}sample_core_node{}",
        std::env::consts::DLL_PREFIX,
        std::env::consts::DLL_SUFFIX
    );
    std::fs::copy(binding.join(library), binding.join("index.node")).expect("native addon");
    let probe = format!(
        "const {{ rank, echoWeights, ownedMap, scalarMap, borrowedMap, sortedMap, optionalMap, optionalBorrowedMap, checkedMap, laterMap, Store, Scaler }} = require('./index.node');\n\
         const weights = {{ byName: {{ a: [0.5] }}, sorted: {{ b: [0.25] }}, rows: {{ c: [[1.5], []] }}, scalars: {{ f: 0.5 }} }};\n\
         console.log(JSON.stringify(rank({argument})));\n\
         console.log(JSON.stringify(echoWeights(weights)));\n\
         console.log(JSON.stringify(echoWeights({{ ...weights, maybe: {{ d: [2] }} }}).maybe));\n\
         const map = {{ a: [0.5] }};\n\
         for (const call of [ownedMap, borrowedMap, sortedMap, optionalMap, checkedMap]) console.log(JSON.stringify(call(map)));\n\
         console.log(JSON.stringify([scalarMap({{ f: 0.5 }}), optionalBorrowedMap({{ f: 0.25 }})]));\n\
         const store = Store.open(map);\n\
         console.log(JSON.stringify([store.items(), store.merged({{ b: [1.5] }}).b]));\n\
         const extra = {{ b: [1.5] }};\n\
         console.log(JSON.stringify(store.weighted(extra, Float32Array.from([2]), 0.5, [weights]).b));\n\
         console.log(JSON.stringify(store.retained(weights, {{ a: [1.5] }}, Float32Array.from([2]), 0.5).a));\n\
         console.log(JSON.stringify(new Scaler(map, 0.25).weights()));\n\
         laterMap(map).then((later) => console.log(JSON.stringify(later)));\n"
    );
    write(&binding, Path::new("probe.cjs"), &probe);
    let output = mise_task::mise_run_without_lock(&binding, "probe")
        .output()
        .expect("Node runtime");
    assert_success(&output);
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "[0,1]\n\
         {\"byName\":{\"a\":[0.5]},\"sorted\":{\"b\":[0.25]},\"rows\":{\"c\":[[1.5],[]]},\"scalars\":{\"f\":0.5}}\n\
         {\"d\":[2]}\n\
         {\"a\":[0.5]}\n\
         {\"a\":[0.5]}\n\
         {\"a\":[0.5]}\n\
         {\"a\":[0.5]}\n\
         {\"a\":[0.5]}\n\
         [{\"f\":0.5},{\"f\":0.25}]\n\
         [{\"a\":[0.5]},[1.5]]\n\
         [1.5,2.5]\n\
         [1.5,2.5]\n\
         {\"a\":[0.75]}\n\
         {\"a\":[0.5]}\n"
    );
}
