const assert = require("node:assert");
const { open, merge, held, release } = require("./index.node");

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
  assert.ok(Date.now() - started < 300, "a synchronous method must not wait");
  release();
  assert.strictEqual(await pending, 1);
  assert.strictEqual(left.current(), 1);
  assert.strictEqual(await merge(left, left), 2);
  const overlapping = [merge(left, right), merge(right, left), right.add(), merge(right, right)];
  assert.strictEqual((await Promise.all(overlapping)).length, 4);
  clearTimeout(watchdog);
  process.stdout.write("ok\n");
})();
