const assert = require("node:assert/strict");
const binding = require("./binding.cjs")(require("./index.node"));

const sleep = (millis) => new Promise((resolve) => setTimeout(resolve, millis));

async function until(condition, what) {
  for (let attempt = 0; attempt < 500; attempt += 1) {
    if (condition()) return;
    await sleep(10);
  }
  assert.fail(what);
}

async function cancels(name, start) {
  const started = binding.scansStarted();
  const stopped = binding.scansStopped();
  const controller = new AbortController();
  const reason = new Error(`stop ${name}`);
  const call = start(controller.signal);
  await until(() => binding.scansStarted() === started + 1, `${name}: native work never started`);
  controller.abort(reason);
  await assert.rejects(call, (error) => error === reason);
  await until(() => binding.scansStopped() === stopped + 1, `${name}: native work never saw the token`);
}

(async () => {
  assert.equal(await binding.scan("quick"), 5);
  assert.equal(await binding.scan("quick", new AbortController().signal), 5);
  assert.equal(binding.finishedScanCancelled(), false, "a finished call cancelled its token");
  await cancels("scan", (signal) => binding.scan("long", signal));
  await cancels("scanBatch", (signal) => binding.scanBatch(["a", "b"], signal));
  console.log("core cancellation: passed");
})();
