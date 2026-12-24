const assert = require("node:assert/strict");
const binding = require("./binding.cjs")(require("./index.node"));

let checks = 0;
const check = (actual, expected) => {
  assert.deepStrictEqual(actual, expected);
  checks += 1;
};
const sleep = (millis) => new Promise((resolve) => setTimeout(resolve, millis));
const LONG = 60000;

// Start a call that would run for a minute, abort it, and require the Rust future to be dropped.
async function abandons(start) {
  const before = binding.abandoned();
  const controller = new AbortController();
  const call = start(controller.signal);
  await sleep(50);
  controller.abort();
  await assert.rejects(call, (error) => error.name === "AbortError");
  // A future on the blocking pool is dropped just after the promise rejects.
  for (let attempt = 0; attempt < 100 && binding.abandoned() === before; attempt += 1) await sleep(10);
  check(binding.abandoned(), before + 1);
}

async function main() {
  check(await binding.nap(1), 1);
  check(await binding.nap(1, null), 1);
  check(await binding.nap(1, new AbortController().signal), 1);
  check(binding.finished(), 3);

  const napper = binding.Napper.new();
  await abandons((signal) => binding.nap(LONG, signal));
  await abandons((signal) => binding.Napper.rest(LONG, signal));
  await abandons((signal) => napper.napOnce(LONG, signal));
  await abandons((signal) => napper.napCounted(LONG, signal));

  // The abandoned `&mut self` call released the handle.
  check(await napper.napCounted(1), 1);
  check(await napper.napCounted(1, new AbortController().signal), 2);
  check(napper.naps(), 2);

  const reason = new Error("caller reason");
  const before = binding.finished() + binding.abandoned();
  await assert.rejects(binding.nap(LONG, AbortSignal.abort(reason)), (error) => error === reason);
  check(binding.finished() + binding.abandoned(), before);

  // The caller's own handler keeps working, and a synthetic event cancels nothing.
  const controller = new AbortController();
  let handled = 0;
  controller.signal.onabort = () => {
    handled += 1;
  };
  const call = binding.nap(200, controller.signal);
  controller.signal.dispatchEvent(new Event("abort"));
  check(await call, 200);
  check(handled, 1);

  check(
    Object.keys(binding).filter((name) => name.startsWith("__alef")),
    [],
  );
  console.log(`cancellation: ${checks} checks passed`);
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
