const assert = require("node:assert");
const { open, merge } = require("./out/sample_core_wasm.js");

const watchdog = setTimeout(() => process.exit(2), 60_000);

(async () => {
  const left = open();
  const right = open();
  const pending = left.add();
  for (let turn = 0; turn < 5; turn++) await null;
  assert.throws(
    () => left.current(),
    (error) => /busy/.test(String(error)),
  );
  assert.strictEqual(await pending, 1);
  assert.strictEqual(left.current(), 1);
  assert.strictEqual(await merge(left, left), 2);
  const overlapping = [merge(left, right), merge(right, left), right.add(), merge(right, right)];
  assert.strictEqual((await Promise.all(overlapping)).length, 4);
  clearTimeout(watchdog);
  process.stdout.write("ok\n");
})();
