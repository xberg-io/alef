const assert = require("node:assert");
const { open, merge, peek, held, release } = require("./index.node");

const watchdog = setTimeout(() => {
  process.stderr.write("hung\n");
  process.kill(process.pid, "SIGKILL");
}, 60_000);

(async () => {
  const left = open();
  const right = open();
  const pending = left.add();
  while (!held()) await new Promise((resolve) => setTimeout(resolve, 1));
  const started = Date.now();
  assert.throws(() => left.current(), /busy/);
  assert.throws(() => right.plus(left), /busy/);
  assert.throws(() => right.absorb(left), /busy/);
  assert.throws(() => peek(left), /busy/);
  assert.ok(Date.now() - started < 300, "a synchronous method must not wait");
  release();
  assert.strictEqual(await pending, 1);
  assert.strictEqual(left.current(), 1);
  assert.strictEqual(left.plus(left), 101);
  assert.strictEqual(left.plus(right), 100);
  assert.strictEqual(peek(left), 1);
  assert.throws(() => left.absorb(left), /called on/);
  assert.strictEqual(await merge(left, left), 2);
  const overlapping = [merge(left, right), merge(right, left), right.add(), merge(right, right)];
  assert.strictEqual((await Promise.all(overlapping)).length, 4);
  clearTimeout(watchdog);
  process.stdout.write("ok\n");
})();
