const assert = require("node:assert/strict");
const { App } = require("./index-wrapper.cjs");
const native = require("./index.js");

let checks = 0;
const check = (actual, expected) => {
  assert.deepStrictEqual(actual, expected);
  checks += 1;
};
const sleep = (millis) => new Promise((resolve) => setTimeout(resolve, millis));
const LONG = 60000;

async function abandons(start) {
  const before = native.abandoned();
  const controller = new AbortController();
  const call = start(controller.signal);
  await sleep(50);
  controller.abort();
  await assert.rejects(call, (error) => error.name === "AbortError");
  check(native.abandoned(), before + 1);
}

async function main() {
  const paths = [];
  const handler = async (error, request) => {
    paths.push(request.path);
    return { status: 7 };
  };

  const app = new App().registerRoute("/a", handler);
  await app.run(1);
  check(paths, ["/a"]);
  check(native.handled(), 7);
  check(native.finished(), 1);

  const signalled = App.new();
  signalled.route("/b")(handler);
  await signalled.run(1, new AbortController().signal);
  check(paths, ["/a", "/b"]);
  check(native.handled(), 14);
  check(native.finished(), 2);

  await abandons((signal) => new App().run(LONG, signal));
  await abandons((signal) => new App().drain(LONG, signal));
  // The signal also ends a run that is waiting for a handler that never answers.
  await abandons((signal) => new App().registerRoute("/c", () => new Promise(() => {})).run(1, signal));
  await abandons((signal) => native.appRun([], LONG, signal));
  await abandons((signal) => native.appDrain([], LONG, signal));

  const before = native.finished() + native.abandoned();
  const reason = new Error("caller reason");
  await assert.rejects(new App().run(LONG, AbortSignal.abort(reason)), (error) => error === reason);
  check(native.finished() + native.abandoned(), before);

  await new App().drain(1);
  check(native.finished(), 3);
  await native.appRun([], 1);
  check(native.finished(), 4);
  check(
    Object.keys(native).filter((name) => name.startsWith("__alef")),
    [],
  );
  console.log(`service cancellation: ${checks} checks passed`);
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
