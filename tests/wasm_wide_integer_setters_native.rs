//! alef#1276: a `u64` or `i64` property refuses a BigInt outside its range instead of taking it
//! modulo 2^64, through both the setter and the init object, built and driven from JavaScript.

use alef::backends::wasm::WasmBackend;
use alef::core::backend::Backend;
use alef::core::config::{Language, NewAlefConfig};
use std::path::Path;
use std::process::Command;

const CORE: &str = r#"
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Limits {
    pub pages: Option<u64>,
    pub offset: i64,
}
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

const PROBE: &str = r#"
const assert = require("node:assert");
const { WasmLimits } = require("./out/sample_core_wasm.js");

const limits = new WasmLimits({ pages: 2n ** 64n - 1n, offset: -(2n ** 63n) });
assert.strictEqual(limits.pages, 2n ** 64n - 1n);
assert.strictEqual(limits.offset, -(2n ** 63n));
for (const pages of [2n ** 64n + 1n, -1n, 1]) {
    assert.throws(() => { limits.pages = pages; }, RangeError);
    assert.throws(() => new WasmLimits({ pages }), RangeError);
}
assert.throws(() => { limits.offset = 2n ** 63n; }, RangeError);
assert.strictEqual(limits.pages, 2n ** 64n - 1n);
limits.pages = undefined;
assert.strictEqual(limits.pages, undefined);
console.log("wide integers: passed");
"#;

#[test]
#[ignore = "requires wasm-bindgen, the wasm32-unknown-unknown target, cached Cargo dependencies and Node"]
fn a_bigint_outside_the_field_range_is_refused_in_wasm() {
    let directory = tempfile::tempdir().expect("tempdir");
    let root = directory.path();
    let source = root.join("crates/sample-core/src/lib.rs");
    write(&source, CORE);
    write(
        &root.join("crates/sample-core/Cargo.toml"),
        "[package]\nname = \"sample-core\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\
         [dependencies]\nserde = { version = \"1\", features = [\"derive\"] }\n",
    );
    let api = alef::extract::extractor::extract(&[source.as_path()], "sample_core", "0.1.0", None).expect("extracts");
    let raw: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"wasm\"]\n[[crates]]\nname = \"sample-core\"\n\
         sources = [\"crates/sample-core/src/lib.rs\"]\n[crates.wasm]\noptions_constructors = true\n",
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
    let output = run(Command::new("node").arg("probe.cjs").current_dir(&binding));
    assert_eq!(output, "wide integers: passed\n");
    let declarations = std::fs::read_to_string(binding.join("out/sample_core_wasm.d.ts")).expect("declarations");
    assert!(declarations.contains("set pages("), "{declarations}");
}
