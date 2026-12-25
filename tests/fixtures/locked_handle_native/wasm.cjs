const assert = require("node:assert");
const { open, merge, peek } = require("./out/sample_core_wasm.js");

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
  for (const call of [() => right.plus(left), () => right.absorb(left), () => peek(left)]) {
    assert.throws(call, (error) => /busy/.test(String(error)));
  }
  assert.strictEqual(await pending, 1);
  assert.strictEqual(left.current(), 1);
  assert.strictEqual(left.plus(left), 101);
  assert.strictEqual(left.plus(right), 100);
  assert.strictEqual(peek(left), 1);
  assert.throws(
    () => left.absorb(left),
    (error) => /called on/.test(String(error)),
  );
  assert.strictEqual(await merge(left, left), 2);
  const overlapping = [merge(left, right), merge(right, left), right.add(), merge(right, right)];
  assert.strictEqual((await Promise.all(overlapping)).length, 4);
  clearTimeout(watchdog);
  process.stdout.write("ok\n");
})();
