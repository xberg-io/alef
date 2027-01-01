//! Maps with integer keys survive the trip through a wasm binding, which builds them as plain
//! objects and so hands their keys back as strings.

use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"
use std::collections::{BTreeMap, HashMap};
use std::time::Duration;

#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Table {
    pub named: HashMap<u32, String>,
    pub maybe: Option<BTreeMap<i32, u32>>,
    pub listed: Vec<HashMap<u16, u32>>,
    pub nested: HashMap<String, HashMap<u32, u32>>,
    pub waits: HashMap<u32, Duration>,
    pub flags: HashMap<bool, u32>,
}

pub fn describe(value: Table) -> String {
    let named: BTreeMap<_, _> = value.named.iter().collect();
    let listed: Vec<BTreeMap<_, _>> = value.listed.iter().map(|map| map.iter().collect()).collect();
    let nested: BTreeMap<_, BTreeMap<_, _>> =
        value.nested.iter().map(|(key, map)| (key, map.iter().collect())).collect();
    let waits: BTreeMap<_, _> = value.waits.iter().map(|(key, wait)| (key, wait.as_millis())).collect();
    let flags: BTreeMap<_, _> = value.flags.iter().collect();
    format!("{named:?} {:?} {listed:?} {nested:?} {waits:?} {flags:?}", value.maybe)
}

/// A map that arrives as an argument rather than as a field.
pub fn total(counts: HashMap<u32, u32>) -> u32 {
    counts.iter().map(|(key, count)| key * count).sum()
}

pub fn echo(value: Table) -> Table {
    value
}
"#;

const PROBE: &str = r#"
const assert = require("node:assert");
const binding = require("./out/sample_core_wasm.js");

const table = binding.WasmTable.default ? binding.WasmTable.default() : new binding.WasmTable();
table.named = { 7: "a" };
table.maybe = { "-2": 3 };
table.listed = [{ 4: 5 }];
table.nested = { x: { 6: 8 } };
table.waits = { 9: 10 };
table.flags = { true: 1 };
const expected = '{7: "a"} Some({-2: 3}) [{4: 5}] {"x": {6: 8}} {9: 10} {true: 1}';
assert.strictEqual(binding.describe(table), expected);

// What the binding hands out has to be readable when it is handed back.
const again = binding.echo(table);
assert.strictEqual(binding.describe(again), expected);
assert.strictEqual(binding.total({ 2: 3, 4: 5 }), 26);
assert.strictEqual(binding.total(new Map([[2, 3]])), 6);
console.log("map keys: passed");
"#;

fn write(path: &Path, content: &str) {
    std::fs::create_dir_all(path.parent().expect("parent")).expect("fixture directories");
    std::fs::write(path, content).expect("fixture file");
}

fn run(command: &mut Command) -> String {
    let output = command.output().expect("spawns");
    assert!(
        output.status.success(),
        "{command:?}: {}\n{}\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    String::from_utf8(output.stdout).expect("UTF-8 output")
}

#[test]
#[ignore = "requires wasm-bindgen, the wasm32-unknown-unknown target, cached Cargo dependencies and Node"]
fn integer_keyed_maps_keep_their_entries_in_wasm() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\nserde_json = \"1\"\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"wasm\"]\n[[crates]]\nname = \"sample-core\"\n\
         sources = [\"crates/sample-core/src/lib.rs\"]\n",
    )
    .expect("configuration");
    let mut config = raw.resolve().expect("resolves").remove(0);
    config.workspace_root = Some(root.to_path_buf());
    let scaffold = alef::scaffold::scaffold(&api, &config, &[Language::Wasm]).expect("scaffolds");
    let bindings = WasmBackend.generate_bindings(&api, &config).expect("generates");
    for file in scaffold.into_iter().chain(bindings) {
        write(&root.join(&file.path), &file.content);
    }

    let binding = root.join("crates/sample-core-wasm");
    // The CLI only reads the output of the wasm-bindgen release it was built from.
    let version = run(Command::new("wasm-bindgen").arg("--version"));
    let version = version.split_whitespace().nth(1).expect("CLI version");
    let manifest = binding.join("Cargo.toml");
    let content = std::fs::read_to_string(&manifest).expect("manifest");
    let pinned = content.replace("wasm-bindgen = \"0.2\"", &format!("wasm-bindgen = \"={version}\""));
    assert_ne!(pinned, content, "the manifest no longer names wasm-bindgen as expected");
    write(&manifest, &format!("{pinned}\n[workspace]\n"));
    run(Command::new("cargo")
        .args(["build", "--target", "wasm32-unknown-unknown"])
        .current_dir(&binding)
        .env("CARGO_TARGET_DIR", binding.join("target"))
        .env("CARGO_INCREMENTAL", "0")
        .env("RUSTC_WRAPPER", ""));
    run(Command::new("wasm-bindgen")
        .args(["--target", "nodejs", "--out-dir", "out"])
        .arg(binding.join("target/wasm32-unknown-unknown/debug/sample_core_wasm.wasm"))
        .current_dir(&binding));
    // The scaffolded package is an ES module; this output is CommonJS.
    write(&binding.join("out/package.json"), "{\"type\": \"commonjs\"}\n");
    write(&binding.join("probe.cjs"), PROBE);
    assert_eq!(
        run(Command::new("node").arg("probe.cjs").current_dir(&binding)),
        "map keys: passed\n"
    );
}
