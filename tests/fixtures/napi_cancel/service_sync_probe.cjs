const assert = require("node:assert/strict");
const { App } = require("./index-wrapper.cjs");
const native = require("./index.js");

async function main() {
  await new App().run(1);
  await new App().drain(2);
  assert.equal(native.finished(), 3);
  await assert.rejects(native.appRun([], 4, AbortSignal.abort()), (error) => error.name === "AbortError");
  assert.equal(native.finished(), 3);
  console.log("sync service: ok");
}

main().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
