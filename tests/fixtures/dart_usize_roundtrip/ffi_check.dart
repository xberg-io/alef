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
  const largestInt = 0x7FFFFFFFFFFFFFFF;
  same(orNarrow(null), 0xFFFFFFFF, 'absent u32');
  same(orNarrow(7), 7, 'present u32');
  same(orSigned(null), largestInt, 'absent isize');
  same(orSigned(-7), -7, 'present isize');
  same(orLong(null), largestInt, 'absent i64');
  same(orRatio(null).isNaN, true, 'absent f64');
  same(orRatio(0.5), 0.5, 'present f64');
  same(flagCode(null), -1, 'absent bool');
  same(flagCode(true), 1, 'true');
  same(flagCode(false), 0, 'false');
  try {
    orNarrow(0xFFFFFFFF);
  } on RangeError catch (error) {
    same(error.toString().contains('absent'), true, 'the absent u32 is refused');
  }
  final defaulted = Options(enabled: true);
  same(defaulted.limit, BigInt.from(7), 'usize default');
  // An optional field has no fallback: an omitted argument and an explicit null are one in Dart.
  same(defaulted.extra, null, 'optional usize left out');
  same(Options(enabled: true, extra: null).extra, null, 'explicit null');
  final given = Options(enabled: true, extra: cases.first);
  same(given.extra, cases.first, 'optional usize argument');
  same(given.copyWith(extra: null).extra, null, 'copyWith null');
  same(Options.fromJson(defaulted.toJson()).extra, null, 'json null');
  same(Options(enabled: true, limit: cases.last).limit, cases.last, 'usize argument');
  print('usize_ffi_cases=$checked');
}
