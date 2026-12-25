void main() {
  final settings = Settings();
  check(settings.retries == BigInt.from(3) && settings.timeout == BigInt.from(250), 'integers');
  check(settings.name == 'x' && settings.inner.size == BigInt.from(2), 'constants and nested');
  // `huge`, `wide`, `host` and `label` come from Rust, which this program does not load.
  final computed = Computed(huge: BigInt.one, wide: BigInt.one, host: '', label: null);
  check(computed.limit == BigInt.from(10) && computed.maybe == BigInt.from(7), 'BigInt');
  check(computed.depth == BigInt.from(5) && computed.magic.length == 2, 'optional and bytes');
  check(computed.ids[1] == BigInt.from(4) && computed.spare.isEmpty && computed.weights[0] == 0.5, 'typed lists');
  print('web_cases=5');
}

void check(bool passed, String name) {
  if (!passed) throw StateError(name);
}

Never alefDefaultComputed() => throw StateError('Rust is not loaded');
