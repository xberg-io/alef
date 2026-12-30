import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart' as frb;
import 'lib/bridge/frb_generated.dart';
import 'lib/bridge/lib.dart';

Future<void> main(List<String> args) async {
  await RustLib.init(externalLibrary: frb.ExternalLibrary.open(args.single));
  final cases = <BigInt>[
    (BigInt.one << 53) + BigInt.one,
    BigInt.one << 63,
    (BigInt.one << 64) - BigInt.one,
  ];
  var checked = 0;
  for (var index = 0; index < cases.length; index++) {
    final value = cases[index];
    final BigInt returned = (await reportCase(case_: index)).size;
    if (returned != value) throw StateError('returned usize field changed: $value became $returned');
    checked++;
    if (!await argumentIsCase(value: value, case_: index)) throw StateError('usize argument changed: $value');
    checked++;
    final BigInt echoed = (await reportArgument(value: value)).size;
    if (echoed != value) throw StateError('usize round trip changed: $value became $echoed');
    checked++;
  }
  print('usize_roundtrip_cases=$checked');
}
