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
// Object fields are read through a spread so that napi's object shape does not matter.
const plain = (value) => ({ ...value });

const k = 0x800000000000002bn;
const max = (1n << 64n) - 1n;

async function main() {
  same(binding.inspectKeys({ key: 42, keyB: k }), "42 Some(9223372036854775851)");
  same(binding.inspectKeys({ key: max, keyB: 0n }), "18446744073709551615 Some(0)");
  same([binding.echo(0n), binding.echo(max), binding.echo(5)], [0n, max, 5n]);
  same([binding.echoOpt(), binding.echoOpt(k)], [null, k]);
  same(await binding.echoAsync(max), max);
  same(binding.echoVec([max, 1n]), [max, 1n]);
  same(await binding.echoVecAsync([k]), [k]);
  same(binding.maxU64(), max);
  same(await binding.maxU64Async(), max);
  same(binding.nested(k), [[k]]);
  same(binding.keyed(k), { k });
  same(binding.checked(k), k);
  same(plain(binding.getConfig(k)), { key: k, keyB: k });
  same(binding.event(k).amount, k);
  same(binding.eventAmount({ type: "Added", amount: max, limit: k }), `${max} Some(${k})`);

  const accumulator = binding.Accumulator.new(k);
  accumulator.add(1n);
  same(accumulator.value(), k + 1n);
  same(await accumulator.valueAsync(), k + 1n);
  same(accumulator.history(), [k + 1n]);

  same(binding.echo(Number.MAX_SAFE_INTEGER), BigInt(Number.MAX_SAFE_INTEGER));
  throws(() => binding.echo(-1n), /negative bigint/);
  throws(() => binding.echo(1n << 64n), /outside the u64 range/);
  throws(() => binding.echo(1n << 200n), /outside the u64 range/);
  throws(() => binding.echo(2 ** 53), /above the safe integer range/);
  throws(() => binding.echo(-1), /negative number/);
  throws(() => binding.echo(1.5), /fractional or non-finite/);
  throws(() => binding.echo("1"), /not a bigint or an integer number/);
  throws(() => binding.inspectKeys({ key: -1n }), /negative bigint/);
  throws(() => binding.inspectKeys({ key: 1, keyB: 2 ** 60 }), /above the safe integer range/);
  throws(() => binding.echoVec([1n, -2n]), /negative bigint/);
  // napi decodes arguments before the promise exists, so a bad one throws at the call.
  throws(() => binding.echoAsync(-1n), /negative bigint/);

  // usize stays a number, so it keeps the exactness rule.
  throws(() => binding.maxUsize(), /cannot be returned exactly/);

  const seen = [];
  const inspected = [];
  binding.registerScorer({
    name: () => "probe",
    score: (amount, amounts) => {
      seen.push([amount, amounts]);
      return 7n;
    },
    scoreAsync: async (amount) => {
      seen.push([amount]);
      return 8n;
    },
    inspect: (stats) => {
      inspected.push([stats.total, stats.range]);
      return 9n;
    },
  });
  same(binding.runScore(max), "7");
  same(await binding.runScoreAsync(max), "8");
  same(seen, [[max, [max]], [max]]);
  same(binding.runInspect(5n), "9");
  same(inspected, [[5n, [5, 5]]]);
  // A struct argument holding a usize no number can hold fails before the callback runs.
  throws(() => binding.runInspectMax(), /cannot be returned exactly/);
  same(inspected.length, 1);

  console.log(`u64 bigint: ${checks} checks passed`);
}

main();
