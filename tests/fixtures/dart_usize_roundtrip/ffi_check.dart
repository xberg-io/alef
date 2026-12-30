import 'generated.dart';

void main() {
  final cases = <BigInt>[
    (BigInt.one << 53) + BigInt.one,
    BigInt.one << 63,
    (BigInt.one << 64) - BigInt.one,
  ];
  var checked = 0;
  void same(Object? actual, Object? expected, String context) {
    if (actual != expected) throw StateError('$context: expected $expected, got $actual');
    checked++;
  }

  for (final value in cases) {
    same(echoSize(value), value, 'usize');
    same(echoWide(value), value, 'u64');
  }
  same(largest(1), cases.last, 'optional usize');
  same(largest(0), null, 'absent usize');
  try {
    echoSize(BigInt.one << 64);
  } on RangeError catch (error) {
    same(error.toString().contains('value'), true, 'range error names the parameter');
  }
  print('usize_ffi_cases=$checked');
}
