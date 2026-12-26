const assert = require("node:assert/strict");
const binding = require("./binding.cjs")(require("./index.node"));

const sleep = (millis) => new Promise((resolve) => setTimeout(resolve, millis));

async function main() {
  const controller = new AbortController();
  const seen = [];
  await assert.rejects(
    async () => {
      const stream = await binding.Napper.new().ticks(7, controller.signal);
      for await (const tick of stream) {
        seen.push(tick.index);
        if (seen.length === 3) controller.abort();
      }
    },
    (error) => error.name === "AbortError",
  );
  assert.deepStrictEqual(seen, [7, 8, 9]);

  // The producer task drops the Rust stream on its own thread, shortly after the abort.
  const deadline = Date.now() + 20000;
  while (binding.droppedStreams() < 1 && Date.now() < deadline) await sleep(5);
  assert.strictEqual(binding.droppedStreams(), 1);
  console.log("converted stream: cancelled");
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
