const assert = require("node:assert");
const binding = require("./index.node");

const expected = JSON.parse(binding.fromSerde("de"));
assert.deepStrictEqual(JSON.parse(binding.describe({ targetLang: "de" })), expected);
assert.strictEqual(expected.max_segment_chars, 16000);

const set = JSON.parse(
  binding.describe({
    targetLang: "de",
    preserveMarkup: true,
    maxSegmentChars: 5,
    ratio: 0.25,
    label: "",
    mode: "Slow",
    fallbackMode: "Fast",
    retries: 0,
    timeout: 1,
    tags: [],
    limits: { depth: 4 },
  }),
);
assert.deepStrictEqual(set, {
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
// A default the binding cannot spell leaves the field required.
assert.throws(() => binding.describeShaped({}), /mixed/i);
console.log("serde defaults: passed");
