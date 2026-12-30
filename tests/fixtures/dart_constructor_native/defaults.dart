import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show ExternalLibrary, Int64List;
import 'lib/src/range_sample.dart';
import 'lib/src/range_sample_bridge_generated/frb_generated.dart';
import 'lib/src/range_sample_bridge_generated/lib.dart';

Future<void> main(List<String> args) async {
  await RustLib.init(externalLibrary: ExternalLibrary.open(args.single));
  var checked = 0;
  if (!await RangeSampleBridge.isDefaultSettings(Settings())) {
    throw StateError('Settings() differs from the Rust default');
  }
  checked++;
  if (await RangeSampleBridge.isDefaultSettings(Settings(retries: 4))) {
    throw StateError('a changed scalar still compares equal');
  }
  checked++;
  if (await RangeSampleBridge.isDefaultSettings(Settings(inner: Inner(size: 9)))) {
    throw StateError('a changed nested field still compares equal');
  }
  checked++;
  if (!await RangeSampleBridge.isDefaultComputed(Computed())) {
    throw StateError('Computed() differs from the Rust default');
  }
  checked++;
  if (!await RangeSampleBridge.isDefaultWrapper(Wrapper())) {
    throw StateError('Wrapper() differs from the Rust default');
  }
  checked++;
  final unset = await RangeSampleBridge.describeOptionals(Computed(maybe: null, depth: null, label: null));
  if (unset != 'None None None') {
    throw StateError('an explicit null was replaced by the default: $unset');
  }
  checked++;
  // An `int` literal and an empty list take the field's type, not `Object?`.
  final scaled = await RangeSampleBridge.describeScaled(Computed(scale: 1, names: []));
  final unscaled = await RangeSampleBridge.describeScaled(Computed(scale: null, names: null));
  if (scaled != 'Some(1.0) Some([])' || unscaled != 'None None') {
    throw StateError('a nullable argument changed: $scaled / $unscaled');
  }
  checked++;
  if (await RangeSampleBridge.isDefaultComputed(Computed(limit: BigInt.one))) {
    throw StateError('a changed BigInt still compares equal');
  }
  checked++;
  final tally = await RangeSampleBridge.describeTally();
  if (tally != 'TallyConfig { start: 1, offset: -2, step: 3ms, marks: [4], wide_marks: [5] }') {
    throw StateError('the default config differs from the Rust default: $tally');
  }
  checked++;
  final int counted = await RangeSampleBridge.countOf(['a', 'b']);
  final BigInt? next = await RangeSampleBridge.nextCount(count: BigInt.from(counted));
  if (next != BigInt.from(3) || await RangeSampleBridge.nextCount() != null) {
    throw StateError('a number changed at the boundary: $counted $next');
  }
  checked++;
  final Map<String, int> tallies = await RangeSampleBridge.echoTallies({'a': 1});
  final List<int?> gaps = await RangeSampleBridge.echoGaps([1, null]);
  if (tallies['a'] != 1 || gaps.length != 2 || gaps[0] != 1 || gaps[1] != null) {
    throw StateError('a collection changed at the boundary: $tallies $gaps');
  }
  checked++;
  final sorted = await RangeSampleBridge.sortedTallies({'b': 2});
  final maybe = await RangeSampleBridge.maybeTallies(tallies: null);
  final borrowed = await RangeSampleBridge.borrowedGaps([null, 3]);
  final rows = await RangeSampleBridge.echoRows([Int64List.fromList([4])]);
  final checkedGaps = await RangeSampleBridge.checkedGaps(gaps: [5, null]);
  if (sorted['b'] != 2 || maybe != null || borrowed[1] != 3 || rows[0][0] != BigInt.from(4) || checkedGaps![0] != 5) {
    throw StateError('a nested number changed: $sorted $maybe $borrowed $rows $checkedGaps');
  }
  checked++;
  final counter = await openCounter();
  final seen = await counter.seen();
  final total = await counter.add(gaps: [1, null, 2]);
  final merged = await Counter.merge(tallies: {'a': 9});
  if (seen[0] != BigInt.from(7) || await counter.last() != BigInt.zero || total['total'] != 3 || merged[0] != 9) {
    throw StateError('an opaque method changed a number: $seen $total $merged');
  }
  checked++;
  try {
    await RangeSampleBridge.echoGaps([-1]);
    throw StateError('a negative u32 was accepted');
  } catch (error) {
    if (!error.toString().contains('outside the valid u32 range')) rethrow;
  }
  checked++;
  print('default_cases=$checked');
}
