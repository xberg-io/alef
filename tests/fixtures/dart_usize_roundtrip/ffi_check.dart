import 'lib/size_sample_ffi.dart';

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
  same(orLargest(null), cases.last, 'omitted optional usize');
  same(orWidest(null), cases.last, 'omitted optional u64');
  same(orLargest(cases.first), cases.first, 'present optional usize');
  same(orWidest(cases.first), cases.first, 'present optional u64');
  try {
    orLargest(cases.last);
  } on RangeError catch (error) {
    same(error.toString().contains('absent'), true, 'the absent value is refused');
  }
  final defaulted = Options(enabled: true);
  same(defaulted.limit, BigInt.from(7), 'usize default');
  same(defaulted.extra, BigInt.from(9), 'optional usize default');
  same(Options(enabled: true, limit: cases.last).limit, cases.last, 'usize argument');
  print('usize_ffi_cases=$checked');
}
