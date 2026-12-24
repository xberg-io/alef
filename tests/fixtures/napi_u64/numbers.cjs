"use strict";

const assert = require("node:assert/strict");
const binding = require("./index.node");

let checks = 0;
const same = (actual, expected) => {
  assert.deepStrictEqual(actual, expected);
  checks += 1;
};
const throws = (call, message) => {
  assert.throws(call, message);
  checks += 1;
};
const rejects = async (promise, message) => {
  await assert.rejects(promise, message);
  checks += 1;
};
// Object fields are read through a spread so that napi's object shape does not matter.
const plain = (value) => ({ ...value });

const inexact = /cannot be returned exactly as a JavaScript number/;

async function main() {
  const accumulator = binding.Accumulator.new(0);
  for (let i = 0; i < 2048; i += 1) accumulator.add(2 ** 52);
  const exact = 2 ** 63;
  same(accumulator.value(), exact);
  same(await accumulator.valueAsync(), exact);
  same(accumulator.maybeValue(), exact);
  same(await accumulator.maybeValueAsync(), exact);
  same(accumulator.history(), [exact]);
  same(accumulator.stats().total, exact);
  same(accumulator.stats().byName, { k: exact });
  same(binding.nested(exact), [[exact]]);
  same(await binding.nestedAsync(exact), [[exact]]);
  same(binding.keyed(exact), { k: exact });
  same(binding.checked(exact), exact);
  same(await binding.checkedAsync(exact), exact);
  same(plain(binding.getConfig(exact)), { key: exact, keyB: exact });
  same(binding.event(exact).amount, exact);
  same(binding.echoOpt(), null);
  same(binding.echoOpt(7), 7);

  // One past 2^63 has no JavaScript number.
  accumulator.add(1);
  throws(() => accumulator.value(), inexact);
  await rejects(accumulator.valueAsync(), inexact);
  throws(() => accumulator.maybeValue(), inexact);
  await rejects(accumulator.maybeValueAsync(), inexact);
  throws(() => accumulator.history(), inexact);
  await rejects(accumulator.historyAsync(), inexact);
  throws(() => accumulator.stats(), inexact);
  await rejects(accumulator.statsAsync(), inexact);
  throws(() => binding.maxU64(), inexact);
  await rejects(binding.maxU64Async(), inexact);
  throws(() => binding.maxUsize(), inexact);
  await rejects(binding.maxUsizeAsync(), inexact);

  throws(() => binding.echo(-1), /outside the u64 range/);
  throws(() => binding.echo(1n), /not an integer number/);

  const seen = [];
  const inspected = [];
  binding.registerScorer({
    name: () => "probe",
    score: (amount, amounts) => {
      seen.push([amount, amounts]);
      return 7;
    },
    scoreAsync: async (amount) => {
      seen.push([amount]);
      return 8;
    },
    inspect: (stats) => {
      inspected.push([stats.total, stats.range]);
      return 9;
    },
  });
  same(binding.runScore(exact), "7");
  same(await binding.runScoreAsync(exact), "8");
  same(seen, [[exact, [exact]], [exact]]);
  same(binding.runInspect(exact), "9");
  same(inspected, [[exact, [exact, exact]]]);
  // A struct argument with a field no number can hold fails before the callback runs.
  throws(() => binding.runInspectMax(), inexact);
  same(inspected.length, 1);

  console.log(`u64 numbers: ${checks} checks passed`);
}

main();
