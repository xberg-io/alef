import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' show ExternalLibrary;
import 'lib/src/range_sample.dart';
import 'lib/src/range_sample_bridge_generated/frb_generated.dart';
import 'lib/src/range_sample_bridge_generated/lib.dart';

Future<void> main(List<String> args) async {
  await RustLib.init(externalLibrary: ExternalLibrary.open(args.single));
  var checked = 0;
  final legacy = await RangeSampleBridge.describe(Response(url: 'a'));
  if (legacy != 'a 0 0') {
    throw StateError('legacy construction sent $legacy');
  }
  checked++;
  final explicit = await RangeSampleBridge.describe(
    Response(url: 'b', limit: BigInt.from(7), width: BigInt.from(9)),
  );
  if (explicit != 'b 7 9') {
    throw StateError('explicit values arrived as $explicit');
  }
  checked++;
  print('extension_cases=$checked');
}
