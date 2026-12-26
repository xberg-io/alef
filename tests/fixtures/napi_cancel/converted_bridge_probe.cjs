const assert = require("node:assert");
const addon = require("./index.node");

const seen = [];
const hook = {
  inspect(context) {
    seen.push(context.tagName ?? context.tag_name);
  },
};

const result = addon.process("page", { budget: 7, weights: {}, hook });
assert.strictEqual(result.text, "page 7");
assert.deepStrictEqual(seen, ["page"]);
const engine = new addon.Engine();
assert.strictEqual(engine.run("method", { budget: 8, weights: {}, hook }).text, "method 8");
assert.deepStrictEqual(seen, ["page", "method"]);
console.log("converted bridge: called");
