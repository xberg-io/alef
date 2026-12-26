const assert = require("node:assert");
const binding = require("./out/sample_core_wasm.js");

const { WasmTranslationConfig, WasmLimits, WasmMode, describe, fromSerde } = binding;
const expected = JSON.parse(fromSerde("de"));
assert.strictEqual(expected.max_segment_chars, 16000);
// Every argument with a serde default is left out; `limits` is a class and stays required.
const omitted = new WasmTranslationConfig(
  "de",
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  undefined,
  new WasmLimits(),
);
assert.deepStrictEqual(JSON.parse(describe(omitted)), expected);

const set = new WasmTranslationConfig(
  "de",
  true,
  5,
  0.25,
  "",
  WasmMode.Slow,
  WasmMode.Fast,
  0,
  [],
  new WasmLimits(4),
  1n,
);
assert.deepStrictEqual(JSON.parse(describe(set)), {
  target_lang: "de",
  preserve_markup: true,
  max_segment_chars: 5,
  ratio: 0.25,
  label: "",
  mode: "Slow",
  fallback_mode: "Fast",
  retries: 0,
  timeout: 1,
  tags: [],
  limits: { depth: 4 },
});
console.log("serde defaults: passed");
