import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show ExternalLibrary;
import 'lib/src/range_sample.dart';
import 'lib/src/range_sample_bridge_generated/frb_generated.dart';
import 'lib/src/range_sample_bridge_generated/lib.dart';

Future<void> main(List<String> args) async {
  await RustLib.init(externalLibrary: ExternalLibrary.open(args.single));
  var checked = 0;
  if (!await RangeSampleBridge.isDefaultSettings(const Settings())) {
    throw StateError('Settings() differs from the Rust default');
  }
  checked++;
  if (await RangeSampleBridge.isDefaultSettings(const Settings(retries: 4))) {
    throw StateError('a changed scalar still compares equal');
  }
  checked++;
  if (await RangeSampleBridge.isDefaultSettings(const Settings(inner: Inner(size: 9)))) {
    throw StateError('a changed nested field still compares equal');
  }
  checked++;
  print('default_cases=$checked');
}
