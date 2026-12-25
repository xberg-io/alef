import 'lib/src/range_sample_ffi.dart';

void main() {
  final shelf = Shelf();
  check(shelf.blobs.limit == BigInt.from(10), 'BigInt');
  check(shelf.blobs.name == 'b', 'nested');
  final changed = Blobs(limit: BigInt.one);
  check(changed.limit == BigInt.one && changed.name == 'b', 'one argument');
  check(Blobs.fromJson(Blobs().toJson()) == Blobs(), 'JSON round trip');
  check(Blobs.fromJson(<String, dynamic>{}) == Blobs(), 'JSON without keys');
  const plain = Plain();
  check(plain.retries == 3 && plain.timeout.inMilliseconds == 250, 'constants');
  print('ffi_cases=6');
}

void check(bool passed, String name) {
  if (!passed) throw StateError(name);
}
