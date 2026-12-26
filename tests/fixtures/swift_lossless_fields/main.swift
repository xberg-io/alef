import Foundation
import RustBridge
import SampleCore

func check(_ condition: Bool, _ name: String) {
    precondition(condition, name)
    print("lossless_field_verified=\(name)")
}

let returned = try SampleCore.extract()
check(returned.images?.first?.data == Data([0, 1, 255]), "optional-vec-of-struct")
check(returned.attachment?.data == Data("raw".utf8) && returned.attachment?.mask == Data([4]), "struct-with-required-bytes")
check(returned.thumbnail == Data([5, 6]), "optional-vec-u8")
check(returned.pages == [Data([1]), Data()], "vec-of-bytes")
check(returned.named == ["a": Data([2])], "map-of-bytes")
check(returned.source == .string("/tmp/source.pdf"), "path")
check(returned.elapsed == .object(["secs": .number(3), "nanos": .number(4)]), "duration")
check(returned.initial == .string("x"), "char")
check(returned.matrix == .array([.object(["a": .array([.number(1), .null])])]), "json-array")
check(returned.ports == .object(["80": .string("http")]), "integer-keyed-map")
check(returned.coded == .string("0201"), "custom-codec")
check(returned.externals.contains(.timed(field0: .seconds(5) + .nanoseconds(6))), "duration-payload")
check(returned.checksum == nil, "codec-option-without-default")
check(returned.stamped != nil && returned.history != nil, "bridge-alias-children")
check(returned.chain?.value == 1 && returned.chain?.next != nil, "inline-recursion")

check(try SampleCore.unchanged(document: returned), "bridge-round-trip")
let decoded = try JSONDecoder().decode(Document.self, from: Data(try SampleCore.wire().utf8))
check(decoded == returned, "wire-decode-matches-bridge")
let encoded = try JSONDecoder().decode(Document.self, from: JSONEncoder().encode(decoded))
check(try SampleCore.unchanged(document: encoded), "wire-round-trip")
let bag = try JSONDecoder().decode(Bag.self, from: Data("{\"name\":\"n\"}".utf8))
check(try SampleCore.accepts(bag: bag), "flatten-nil-stand-in")
