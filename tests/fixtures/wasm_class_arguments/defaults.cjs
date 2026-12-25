const assert = require("node:assert/strict");
const wasm = require("./out/sample_core_wasm.js");

let checked = 0;
for (const settings of [new wasm.WasmSettings(), new wasm.WasmSettings({})]) {
  assert.equal(wasm.isDefaultSettings(settings), true, "differs from the Rust default");
  assert.deepEqual(
    [settings.retries, settings.name, settings.enabled, settings.ratio, settings.inner.label, settings.nickname],
    [3, "x", true, 1.5, "inner", "n"],
  );
  assert.deepEqual(Array.from(settings.tags), ["a"]);
  checked++;
}
// The comparison in Rust does see a difference, and an omitted option keeps its default.
const changed = new wasm.WasmSettings({ retries: 4 });
assert.equal(wasm.isDefaultSettings(changed), false);
assert.equal(changed.name, "x");
checked++;
assert.throws(() => new wasm.WasmSettings({ retires: 4 }), /unknown option `retires`/);
checked++;
console.log(`default_cases=${checked}`);
