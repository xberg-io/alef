const assert = require("node:assert/strict");
const binding = require("./index.node");

// Run on Node's default stack: the cancellable sibling must need no more of it than the export does.
(async () => {
  assert.equal(await binding.heavy({}, {}, {}, {}), 0);
  assert.equal(await binding.heavy({ field0: "four" }, {}, {}, {}), 4);
  const cancellation = new binding.__alefCancellation();
  assert.equal(await binding.__alefCancellable_heavy({ field0: "four" }, {}, {}, {}, cancellation), 4);
  console.log("large future: ok");
})().catch((error) => {
  console.error(error);
  process.exitCode = 1;
});
