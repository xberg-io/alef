const assert = require("node:assert");
const core = require("./index.node");

// The `turbo` feature is off, so neither enum has its gated variant.
assert.strictEqual(core.run("Fast"), "Fast");
assert.throws(() => core.run("Turbo"), /Turbo/);
assert.strictEqual(core.Mode.Turbo, undefined);
assert.strictEqual(core.tail(), "Fast");
process.stdout.write("ok\n");
