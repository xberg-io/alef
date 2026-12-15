# ruff: noqa: INP001, S101, F821 ~keep The Rust harness injects `empty` and `filled` into this probe's globals.
# Each field is read twice: the first read builds the cache, the second hits it (#1107).
for _ in range(2):
    assert empty.authors is None
    assert empty.extra is None
for _ in range(2):
    authors = filled.authors
    assert authors == ["ada"]
    authors.append("mutated")
    extra = filled.extra
    assert extra == {"k": "v"}
    extra["k"] = "mutated"
assert filled.authors == ["ada"], "a read must return a shallow copy of the cached list"
assert filled.extra == {"k": "v"}, "a read must return a shallow copy of the cached dict"
