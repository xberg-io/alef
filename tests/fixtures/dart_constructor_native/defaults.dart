import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show ExternalLibrary;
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
  if (await RangeSampleBridge.isDefaultComputed(Computed(limit: BigInt.one))) {
    throw StateError('a changed BigInt still compares equal');
  }
  checked++;
  print('default_cases=$checked');
}
