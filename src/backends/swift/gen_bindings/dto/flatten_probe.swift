var checks = 0
func check(_ condition: Bool, _ message: String) {
    precondition(condition, message)
    checks += 1
}
func decode<T: Decodable>(_ type: T.Type, _ json: String) throws -> T {
    try JSONDecoder().decode(type, from: Data(json.utf8))
}
/// The top-level object the value encodes to.
func object<T: Encodable>(_ value: T) throws -> [String: JSONValue] {
    try JSONDecoder().decode([String: JSONValue].self, from: JSONEncoder().encode(value))
}

let wire = #"{"title":"t","trace":"abc","detail":{"n":1,"flags":[true,null]}}"#
let problem = try decode(Problem.self, wire)
let detail = JSONValue.object(["n": .number(1), "flags": .array([.bool(true), .null])])
check(problem.extensions == ["trace": .string("abc"), "detail": detail], "unknown keys land in the map")
check(try object(problem) == ["title": .string("t"), "trace": .string("abc"), "detail": detail], "they return to the top level")
let empty = try decode(Problem.self, #"{"title":"t"}"#)
check(empty.extensions.isEmpty, "no unknown key is an empty map")
check(try object(empty) == ["title": .string("t")], "an empty map writes nothing")
let shadowed = Problem(title: "real", extensions: ["title": .string("shadow")])
check(try object(shadowed) == ["title": .string("real")], "a named field wins over a map key")

let tagged = try decode(Tagged.self, #"{"type":"a","extra":2}"#)
check(tagged.kind == "a" && tagged.rest == ["extra": .number(2)], "an optional map collects unknown keys")
check(try object(tagged) == ["type": .string("a"), "extra": .number(2)], "and writes them back")
check(try object(Tagged(kind: "a")) == ["type": .string("a")], "an absent map writes nothing")

let bag = try decode(Bag.self, #"{"a":"b"}"#)
check(try bag.entries == ["a": .string("b")] && object(bag) == ["a": .string("b")], "a struct of only the map round-trips")

print("flattened maps: \(checks) checks passed")
