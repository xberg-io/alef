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
async function abandons(start, afterReject = () => {}) {
  const before = binding.abandoned();
  const controller = new AbortController();
  const call = start(controller.signal);
  await sleep(50);
  controller.abort();
  await assert.rejects(call, (error) => error.name === "AbortError");
  // The future is already dropped, and its handle free, when the promise rejects.
  afterReject();
  check(binding.abandoned(), before + 1);
}

const aborted = (error) => error.name === "AbortError";

// The producer task drops the Rust stream on its own thread, shortly after the abort.
async function drops(expected) {
  const deadline = Date.now() + 20000;
  while (binding.droppedStreams() < expected && Date.now() < deadline) await sleep(5);
  check(binding.droppedStreams(), expected);
}

async function collect(stream) {
  const seen = [];
  for await (const tick of await stream) seen.push(tick.index);
  return seen;
}

async function primitiveStreams(napper) {
  check(await collect(napper.count(1, 2)), [1, 3, 5]);
  check(await collect(binding.count(napper, 1, 2)), [1, 3, 5]);
  await assert.rejects(binding.count(napper, 1, 2, AbortSignal.abort()), aborted);
  checks += 1;
}

async function streams(napper) {
  const ticks = (open, every, signal) => napper.ticks({ open, every }, signal);
  const plain = [];
  for await (const tick of await ticks(0, 1)) {
    plain.push(tick.index);
    if (plain.length === 2) break;
  }
  check(plain, [0, 1]);
  // Nothing cancels a stream without a signal, so only the signalled ones below are counted.
  let dropped = binding.droppedStreams();

  const controller = new AbortController();
  const seen = [];
  await assert.rejects(async () => {
    for await (const tick of await ticks(0, 1, controller.signal)) {
      seen.push(tick.index);
      if (seen.length === 3) controller.abort();
    }
  }, aborted);
  check(seen, [0, 1, 2]);
  await drops((dropped += 1));

  // A read that is already waiting.
  const waiting = new AbortController();
  const stream = await ticks(0, LONG, waiting.signal);
  const read = stream[Symbol.asyncIterator]().next();
  await sleep(50);
  waiting.abort();
  await assert.rejects(read, aborted);
  await drops((dropped += 1));

  // A stream nobody reads, whose producer is blocked on a full buffer.
  const unread = new AbortController();
  await ticks(0, 1, unread.signal);
  await sleep(200);
  check(binding.droppedStreams(), dropped);
  unread.abort();
  await drops((dropped += 1));

  // While the stream is still being opened.
  await abandons((signal) => ticks(LONG, 1, signal));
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
  await abandons(
    (signal) => napper.napCounted(LONG, signal),
    () => check(napper.naps(), 0),
  );

  check(await napper.napCounted(1), 1);
  check(await napper.napCounted(1, new AbortController().signal), 2);
  check(napper.naps(), 2);

  await primitiveStreams(napper);
  await streams(napper);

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
