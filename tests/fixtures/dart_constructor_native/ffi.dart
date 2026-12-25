import 'dart:convert';
import 'dart:typed_data';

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
  check(Blobs().magic[1] == 2 && Blobs.fromJson(Blobs().toJson()).magic[1] == 2, 'default bytes');
  // serde writes `Vec<u8>` as an array of numbers.
  final parcel = Parcel.fromJson(
    jsonDecode('{"payload":[1],"extra":null,"chunks":[[2,3]]}') as Map<String, dynamic>,
  );
  check(parcel.payload[0] == 1 && parcel.extra == null && parcel.chunks[0][1] == 3, 'bytes from JSON');
  final filled = parcel.copyWith(extra: Uint8List.fromList([4]));
  check(jsonEncode(filled.toJson()) == '{"payload":[1],"extra":[4],"chunks":[[2,3]]}', 'bytes to JSON');
  final sealed = Sealed(seal: Uint8List.fromList([5]));
  check(Sealed.fromJson(jsonDecode(jsonEncode(sealed.toJson())) as Map<String, dynamic>) == sealed, 'one bytes field');
  print('ffi_cases=10');
}

void check(bool passed, String name) {
  if (!passed) throw StateError(name);
}
