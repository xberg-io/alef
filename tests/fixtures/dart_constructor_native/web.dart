import 'dart:typed_data';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';
import 'package:range_sample/range_sample.dart';

void main() async {
  // Never true: it keeps the loader in the compiled program without running it.
  if (const bool.fromEnvironment('load')) await RustLib.init();
  final settings = Settings();
  check(settings.retries == BigInt.from(3) && settings.timeout == BigInt.from(250), 'integers');
  check(settings.name == 'x' && settings.inner.size == BigInt.from(2), 'constants and nested');
  // `huge`, `wide`, `host` and `label` come from Rust, which this program does not load.
  final computed = Computed(huge: BigInt.one, wide: BigInt.one, host: '', label: null, scale: null, names: null);
  check(computed.limit == BigInt.from(10) && computed.maybe == BigInt.from(7), 'BigInt');
  check(computed.depth == BigInt.from(5) && computed.magic.length == 2, 'optional and bytes');
  check(computed.ids[1] == BigInt.from(4) && computed.spare.isEmpty && computed.weights[0] == 0.5, 'typed lists');
  print('web_cases=5');
}

void check(bool passed, String name) {
  if (!passed) throw StateError(name);
}
