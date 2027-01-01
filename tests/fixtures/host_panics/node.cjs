const assert = require("node:assert");
const core = require("./index.node");

async function main() {
  // The consumer's own `module_exports` and the runtime install both take effect.
  assert.strictEqual(core.ALEF_ASYNC_RUNTIME, true);
  assert.strictEqual(core.consumerHook, true);
  assert.throws(() => core.join(), /settings|missing required parameter/);
  assert.strictEqual(await core.joinLater(undefined, "a", 1), "a");
  const counter = core.openCounter();
  assert.strictEqual(await counter.add(), 0);
  // The runtime installed while the addon loaded has the 16 MiB stacks a deep future needs.
  assert.strictEqual(await core.deepest(), 1);
  process.stdout.write("ok\n");
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
