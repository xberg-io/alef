import 'dart:io' show exit;

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show ExternalLibrary, Uint64List;
import 'lib/src/range_sample.dart';
import 'lib/src/range_sample_bridge_generated/frb_generated.dart';
import 'lib/src/range_sample_bridge_generated/lib.dart';

var checked = 0;
final failures = <String>[];

Limits limits({
  int maxItems = 1,
  int? maxDepth = 2,
  List<int> shards = const [3],
  int timeout = 4,
  BigInt? maxBytes,
  int narrow = 6,
  int tiny = 7,
}) => Limits(
  maxItems: BigInt.from(maxItems),
  maxDepth: maxDepth == null ? null : BigInt.from(maxDepth),
  shards: Uint64List.fromList(shards),
  timeout: timeout,
  maxBytes: maxBytes ?? BigInt.from(5),
  narrow: narrow,
  tiny: tiny,
);

Future<void> accepts(String label, Future<String> Function() call, String expected) async {
  checked++;
  try {
    final actual = await call();
    if (actual != expected) failures.add('$label: expected "$expected", got "$actual"');
  } catch (error) {
    failures.add('$label: a valid value failed: $error');
  }
}

Future<void> rejects(String label, Future<String> Function() call, String expected) async {
  checked++;
  try {
    final actual = await call();
    failures.add('$label: accepted as "$actual"');
  } catch (error) {
    if (!error.toString().contains(expected)) failures.add('$label: wrong failure: $error');
  }
}

Future<void> main(List<String> args) async {
  await RustLib.init(externalLibrary: ExternalLibrary.open(args.single));
  const valid = '1 Some(2) [3] 4 5 6 7';
  await accepts('limits', () => RangeSampleBridge.describeLimits(limits()), valid);
  await accepts('nested', () => RangeSampleBridge.describeJob(Job(limits: limits())), valid);
  await accepts('usize argument', () => RangeSampleBridge.echoCount(BigInt.zero), '0');
  await accepts('duration argument', () => RangeSampleBridge.echoWait(const Duration(milliseconds: 9)), '9');

  final largest = (BigInt.one << 64) - BigInt.one;
  await accepts('largest u64', () => RangeSampleBridge.echoWide(largest), '$largest');
  await accepts('borrowed duration', () => RangeSampleBridge.echoBorrowedWait(const Duration(milliseconds: 10)), '10');
  await accepts('optional duration', () => RangeSampleBridge.echoOptionalWait(wait: const Duration(milliseconds: 11)), 'Some(11)');
  await accepts('absent duration', () => RangeSampleBridge.echoOptionalWait(), 'None');
  await accepts('duration list', () => RangeSampleBridge.echoWaits([const Duration(milliseconds: 12)]), '[12]');
  await accepts('borrowed duration list', () => RangeSampleBridge.echoBorrowedWaits([const Duration(milliseconds: 13)]), '[13]');

  Duration ms(int count) => Duration(milliseconds: count);
  String inMs(Iterable<Duration> durations) => durations.map((duration) => duration.inMilliseconds).join(',');
  await accepts('duration return', () async => inMs([await RangeSampleBridge.twice(ms(3))]), '6');
  await accepts('async duration return', () async => inMs([await RangeSampleBridge.twiceLater(ms(4))]), '8');
  await accepts('fallible duration return', () async => inMs([await RangeSampleBridge.checkedTwice(ms(5))]), '10');
  await accepts('optional duration return', () async => inMs([(await RangeSampleBridge.maybeTwice(wait: ms(6)))!]), '12');
  await accepts('absent duration return', () async => '${await RangeSampleBridge.maybeTwice()}', 'null');
  await accepts('duration list return', () async => inMs(await RangeSampleBridge.eachTwice([ms(7), ms(8)])), '14,16');

  // A handle's methods are flutter_rust_bridge's own and count in milliseconds.
  final watch = await RangeSampleBridge.openStopwatch();
  await accepts('method duration return', () async => '${await watch.lap()}', '5');
  await accepts('method duration argument', () async => '${await watch.lapAfter(extra: 4)}', '9');
  await accepts('method optional duration return', () async => '${await watch.maybeLap()}', '5');
  await accepts('method duration list return', () async => '${await watch.laps()}', '[5, 10]');

  // `usize` crosses the bridge as `u64`, so the same checks refuse it.
  String usize(String name) => '`$name`';
  String millis(String name) => '`$name` is outside the valid u64 range';
  await rejects('usize field', () => RangeSampleBridge.describeLimits(limits(maxItems: -1)), usize('max_items'));
  await rejects('optional usize field', () => RangeSampleBridge.describeLimits(limits(maxDepth: -1)), usize('max_depth'));
  await rejects('duration field', () => RangeSampleBridge.describeLimits(limits(timeout: -1)), millis('timeout'));
  await rejects('nested field', () => RangeSampleBridge.describeJob(Job(limits: limits(maxItems: -1))), usize('max_items'));
  await rejects('usize argument', () => RangeSampleBridge.echoCount(-BigInt.one), usize('count'));
  await rejects('duration argument', () => RangeSampleBridge.echoWait(const Duration(milliseconds: -1)), millis('wait'));

  await rejects('borrowed duration argument', () => RangeSampleBridge.echoBorrowedWait(const Duration(milliseconds: -1)), millis('wait'));
  await rejects('optional duration argument', () => RangeSampleBridge.echoOptionalWait(wait: const Duration(milliseconds: -1)), millis('wait'));
  await rejects('duration list argument', () => RangeSampleBridge.echoWaits([const Duration(milliseconds: 1), const Duration(milliseconds: -1)]), millis('waits'));
  await rejects(
    'borrowed duration list argument',
    () => RangeSampleBridge.echoBorrowedWaits([const Duration(milliseconds: -1)]),
    millis('waits'),
  );

  // u32, u8 and u64 keep their width in the bridge, so the Dart codec is what has to refuse these.
  final tooWide = BigInt.one << 64;
  await accepts('largest usize', () => RangeSampleBridge.echoCount(largest), '$largest');
  await rejects('negative u32', () => RangeSampleBridge.describeLimits(limits(narrow: -1)), 'narrow');
  await rejects('large u32', () => RangeSampleBridge.describeLimits(limits(narrow: 1 << 32)), 'narrow');
  await rejects('large u8', () => RangeSampleBridge.describeLimits(limits(tiny: 256)), 'tiny');
  await rejects('negative u64', () => RangeSampleBridge.describeLimits(limits(maxBytes: -BigInt.one)), 'max_bytes');
  await rejects('large u64', () => RangeSampleBridge.describeLimits(limits(maxBytes: tooWide)), 'max_bytes');
  await rejects('nested u64', () => RangeSampleBridge.describeJob(Job(limits: limits(maxBytes: -BigInt.one))), '`max_bytes`');
  await rejects('u64 argument', () => RangeSampleBridge.echoWide(-BigInt.one), '`wide`');

  // The flutter_rust_bridge functions under the facade report the name too.
  await rejects('raw u64 argument', () => echoWide(wide: -BigInt.one), '`wide`');
  await rejects('raw u64 field', () => describeLimits(limits: limits(maxBytes: -BigInt.one)), '`maxBytes`');

  // Optional and list elements are refused by the codec too, which must still say which value it was.
  await rejects('raw optional u64 argument', () => echoOptionalWide(wide: -BigInt.one), '`wide`');
  await rejects('raw sparse u64 argument', () => echoSparse(sizes: [BigInt.one, null, tooWide]), '`sizes`');

  print(failures.join('\n'));
  if (failures.isNotEmpty) throw StateError('${failures.length} of $checked range cases failed');
  print('range_cases=$checked');
  // A raw call that fails while encoding leaves flutter_rust_bridge's reply port open, which would
  // keep the VM alive.
  exit(0);
}
