const assert = require("node:assert/strict");
const wasm = require("./out/sample_core_wasm.js");

const inner = new wasm.WasmInner({ label: "mine" });
const settings = new wasm.WasmSettings({ retries: 7, inner });
const engine = wasm.createEngine(10);
let checked = 0;
function twice(label, call, expected) {
  assert.deepEqual([call(), call()], [expected, expected], label);
  checked++;
}

twice("required argument", () => wasm.describe(settings), "7 mine");
twice("optional argument", () => wasm.describeOptional(settings), "7 mine");
twice("optional opaque argument", () => wasm.engineBias(engine), 10);
twice("method argument", () => engine.run(settings), 17);
// `inner` was passed to the options constructor above.
twice("constructor option", () => new wasm.WasmSettings({ inner }).inner.label, "mine");
assert.equal(inner.label, "mine");

assert.equal(wasm.describeOptional(undefined), "none");
assert.equal(wasm.engineBias(null), 0);
assert.throws(() => wasm.describeOptional(engine), /expected an instance of WasmSettings/);
assert.throws(() => wasm.engineBias(settings), /expected an instance of WasmEngine/);
assert.equal(wasm.describe(settings), "7 mine", "a rejected call must not consume anything");
assert.equal(engine.run(settings), 17);
checked++;
console.log(`reuse_cases=${checked}`);
